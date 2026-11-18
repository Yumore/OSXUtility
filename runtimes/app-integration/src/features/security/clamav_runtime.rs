use app_core::cancellation::CancellationToken;
use app_core::clamav_scan::{ClamAvRuntimeUpdateResult, ClamAvStatus};
use app_core::error::AppError;
use app_platform_windows::sha256_file;
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

use crate::{CommandSpec, ProcessRunner};

const RELEASES_API: &str = "https://api.github.com/repos/Cisco-Talos/clamav/releases?per_page=100";
const MAX_ENTRIES: usize = 100_000;
const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_DOWNLOAD_BYTES: usize = 1024 * 1024 * 1024;
const MAX_RUNTIME_METADATA_BYTES: u64 = 128;
#[cfg(windows)]
const MAX_VERSION_OUTPUT_BYTES: usize = 16 * 1024;

struct Release {
    version: String,
    release_url: String,
    binary_url: String,
    binary_sha256: String,
    source_url: String,
    source_sha256: String,
}

struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    fn create(parent: &Path, prefix: &str) -> Result<Self, AppError> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = parent.join(format!("{prefix}-{}-{stamp}", std::process::id()));
        fs::create_dir(&path)
            .map_err(|error| AppError::new(format!("创建 ClamAV 暂存目录失败：{error}")))?;
        Ok(Self(path))
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

pub(super) fn update_clamav_runtime(
    cancellation: &CancellationToken,
) -> Result<ClamAvRuntimeUpdateResult, AppError> {
    #[cfg(windows)]
    {
        let started = Instant::now();
        match update_windows_runtime(cancellation) {
            Err(_) if cancellation.is_cancelled() => Ok(ClamAvRuntimeUpdateResult {
                status: ClamAvStatus::Cancelled,
                current_version: None,
                latest_version: None,
                runtime_path: std::env::current_exe()
                    .ok()
                    .and_then(|path| {
                        path.parent()
                            .map(|parent| parent.join(r"runtimes\clamAv").display().to_string())
                    })
                    .unwrap_or_default(),
                release_url: None,
                elapsed_milliseconds: started.elapsed().as_millis(),
                output: String::new(),
                message: "ClamAV 运行时更新已取消；活动运行时保持不变。".to_owned(),
            }),
            result => result,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cancellation;
        Err(AppError::new("ClamAV 运行时更新目前仅支持 Windows。"))
    }
}

#[cfg(windows)]
fn update_windows_runtime(
    cancellation: &CancellationToken,
) -> Result<ClamAvRuntimeUpdateResult, AppError> {
    let started = Instant::now();
    let root = std::env::current_exe()
        .map_err(|error| AppError::new(format!("读取主程序路径失败：{error}")))?
        .parent()
        .ok_or_else(|| AppError::new("无法确定应用程序目录。"))?
        .to_path_buf();
    let runtime = root.join(r"runtimes\clamAv");
    let downloads = root.join("downloads");
    ensure_no_reparse_ancestors(&runtime)?;
    ensure_no_reparse_ancestors(&downloads)?;
    fs::create_dir_all(&downloads)
        .map_err(|error| AppError::new(format!("创建 ClamAV 下载目录失败：{error}")))?;
    let current = current_version(&runtime);
    let release = latest_release(cancellation)?;
    if current.as_deref() == Some(release.version.as_str())
        && runtime_is_valid(&runtime, &release.version)
        && active_runtime_reports_version(&runtime, &release.version, cancellation)?
    {
        return Ok(ClamAvRuntimeUpdateResult {
            status: ClamAvStatus::Success,
            current_version: current.clone(),
            latest_version: Some(release.version),
            runtime_path: runtime.display().to_string(),
            release_url: Some(release.release_url),
            elapsed_milliseconds: started.elapsed().as_millis(),
            output: String::new(),
            message: format!(
                "ClamAV 官方运行时已是最新版本：{}。",
                current.unwrap_or_default()
            ),
        });
    }
    let version_token = release.version.replace('.', "");
    let binary_archive = downloads.join(format!("ClamAv{version_token}WinX64.zip"));
    let source_archive = downloads.join(format!("ClamAv{version_token}Source.tar.gz"));
    download_verified(
        cancellation,
        &release.binary_url,
        &binary_archive,
        &release.binary_sha256,
    )?;
    download_verified(
        cancellation,
        &release.source_url,
        &source_archive,
        &release.source_sha256,
    )?;
    let stage = TemporaryDirectory::create(&downloads, "ClamAvStage")?;
    let version_check = extract_runtime(&binary_archive, &stage.0, &release.version, cancellation)?;
    let binary_hash = sha256_file(&binary_archive)
        .map_err(|error| AppError::new(format!("计算 ClamAV 二进制包 SHA-256 失败：{error}")))?;
    let source_hash = sha256_file(&source_archive)
        .map_err(|error| AppError::new(format!("计算 ClamAV 源码包 SHA-256 失败：{error}")))?;
    let notice = format!(
        "ClamAV official Windows x64 runtime\r\nVersion: {}\r\nBinary source: {}\r\nBinary SHA-256: {}\r\nCorresponding source: {}\r\nSource SHA-256: {}\r\nLicense: GNU General Public License v2.0; retain COPYING.txt and COPYING/ with the matching source archive.\r\n",
        release.version, release.binary_url, binary_hash, release.source_url, source_hash
    );
    fs::write(stage.0.join("ThirdPartyNotices.txt"), notice)
        .map_err(|error| AppError::new(format!("写入 ClamAV 第三方声明失败：{error}")))?;
    fs::write(
        stage.0.join("ActiveVersion.txt"),
        release.version.as_bytes(),
    )
    .map_err(|error| AppError::new(format!("写入 ClamAV 活动版本失败：{error}")))?;
    fs::write(stage.0.join("Version.txt"), release.version.as_bytes())
        .map_err(|error| AppError::new(format!("写入 ClamAV 版本信息失败：{error}")))?;
    publish_runtime(&stage.0, &runtime)?;
    Ok(ClamAvRuntimeUpdateResult {
        status: ClamAvStatus::Success,
        current_version: current,
        latest_version: Some(release.version),
        runtime_path: runtime.display().to_string(),
        release_url: Some(release.release_url),
        elapsed_milliseconds: started.elapsed().as_millis(),
        output: version_check,
        message: "ClamAV 官方 Windows x64 运行时已校验并更新。".to_owned(),
    })
}

#[cfg(windows)]
fn latest_release(cancellation: &CancellationToken) -> Result<Release, AppError> {
    let mut response = Vec::new();
    app_platform_windows::download_https_to_writer_with_options(
        RELEASES_API,
        cancellation,
        10 * 1024 * 1024,
        "ClamAV 发布列表",
        Duration::from_secs(30),
        "AntiDefender",
        &mut response,
    )?;
    let releases: Vec<Value> = serde_json::from_slice(&response)
        .map_err(|error| AppError::new(format!("解析 ClamAV 官方发布列表失败：{error}")))?;
    let mut candidates = releases
        .iter()
        .filter(|release| release.get("prerelease").and_then(Value::as_bool) == Some(false))
        .filter_map(|release| {
            let tag = release.get("tag_name")?.as_str()?;
            let version = tag.strip_prefix("clamav-")?;
            valid_version(version).then_some((version, release))
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| compare_versions(right.0, left.0));
    let (_, latest) = candidates
        .first()
        .ok_or_else(|| AppError::new("ClamAV 官方发布列表中没有稳定版本。"))?;
    parse_release(latest)
}

#[cfg(windows)]
fn parse_release(value: &Value) -> Result<Release, AppError> {
    let version = value
        .get("tag_name")
        .and_then(Value::as_str)
        .and_then(|tag| tag.strip_prefix("clamav-"))
        .filter(|version| valid_version(version))
        .ok_or_else(|| AppError::new("ClamAV 官方最新版本标签格式无效。"))?;
    let binary_name = format!("clamav-{version}.win.x64.zip");
    let source_name = format!("clamav-{version}.tar.gz");
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("ClamAV 官方发布缺少资产列表。"))?;
    let asset = |name: &str| {
        assets
            .iter()
            .find(|entry| entry.get("name").and_then(Value::as_str) == Some(name))
    };
    let binary = asset(&binary_name).ok_or_else(|| {
        AppError::new(format!(
            "ClamAV 官方发布缺少 Windows x64 资产 {binary_name}。"
        ))
    })?;
    let source = asset(&source_name)
        .ok_or_else(|| AppError::new(format!("ClamAV 官方发布缺少对应源码资产 {source_name}。")))?;
    let digest = |entry: &Value, name: &str| -> Result<String, AppError> {
        let digest = entry
            .get("digest")
            .and_then(Value::as_str)
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .filter(|digest| valid_hash(digest))
            .ok_or_else(|| AppError::new(format!("ClamAV 官方发布没有 {name} 的有效 SHA-256。")))?;
        Ok(digest.to_ascii_lowercase())
    };
    let uri = |entry: &Value, name: &str| -> Result<String, AppError> {
        entry
            .get("browser_download_url")
            .and_then(Value::as_str)
            .filter(|uri| uri.starts_with("https://"))
            .map(str::to_owned)
            .ok_or_else(|| AppError::new(format!("ClamAV 官方发布的 {name} 下载地址无效。")))
    };
    Ok(Release {
        version: version.to_owned(),
        release_url: value
            .get("html_url")
            .and_then(Value::as_str)
            .filter(|uri| uri.starts_with("https://"))
            .ok_or_else(|| AppError::new("ClamAV 官方发布页面地址无效。"))?
            .to_owned(),
        binary_url: uri(binary, &binary_name)?,
        binary_sha256: digest(binary, &binary_name)?,
        source_url: uri(source, &source_name)?,
        source_sha256: digest(source, &source_name)?,
    })
}

#[cfg(windows)]
fn download_verified(
    cancellation: &CancellationToken,
    uri: &str,
    destination: &Path,
    expected_hash: &str,
) -> Result<(), AppError> {
    if is_reparse_point(destination)? {
        return Err(AppError::new("ClamAV 下载缓存不能是重解析项。"));
    }
    if destination.is_file()
        && sha256_file(destination).is_ok_and(|hash| hash.eq_ignore_ascii_case(expected_hash))
    {
        return Ok(());
    }
    if destination.exists() {
        fs::remove_file(destination)
            .map_err(|error| AppError::new(format!("移除无效 ClamAV 下载缓存失败：{error}")))?;
    }
    let temporary = destination.with_extension(format!("part-{}", unique_suffix()));
    if is_reparse_point(&temporary)? || temporary.exists() {
        return Err(AppError::new("ClamAV 临时下载路径已存在或是重解析项。"));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建 ClamAV 临时下载文件失败：{error}")))?;
    if let Err(error) = app_platform_windows::download_https_to_writer_with_options(
        uri,
        cancellation,
        MAX_DOWNLOAD_BYTES,
        "ClamAV 更新包",
        Duration::from_secs(600),
        "AntiDefender",
        &mut output,
    ) {
        drop(output);
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = output.flush() {
        drop(output);
        let _ = fs::remove_file(&temporary);
        return Err(AppError::new(format!(
            "刷新 ClamAV 临时下载文件失败：{error}"
        )));
    }
    drop(output);
    let actual = match sha256_file(&temporary) {
        Ok(hash) => hash,
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            return Err(AppError::new(format!(
                "计算 ClamAV 下载包 SHA-256 失败：{error}"
            )));
        }
    };
    if !actual.eq_ignore_ascii_case(expected_hash) {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::new(format!(
            "ClamAV 下载包 SHA-256 不匹配：期望 {expected_hash}，实际 {actual}。"
        )));
    }
    if let Err(error) = fs::rename(&temporary, destination) {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::new(format!("保存 ClamAV 下载包失败：{error}")));
    }
    Ok(())
}

#[cfg(windows)]
fn extract_runtime(
    archive_path: &Path,
    destination: &Path,
    version: &str,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    let mut archive = ZipArchive::new(
        File::open(archive_path)
            .map_err(|error| AppError::new(format!("打开 ClamAV ZIP 失败：{error}")))?,
    )
    .map_err(|error| AppError::new(format!("读取 ClamAV ZIP 失败：{error}")))?;
    if archive.is_empty() || archive.len() > MAX_ENTRIES {
        return Err(AppError::new("ClamAV ZIP 条目数超出允许范围。"));
    }
    let root = format!("clamav-{version}.win.x64/");
    let mut total = 0u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| AppError::new(format!("读取 ClamAV ZIP 条目失败：{error}")))?;
        total = total.saturating_add(entry.size());
        if total > MAX_UNPACKED {
            return Err(AppError::new("ClamAV ZIP 解压大小超出 2 GiB 限制。"));
        }
        let name = entry.name().replace('\\', "/");
        if !name.starts_with(&root)
            || !safe_archive_name(&name)
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(AppError::new("ClamAV ZIP 包含不安全或未知根目录条目。"));
        }
    }
    let mut archive = ZipArchive::new(
        File::open(archive_path)
            .map_err(|error| AppError::new(format!("重新打开 ClamAV ZIP 失败：{error}")))?,
    )
    .map_err(|error| AppError::new(format!("重新读取 ClamAV ZIP 失败：{error}")))?;
    for index in 0..archive.len() {
        if cancellation.is_cancelled() {
            return Err(AppError::new("ClamAV 运行时更新已取消。"));
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|error| AppError::new(format!("读取 ClamAV ZIP 条目失败：{error}")))?;
        let relative = entry
            .name()
            .replace('\\', "/")
            .strip_prefix(&root)
            .unwrap_or_default()
            .to_owned();
        if relative.is_empty() || !runtime_asset_allowed(&relative) || entry.is_dir() {
            continue;
        }
        let target = destination.join(relative.replace('/', "\\"));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| AppError::new(format!("创建 ClamAV 运行时子目录失败：{error}")))?;
        }
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|error| AppError::new(format!("创建 ClamAV 运行时文件失败：{error}")))?;
        std::io::copy(&mut entry, &mut output)
            .map_err(|error| AppError::new(format!("提取 ClamAV 运行时文件失败：{error}")))?;
    }
    for required in ["clamscan.exe", "freshclam.exe", "COPYING.txt"] {
        if !destination.join(required).is_file() {
            return Err(AppError::new(format!(
                "ClamAV 官方包缺少必需文件：{required}"
            )));
        }
    }
    if version_at_least(version, "1.5.0") && !destination.join(r"certs\clamav.crt").is_file() {
        return Err(AppError::new(
            "ClamAV 官方包缺少必需证书 certs/clamav.crt。",
        ));
    }
    let scanner = destination.join("clamscan.exe");
    let result = ProcessRunner.run(
        &CommandSpec {
            executable: scanner,
            arguments: vec!["--version".into()],
            working_directory: Some(destination.to_path_buf()),
            timeout: Duration::from_secs(10),
            expected_sha256: None,
        },
        cancellation,
    )?;
    let output = join_output(&result.stdout, &result.stderr);
    if !result.succeeded() || !output.contains(version) {
        return Err(AppError::new("ClamAV 暂存运行时版本校验失败。"));
    }
    Ok(output)
}

#[cfg(windows)]
fn safe_archive_name(name: &str) -> bool {
    let normalized = name.trim_end_matches('/');
    !normalized.is_empty()
        && Path::new(normalized)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        && !normalized.split('/').any(|component| {
            let stem = component
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            component
                .bytes()
                .any(|byte| matches!(byte, b':' | b'?' | b'*' | b'"' | b'<' | b'>' | b'|'))
                || component.ends_with('.')
                || component.ends_with(' ')
                || matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN" | "CONOUT"
                )
                || ["COM", "LPT"].iter().any(|prefix| {
                    stem.strip_prefix(prefix).is_some_and(|suffix| {
                        suffix.len() == 1
                            && suffix.bytes().all(|byte| (b'1'..=b'9').contains(&byte))
                    })
                })
        })
}

#[cfg(windows)]
fn runtime_asset_allowed(path: &str) -> bool {
    path.ends_with(".dll") && !path.contains('/')
        || matches!(
            path,
            "clamscan.exe"
                | "freshclam.exe"
                | "COPYING.txt"
                | "certs/clamav.crt"
                | "conf_examples/freshclam.conf.sample"
        )
        || path.starts_with("COPYING/") && !path["COPYING/".len()..].contains('/')
}

#[cfg(windows)]
fn publish_runtime(stage: &Path, runtime: &Path) -> Result<(), AppError> {
    let backup = runtime.with_file_name(format!("clamAv-previous-{}", unique_suffix()));
    ensure_no_reparse_ancestors(runtime)?;
    let had_runtime = runtime.exists();
    if had_runtime {
        fs::rename(runtime, &backup)
            .map_err(|error| AppError::new(format!("备份当前 ClamAV 运行时失败：{error}")))?;
    }
    if let Err(error) = fs::rename(stage, runtime) {
        if had_runtime {
            let _ = fs::rename(&backup, runtime);
        }
        return Err(AppError::new(format!("切换 ClamAV 运行时失败：{error}")));
    }
    let version = fs::read_to_string(runtime.join("ActiveVersion.txt")).unwrap_or_default();
    if !runtime_is_valid(runtime, version.trim()) {
        let _ = fs::rename(runtime, stage);
        if had_runtime {
            let _ = fs::rename(&backup, runtime);
        }
        return Err(AppError::new("新 ClamAV 运行时校验失败，已恢复旧版本。"));
    }
    if had_runtime {
        let _ = fs::remove_dir_all(backup);
    }
    Ok(())
}

#[cfg(windows)]
fn current_version(runtime: &Path) -> Option<String> {
    fs::read_to_string(runtime.join("ActiveVersion.txt"))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| valid_version(value))
}

#[cfg(windows)]
fn runtime_is_valid(runtime: &Path, version: &str) -> bool {
    if !valid_version(version)
        || ![
            "clamscan.exe",
            "freshclam.exe",
            "COPYING.txt",
            "ThirdPartyNotices.txt",
        ]
        .iter()
        .all(|file| runtime.join(file).is_file())
    {
        return false;
    }
    let version_path = runtime.join("Version.txt");
    match fs::symlink_metadata(&version_path) {
        Ok(metadata)
            if metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.len() <= MAX_RUNTIME_METADATA_BYTES =>
        {
            let Ok(version_metadata) =
                read_bounded_text_file(&version_path, MAX_RUNTIME_METADATA_BYTES)
            else {
                return false;
            };
            if version_metadata.trim() != version {
                return false;
            }
        }
        Ok(_) => return false,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return false,
    }
    if version_at_least(version, "1.5.0") && !runtime.join(r"certs\clamav.crt").is_file() {
        return false;
    }
    true
}

#[cfg(windows)]
fn active_runtime_reports_version(
    runtime: &Path,
    version: &str,
    cancellation: &CancellationToken,
) -> Result<bool, AppError> {
    let executable = runtime.join("clamscan.exe");
    if ensure_no_reparse_ancestors(&executable).is_err() {
        return Ok(false);
    }
    if cancellation.is_cancelled() {
        return Err(AppError::new("ClamAV 运行时版本检查已取消。"));
    }
    let result = match ProcessRunner.run_with_output_limits_redacted(
        &CommandSpec {
            executable,
            arguments: vec!["--version".into()],
            working_directory: Some(runtime.to_path_buf()),
            timeout: Duration::from_secs(10),
            expected_sha256: None,
        },
        cancellation,
        MAX_VERSION_OUTPUT_BYTES,
        MAX_VERSION_OUTPUT_BYTES,
    ) {
        Ok(result) => result,
        Err(_) if cancellation.is_cancelled() => {
            return Err(AppError::new("ClamAV 运行时版本检查已取消。"));
        }
        Err(_) => return Ok(false),
    };
    if result.cancelled {
        return Err(AppError::new("ClamAV 运行时版本检查已取消。"));
    }
    if !result.succeeded() || result.stdout_truncated || result.stderr_truncated {
        return Ok(false);
    }
    let output = join_output(&result.stdout, &result.stderr);
    Ok(reports_clamav_version(&output, version))
}

#[cfg(windows)]
fn reports_clamav_version(output: &str, version: &str) -> bool {
    let normalized = output.to_ascii_lowercase();
    normalized.match_indices("clamav").any(|(index, _)| {
        let after_name = &normalized[index + "clamav".len()..];
        if !after_name
            .chars()
            .next()
            .is_some_and(|character| character.is_whitespace())
        {
            return false;
        }
        let after_whitespace = after_name.trim_start();
        let Some(remaining) = after_whitespace.strip_prefix(version) else {
            return false;
        };
        remaining
            .chars()
            .next()
            .is_none_or(|character| !character.is_ascii_digit() && character != '.')
    })
}

fn read_bounded_text_file(path: &Path, max_bytes: u64) -> Result<String, AppError> {
    let file = File::open(path)
        .map_err(|error| AppError::new(format!("读取 ClamAV 版本元数据失败：{error}")))?;
    let capacity = max_bytes.saturating_add(1).min(usize::MAX as u64) as usize;
    let mut bytes = Vec::with_capacity(capacity);
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::new(format!("读取 ClamAV 版本元数据失败：{error}")))?;
    if bytes.len() as u64 > max_bytes {
        return Err(AppError::new("ClamAV 版本元数据超过大小限制。"));
    }
    String::from_utf8(bytes)
        .map_err(|error| AppError::new(format!("ClamAV 版本元数据不是有效 UTF-8：{error}")))
}

fn valid_version(version: &str) -> bool {
    let parts = version.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let parse = |value: &str| {
        value
            .split('.')
            .filter_map(|part| part.parse::<u64>().ok())
            .collect::<Vec<_>>()
    };
    parse(left).cmp(&parse(right))
}

fn version_at_least(left: &str, right: &str) -> bool {
    compare_versions(left, right).is_ge()
}

fn join_output(stdout: &str, stderr: &str) -> String {
    match (stdout.trim(), stderr.trim()) {
        ("", value) | (value, "") => value.to_owned(),
        (left, right) => format!("{left}\n{right}"),
    }
}

#[cfg(windows)]
fn is_reparse_point(path: &Path) -> Result<bool, AppError> {
    use std::os::windows::fs::MetadataExt;
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.file_attributes() & 0x400 != 0),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(AppError::new(format!("检查 ClamAV 更新路径失败：{error}"))),
    }
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), AppError> {
    let mut current = Some(path);
    while let Some(candidate) = current {
        if is_reparse_point(candidate)? {
            return Err(AppError::new(format!(
                "ClamAV 更新路径不能经过重解析点：{}",
                candidate.display()
            )));
        }
        current = candidate.parent();
    }
    Ok(())
}

fn unique_suffix() -> String {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{stamp}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::{compare_versions, runtime_asset_allowed, safe_archive_name, valid_hash};

    #[cfg(windows)]
    use super::parse_release;

    #[test]
    fn validates_clamav_archive_paths_and_runtime_allowlist() {
        for path in [
            "clamav-1.4.3.win.x64/../../evil.dll",
            "clamav-1.4.3.win.x64/C:/evil.dll",
            "clamav-1.4.3.win.x64/NUL.txt",
            "clamav-1.4.3.win.x64/bad?.dll",
        ] {
            assert!(!safe_archive_name(path), "{path}");
        }
        assert!(safe_archive_name("clamav-1.4.3.win.x64/clamscan.exe"));
        assert!(runtime_asset_allowed("clamscan.exe"));
        assert!(runtime_asset_allowed("certs/clamav.crt"));
        assert!(!runtime_asset_allowed("unlisted-tool.exe"));
        assert!(!runtime_asset_allowed("nested/evil.dll"));
    }

    #[test]
    fn validates_release_hash_and_orders_numeric_versions() {
        assert!(valid_hash(&"a".repeat(64)));
        assert!(!valid_hash(&"g".repeat(64)));
        assert!(compare_versions("1.10.0", "1.9.9").is_gt());
        assert!(compare_versions("1.4.3", "1.4.10").is_lt());
    }

    #[cfg(windows)]
    #[test]
    fn release_requires_matching_binary_source_assets_and_digests() {
        let release = serde_json::json!({
            "tag_name": "clamav-1.4.3",
            "html_url": "https://github.com/Cisco-Talos/clamav/releases/tag/clamav-1.4.3",
            "assets": [
                {"name":"clamav-1.4.3.win.x64.zip", "browser_download_url":"https://example.invalid/binary.zip", "digest":format!("sha256:{}", "a".repeat(64))},
                {"name":"clamav-1.4.3.tar.gz", "browser_download_url":"https://example.invalid/source.tar.gz", "digest":format!("sha256:{}", "b".repeat(64))}
            ]
        });
        assert_eq!(parse_release(&release).unwrap().version, "1.4.3");
        let mut missing_digest = release;
        missing_digest["assets"][0]
            .as_object_mut()
            .unwrap()
            .remove("digest");
        assert!(parse_release(&missing_digest).is_err());
    }
}
