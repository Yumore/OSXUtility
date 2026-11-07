use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::yara_maintenance::{YaraMaintainer, YaraMaintenanceResult, YaraMaintenanceStatus};
use app_platform_windows::sha256_file;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
#[cfg(windows)]
use std::ops::Deref;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zip::ZipArchive;

use crate::{CommandSpec, ProcessRunner};

const YARAX_RULES_API: &str =
    "https://api.github.com/repos/reversinglabs/reversinglabs-yara-rules/commits/develop";
const MAX_ARCHIVE_ENTRIES: usize = 100_000;
const MAX_ARCHIVE_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub struct WindowsYaraMaintainer {
    active_cancellation: Arc<Mutex<Option<CancellationToken>>>,
}

impl YaraMaintainer for WindowsYaraMaintainer {
    fn update_runtime(&self) -> Result<YaraMaintenanceResult, AppError> {
        #[cfg(windows)]
        {
            self.run_update(update_yarax_runtime)
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("YARA-X 运行时更新目前仅支持 Windows。"))
        }
    }

    fn update_rules(&self) -> Result<YaraMaintenanceResult, AppError> {
        #[cfg(windows)]
        {
            self.run_update(update_yarax_rules)
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("YARA-X 规则更新目前仅支持 Windows。"))
        }
    }

    fn cancel_update(&self) -> Result<(), AppError> {
        if let Ok(active) = self.active_cancellation.lock() {
            if let Some(token) = active.as_ref() {
                token.cancel();
                return Ok(());
            }
        }
        Err(AppError::new("当前没有正在运行的 YARA-X 更新。"))
    }
}

impl WindowsYaraMaintainer {
    #[cfg(windows)]
    fn run_update(
        &self,
        operation: fn(&CancellationToken) -> Result<YaraMaintenanceResult, AppError>,
    ) -> Result<YaraMaintenanceResult, AppError> {
        let cancellation = CancellationToken::default();
        *self
            .active_cancellation
            .lock()
            .map_err(|_| AppError::new("YARA-X 更新状态锁不可用。"))? = Some(cancellation.clone());
        let result = operation(&cancellation);
        if let Ok(mut active) = self.active_cancellation.lock() {
            *active = None;
        }
        result
    }
}

#[cfg(windows)]
#[derive(Clone, Debug)]
struct RulesRelease {
    commit: String,
    archive_uri: String,
}

#[cfg(windows)]
struct TemporaryDirectory {
    path: PathBuf,
}

#[cfg(windows)]
impl TemporaryDirectory {
    fn create(parent: &Path, prefix: &str) -> Result<Self, AppError> {
        let path = parent.join(format!("{prefix}-{}", unique_suffix()));
        fs::create_dir(&path)
            .map_err(|error| AppError::new(format!("创建 YARA-X 暂存目录失败：{error}")))?;
        Ok(Self { path })
    }
}

#[cfg(windows)]
impl Deref for TemporaryDirectory {
    type Target = Path;

    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

#[cfg(windows)]
impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(windows)]
fn update_yarax_runtime(
    cancellation: &CancellationToken,
) -> Result<YaraMaintenanceResult, AppError> {
    let started = Instant::now();
    let version = yara_x::VERSION.to_owned();
    if cancellation.is_cancelled() {
        return Ok(maintenance_result(
            MaintenanceContext {
                component: "YaraXRuntimeUpdate",
                current_version: Some(version),
                latest_version: None,
                detail: None,
                started,
            },
            YaraMaintenanceStatus::Cancelled,
            "YARA-X Rust 引擎检查已取消。",
            String::new(),
        ));
    }
    Ok(maintenance_result(
        MaintenanceContext {
            component: "YaraXRuntimeUpdate",
            current_version: Some(version.clone()),
            latest_version: Some(version.clone()),
            detail: Some(
                "YARA-X 由应用内置 Rust crate 提供；引擎随 AntiDefender 更新。".to_owned(),
            ),
            started,
        },
        YaraMaintenanceStatus::Success,
        "YARA-X Rust 引擎已就绪，无需下载或安装独立扫描器。",
        format!("内置 YARA-X crate {version}"),
    ))
}

#[cfg(windows)]
fn update_yarax_rules(cancellation: &CancellationToken) -> Result<YaraMaintenanceResult, AppError> {
    let started = Instant::now();
    let existing = application_root().ok().and_then(|root| {
        let database = root.join(r"databases\yaraX");
        read_active_rules(&database).filter(|(directory, manifest)| {
            validate_rule_directory(directory, &manifest.commit, &manifest.engine_version)
        })
    });
    match update_yarax_rules_inner(cancellation) {
        Ok(result) => Ok(result),
        Err(error) if cancellation.is_cancelled() => Ok(maintenance_result(
            MaintenanceContext {
                component: "YaraXRulesUpdate",
                current_version: existing.map(|(_, manifest)| {
                    format!("{}-{}", manifest.commit, manifest.engine_version)
                }),
                latest_version: None,
                detail: None,
                started,
            },
            YaraMaintenanceStatus::Cancelled,
            "YARA-X 规则更新已取消；现有规则库保持不变。",
            error.to_string(),
        )),
        Err(error) if existing.is_some() => Ok(maintenance_result(
            MaintenanceContext {
                component: "YaraXRulesUpdate",
                current_version: existing.map(|(_, manifest)| {
                    format!("{}-{}", manifest.commit, manifest.engine_version)
                }),
                latest_version: None,
                detail: None,
                started,
            },
            YaraMaintenanceStatus::Partial,
            format!("YARA-X 规则更新失败，继续使用现有规则库：{error}"),
            error.to_string(),
        )),
        Err(error) => Err(error),
    }
}

#[cfg(windows)]
fn update_yarax_rules_inner(
    cancellation: &CancellationToken,
) -> Result<YaraMaintenanceResult, AppError> {
    let started = Instant::now();
    let root = application_root()?;
    let scanner_version = yara_x::VERSION.to_owned();
    let release = latest_rules(cancellation)?;
    let database_root = root.join(r"databases\yaraX");
    ensure_no_reparse_ancestors(&database_root)?;
    let active = read_active_rules(&database_root);
    let downloads = root.join("downloads");
    ensure_app_directory(&root, &downloads)?;
    let destination_version = format!("{}-{}", release.commit, scanner_version);
    let destination = database_root.join("versions").join(&destination_version);
    if let Some((current_directory, manifest)) = &active {
        if manifest.commit.eq_ignore_ascii_case(&release.commit)
            && manifest.engine_version == scanner_version
            && validate_rule_directory(current_directory, &manifest.commit, &scanner_version)
        {
            return Ok(maintenance_result(
                MaintenanceContext {
                    component: "YaraXRulesUpdate",
                    current_version: Some(format!(
                        "{}-{}",
                        manifest.commit, manifest.engine_version
                    )),
                    latest_version: Some(destination_version),
                    detail: Some(release.archive_uri),
                    started,
                },
                YaraMaintenanceStatus::Success,
                "YARA-X 规则库已是最新提交。",
                String::new(),
            ));
        }
    }
    let archive = downloads.join(format!("ReversingLabsYaraRules-{}.zip", release.commit));
    download_if_missing(
        cancellation,
        &release.archive_uri,
        &archive,
        Duration::from_secs(300),
    )?;
    let archive_hash = sha256_file(&archive)
        .map_err(|error| AppError::new(format!("计算 YARA-X 规则包 SHA-256 失败：{error}")))?;
    let stage = TemporaryDirectory::create(&downloads, "YaraRulesStage")?;
    extract_zip_with_single_root_stripped(&archive, &stage, cancellation)?;
    let rules_directory = stage.join("yara");
    let rule_count = count_rule_files(&rules_directory)?;
    if rule_count == 0 {
        return Err(AppError::new("ReversingLabs 规则包中没有 YARA 规则文件。"));
    }
    let license_path = stage.join("LICENSE");
    let license = fs::read_to_string(&license_path)
        .map_err(|error| AppError::new(format!("读取 YARA 规则许可证失败：{error}")))?;
    if !license.contains("Permission is hereby granted, free of charge")
        || !license.contains("The above copyright notice and this permission notice")
        || !license.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
    {
        return Err(AppError::new("ReversingLabs 规则许可证校验失败。"));
    }
    let compiled = stage.join("yara-rules.yarc");
    let compile_timeout = Duration::from_secs(4 * 60 * 60);
    let (worker, worker_hash) =
        crate::yara_scan::internal_worker_executable().map_err(AppError::new)?;
    let compile = ProcessRunner.run_with_output_limits_redacted(
        &CommandSpec {
            executable: worker,
            arguments: crate::yara_scan::worker_arguments(&[
                "compile-rule-tree".into(),
                rules_directory.as_os_str().to_owned(),
                compiled.as_os_str().to_owned(),
                stage.as_os_str().to_owned(),
                compile_timeout.as_millis().to_string().into(),
            ]),
            working_directory: Some(root.clone()),
            timeout: compile_timeout,
            expected_sha256: Some(worker_hash),
        },
        cancellation,
        16 * 1024 * 1024,
        1024 * 1024,
    )?;
    if !compile.succeeded() || !compiled.is_file() {
        return Err(AppError::new(format!(
            "YARA-X Rust worker 规则编译失败：{}",
            join_output(&compile.stdout, &compile.stderr)
        )));
    }
    let compiled_hash = sha256_file(&compiled)
        .map_err(|error| AppError::new(format!("计算编译规则 SHA-256 失败：{error}")))?;
    let manifest = serde_json::json!({
        "Engine": "YARA-X",
        "YaraXVersion": scanner_version,
        "RuleSource": "ReversingLabs/reversinglabs-yara-rules",
        "Commit": release.commit,
        "ArchiveUri": release.archive_uri,
        "ArchiveSha256": archive_hash.to_ascii_lowercase(),
        "RuleCount": rule_count,
        "CompiledRulesSha256": compiled_hash.to_ascii_lowercase(),
        "License": "MIT",
        "LicensePath": "LICENSE"
    });
    fs::write(
        stage.join("RuleDatabaseManifest.json"),
        serde_json::to_vec_pretty(&manifest)
            .map_err(|error| AppError::new(format!("序列化 YARA-X 规则清单失败：{error}")))?,
    )
    .map_err(|error| AppError::new(format!("写入 YARA-X 规则清单失败：{error}")))?;
    let commit = manifest
        .get("Commit")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if !validate_rule_directory(&stage, commit, &scanner_version) {
        return Err(AppError::new(
            "暂存的 YARA-X 规则库未通过清单、散列或许可证校验。",
        ));
    }
    if destination.exists() {
        if validate_rule_directory(&destination, commit, &scanner_version) {
            drop(stage);
        } else {
            return Err(AppError::new(
                "目标规则版本目录已存在，但内容校验失败；未覆盖现有目录。",
            ));
        }
    } else {
        fs::create_dir_all(destination.parent().expect("version directory parent"))
            .map_err(|error| AppError::new(format!("创建 YARA-X 规则版本目录失败：{error}")))?;
        fs::rename(&*stage, &destination)
            .map_err(|error| AppError::new(format!("安装 YARA-X 规则版本目录失败：{error}")))?;
    }
    write_active_version(&database_root, &destination_version)?;
    Ok(maintenance_result(
        MaintenanceContext {
            component: "YaraXRulesUpdate",
            current_version: active
                .map(|(_, manifest)| format!("{}-{}", manifest.commit, manifest.engine_version)),
            latest_version: Some(destination_version),
            detail: Some(release.archive_uri),
            started,
        },
        YaraMaintenanceStatus::Success,
        format!(
            "ReversingLabs YARA 规则库已校验并更新，共 {} 个规则文件。",
            rule_count
        ),
        "Rules compiled by the bundled YARA-X Rust worker.".to_owned(),
    ))
}

#[cfg(windows)]
fn latest_rules(cancellation: &CancellationToken) -> Result<RulesRelease, AppError> {
    let mut response = Vec::new();
    app_platform_windows::download_https_to_writer_with_options(
        YARAX_RULES_API,
        cancellation,
        10 * 1024 * 1024,
        "YARA-X 规则提交信息",
        Duration::from_secs(30),
        "AntiDefender",
        &mut response,
    )?;
    let commit: serde_json::Value = serde_json::from_slice(&response)
        .map_err(|error| AppError::new(format!("解析 ReversingLabs 规则提交失败：{error}")))?;
    let commit = commit
        .get("sha")
        .and_then(serde_json::Value::as_str)
        .filter(|sha| sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| AppError::new("ReversingLabs 规则 API 返回的提交 SHA 无效。"))?
        .to_ascii_lowercase();
    Ok(RulesRelease {
        archive_uri: format!(
            "https://codeload.github.com/reversinglabs/reversinglabs-yara-rules/zip/{commit}"
        ),
        commit,
    })
}

#[cfg(windows)]
fn download_if_missing(
    cancellation: &CancellationToken,
    uri: &str,
    destination: &Path,
    timeout: Duration,
) -> Result<(), AppError> {
    if is_reparse_point(destination)? {
        return Err(AppError::new("YARA-X 下载缓存文件不能是重解析项。"));
    }
    if destination.exists() {
        if destination.is_file()
            && fs::metadata(destination)
                .map(|metadata| metadata.len() > 0)
                .unwrap_or(false)
        {
            return Ok(());
        }
        fs::remove_file(destination)
            .map_err(|error| AppError::new(format!("移除不完整的 YARA-X 下载缓存失败：{error}")))?;
    }
    download_file(cancellation, uri, destination, None, timeout)
}

#[cfg(windows)]
fn download_file(
    cancellation: &CancellationToken,
    uri: &str,
    destination: &Path,
    expected_sha256: Option<&str>,
    timeout: Duration,
) -> Result<(), AppError> {
    if !uri.starts_with("https://") {
        return Err(AppError::new("YARA-X 更新只允许 HTTPS 地址。"));
    }
    let temporary = destination.with_file_name(format!(
        "{}.part-{}",
        destination
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        unique_suffix()
    ));
    if is_reparse_point(&temporary)? {
        return Err(AppError::new("YARA-X 临时下载文件不能是重解析项。"));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建 YARA-X 临时下载文件失败：{error}")))?;
    if let Err(error) = app_platform_windows::download_https_to_writer_with_options(
        uri,
        cancellation,
        1024 * 1024 * 1024,
        "YARA-X 更新包",
        timeout,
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
            "刷新 YARA-X 临时下载文件失败：{error}"
        )));
    }
    drop(output);
    if !temporary.is_file()
        || fs::metadata(&temporary)
            .map(|metadata| metadata.len() == 0)
            .unwrap_or(true)
    {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::new("YARA-X 下载文件为空或无法读取。"));
    }
    if let Some(expected) = expected_sha256 {
        let actual = sha256_file(&temporary)
            .map_err(|error| AppError::new(format!("计算 YARA-X 下载包 SHA-256 失败：{error}")))?;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&temporary);
            return Err(AppError::new(format!(
                "YARA-X 下载包 SHA-256 不匹配：期望 {expected}，实际 {actual}。"
            )));
        }
    }
    if destination.exists() || is_reparse_point(destination)? {
        let _ = fs::remove_file(&temporary);
        return Err(AppError::new("YARA-X 下载目标在操作期间发生变化。"));
    }
    fs::rename(&temporary, destination)
        .map_err(|error| AppError::new(format!("安装 YARA-X 下载文件失败：{error}")))?;
    Ok(())
}

#[cfg(windows)]
fn extract_zip_with_single_root_stripped(
    archive_path: &Path,
    destination: &Path,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    extract_zip(archive_path, destination, cancellation, true)
}

#[cfg(windows)]
fn extract_zip(
    archive_path: &Path,
    destination: &Path,
    cancellation: &CancellationToken,
    strip_first_component: bool,
) -> Result<(), AppError> {
    let mut archive = ZipArchive::new(
        File::open(archive_path)
            .map_err(|error| AppError::new(format!("打开 YARA-X ZIP 文件失败：{error}")))?,
    )
    .map_err(|error| AppError::new(format!("读取 YARA-X ZIP 文件失败：{error}")))?;
    if archive.is_empty() || archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(AppError::new("YARA-X ZIP 文件条目数超出允许范围。"));
    }
    let mut total_size = 0u64;
    let mut root_component: Option<String> = None;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| AppError::new(format!("读取 YARA-X ZIP 条目失败：{error}")))?;
        let relative = safe_archive_path(&entry)?;
        if entry.is_symlink() {
            return Err(AppError::new("YARA-X ZIP 不允许包含符号链接。"));
        }
        total_size = total_size.saturating_add(entry.size());
        if total_size > MAX_ARCHIVE_UNPACKED_BYTES {
            return Err(AppError::new("YARA-X ZIP 解压后的总大小超过 2 GiB 限制。"));
        }
        if strip_first_component {
            let first = relative
                .components()
                .next()
                .and_then(|part| match part {
                    Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
                    _ => None,
                })
                .ok_or_else(|| AppError::new("ReversingLabs ZIP 缺少唯一根目录。"))?;
            if root_component.as_ref().is_some_and(|root| root != &first) {
                return Err(AppError::new("ReversingLabs ZIP 包含多个根目录。"));
            }
            root_component = Some(first);
        }
    }
    for index in 0..archive.len() {
        if cancellation.is_cancelled() {
            return Err(AppError::new("YARA-X 更新已取消。"));
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|error| AppError::new(format!("读取 YARA-X ZIP 条目失败：{error}")))?;
        let mut relative = safe_archive_path(&entry)?;
        if strip_first_component {
            let mut components = relative.components();
            let _root = components.next();
            relative = components.as_path().to_path_buf();
        }
        if relative.as_os_str().is_empty() {
            continue;
        }
        let target = destination.join(&relative);
        if !target.starts_with(destination) {
            return Err(AppError::new("YARA-X ZIP 条目越过暂存目录边界。"));
        }
        if entry.is_dir() {
            fs::create_dir_all(&target)
                .map_err(|error| AppError::new(format!("创建解压目录失败：{error}")))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| AppError::new(format!("创建解压目录失败：{error}")))?;
            }
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|error| AppError::new(format!("创建解压文件失败：{error}")))?;
            let copied = std::io::copy(&mut entry, &mut output)
                .map_err(|error| AppError::new(format!("解压 YARA-X 文件失败：{error}")))?;
            if copied != entry.size() {
                return Err(AppError::new("YARA-X ZIP 条目解压后的长度与清单不符。"));
            }
            output
                .flush()
                .map_err(|error| AppError::new(format!("刷新解压文件失败：{error}")))?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn safe_archive_path(entry: &zip::read::ZipFile<'_>) -> Result<PathBuf, AppError> {
    let relative = entry
        .enclosed_name()
        .ok_or_else(|| AppError::new("YARA-X ZIP 含有绝对路径或路径穿越条目。"))?;
    validate_archive_relative_path(&relative)?;
    Ok(relative)
}

#[cfg(windows)]
fn validate_archive_relative_path(relative: &Path) -> Result<(), AppError> {
    if relative.components().any(|component| match component {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            name.contains(':')
                || name.ends_with('.')
                || name.ends_with(' ')
                || is_reserved_windows_name(&name)
        }
        Component::CurDir => false,
        _ => true,
    }) {
        return Err(AppError::new("YARA-X ZIP 含有不安全的 Windows 路径组件。"));
    }
    Ok(())
}

#[cfg(windows)]
fn is_reserved_windows_name(value: &str) -> bool {
    let base = value
        .split('.')
        .next()
        .unwrap_or(value)
        .to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.len() == 1
                    && suffix
                        .chars()
                        .next()
                        .is_some_and(|digit| ('1'..='9').contains(&digit))
            })
        })
}

#[cfg(windows)]
fn count_rule_files(directory: &Path) -> Result<u64, AppError> {
    if !directory.is_dir() {
        return Err(AppError::new("ReversingLabs ZIP 缺少 yara 目录。"));
    }
    let mut pending = vec![directory.to_path_buf()];
    let mut count = 0u64;
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current)
            .map_err(|error| AppError::new(format!("遍历 YARA 规则目录失败：{error}")))?
        {
            let path = entry
                .map_err(|error| AppError::new(format!("读取 YARA 规则目录失败：{error}")))?
                .path();
            if is_reparse_point(&path)? {
                return Err(AppError::new("ReversingLabs 规则目录中检测到重解析项。"));
            }
            let metadata = fs::metadata(&path)
                .map_err(|error| AppError::new(format!("读取 YARA 规则文件失败：{error}")))?;
            if metadata.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("yar") || extension.eq_ignore_ascii_case("yara")
            }) {
                count += 1;
            }
        }
    }
    Ok(count)
}

#[cfg(windows)]
fn is_reparse_point(path: &Path) -> Result<bool, AppError> {
    use std::os::windows::fs::MetadataExt;
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.file_attributes() & 0x400 != 0),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(AppError::new(format!("检查路径重解析属性失败：{error}"))),
    }
}

#[cfg(windows)]
struct RuleManifest {
    commit: String,
    engine_version: String,
}

#[cfg(windows)]
fn read_active_rules(database_root: &Path) -> Option<(PathBuf, RuleManifest)> {
    let version = fs::read_to_string(database_root.join("ActiveVersion.txt")).ok()?;
    let version = version.trim();
    let (commit, engine_version) = version.split_once('-')?;
    if commit.len() != 40
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !valid_version(engine_version)
    {
        return None;
    }
    Some((
        database_root.join("versions").join(version),
        RuleManifest {
            commit: commit.to_ascii_lowercase(),
            engine_version: engine_version.to_owned(),
        },
    ))
}

#[cfg(windows)]
fn validate_rule_directory(directory: &Path, commit: &str, engine_version: &str) -> bool {
    let result = (|| -> Result<bool, AppError> {
        if is_reparse_point(directory)? {
            return Ok(false);
        }
        let manifest: serde_json::Value = serde_json::from_slice(
            &fs::read(directory.join("RuleDatabaseManifest.json"))
                .map_err(|error| AppError::new(error.to_string()))?,
        )
        .map_err(|error| AppError::new(error.to_string()))?;
        let field = |key: &str| manifest.get(key).and_then(serde_json::Value::as_str);
        let actual_commit = field("Commit").unwrap_or_default();
        let actual_version = field("YaraXVersion").unwrap_or_default();
        let compiled_hash = field("CompiledRulesSha256").unwrap_or_default();
        let archive_hash = field("ArchiveSha256").unwrap_or_default();
        let rule_count = manifest
            .get("RuleCount")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_default();
        if !actual_commit.eq_ignore_ascii_case(commit)
            || actual_version != engine_version
            || rule_count == 0
            || field("License") != Some("MIT")
            || field("LicensePath") != Some("LICENSE")
            || !valid_sha256(compiled_hash)
            || !valid_sha256(archive_hash)
        {
            return Ok(false);
        }
        let compiled = directory.join("yara-rules.yarc");
        if is_reparse_point(&compiled)?
            || !sha256_file(&compiled)
                .map(|actual| actual.eq_ignore_ascii_case(compiled_hash))
                .unwrap_or(false)
        {
            return Ok(false);
        }
        let license = fs::read_to_string(directory.join("LICENSE"))
            .map_err(|error| AppError::new(error.to_string()))?;
        Ok(
            license.contains("Permission is hereby granted, free of charge")
                && license.contains("The above copyright notice and this permission notice")
                && license.contains("THE SOFTWARE IS PROVIDED \"AS IS\""),
        )
    })();
    result.unwrap_or(false)
}

#[cfg(windows)]
fn write_active_version(database_root: &Path, version: &str) -> Result<(), AppError> {
    ensure_no_reparse_ancestors(database_root)?;
    fs::create_dir_all(database_root)
        .map_err(|error| AppError::new(format!("创建 YARA-X 数据库目录失败：{error}")))?;
    let active = database_root.join("ActiveVersion.txt");
    if is_reparse_point(&active)? {
        return Err(AppError::new("YARA-X ActiveVersion.txt 不能是重解析项。"));
    }
    let temporary = database_root.join(format!("ActiveVersion-{}.tmp", unique_suffix()));
    fs::write(&temporary, version.as_bytes())
        .map_err(|error| AppError::new(format!("写入 YARA-X 活动版本暂存文件失败：{error}")))?;
    fs::rename(&temporary, &active)
        .map_err(|error| AppError::new(format!("原子切换 YARA-X 活动规则版本失败：{error}")))
}

#[cfg(windows)]
fn ensure_app_directory(root: &Path, directory: &Path) -> Result<(), AppError> {
    ensure_no_reparse_ancestors(root)?;
    ensure_no_reparse_ancestors(directory)?;
    fs::create_dir_all(directory)
        .map_err(|error| AppError::new(format!("创建 YARA-X 更新目录失败：{error}")))?;
    ensure_no_reparse_ancestors(directory)
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), AppError> {
    let mut current = Some(path);
    while let Some(component) = current {
        if component.exists() && is_reparse_point(component)? {
            return Err(AppError::new(format!(
                "YARA-X 更新路径不能经过重解析点：{}",
                component.display()
            )));
        }
        current = component.parent();
    }
    Ok(())
}

#[cfg(windows)]
fn application_root() -> Result<PathBuf, AppError> {
    let executable = std::env::current_exe()
        .map_err(|error| AppError::new(format!("读取 AntiDefender 主程序路径失败：{error}")))?;
    let parent = executable
        .parent()
        .ok_or_else(|| AppError::new("无法确定 AntiDefender 主程序目录。"))?;
    if parent
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("runtimes"))
    {
        return parent
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| AppError::new("运行时目录缺少应用根目录。"));
    }
    Ok(parent.to_path_buf())
}

#[cfg(windows)]
struct MaintenanceContext {
    component: &'static str,
    current_version: Option<String>,
    latest_version: Option<String>,
    detail: Option<String>,
    started: Instant,
}

#[cfg(windows)]
fn maintenance_result(
    context: MaintenanceContext,
    status: YaraMaintenanceStatus,
    message: impl Into<String>,
    output: String,
) -> YaraMaintenanceResult {
    YaraMaintenanceResult {
        component: context.component.to_owned(),
        status,
        current_version: context.current_version,
        latest_version: context.latest_version,
        detail: context.detail,
        elapsed_milliseconds: context.started.elapsed().as_millis(),
        output: output.chars().take(200_000).collect(),
        message: message.into(),
    }
}

#[cfg(windows)]
fn valid_version(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(windows)]
fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(windows)]
fn unique_suffix() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    )
}

#[cfg(windows)]
fn join_output(stdout: &str, stderr: &str) -> String {
    match (stdout.trim(), stderr.trim()) {
        ("", _) => stderr.trim().to_owned(),
        (_, "") => stdout.trim().to_owned(),
        (stdout, stderr) => format!("{stdout}\n{stderr}"),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::{valid_sha256, valid_version, validate_archive_relative_path};

    #[cfg(windows)]
    #[test]
    fn validates_release_versions_digests_and_scanner_output() {
        assert!(valid_version("1.22.0"));
        assert!(!valid_version("1.22"));
        assert!(valid_sha256(&"a".repeat(64)));
        assert!(!valid_sha256("invalid"));
    }

    #[cfg(windows)]
    #[test]
    fn archive_paths_reject_traversal_absolute_names_and_windows_special_files() {
        use std::path::Path;
        assert!(validate_archive_relative_path(Path::new("root/yara/rule.yar")).is_ok());
        assert!(validate_archive_relative_path(Path::new("../outside.dll")).is_err());
        assert!(validate_archive_relative_path(Path::new("C:/Windows/file.dll")).is_err());
        assert!(validate_archive_relative_path(Path::new("root/NUL.txt")).is_err());
        assert!(validate_archive_relative_path(Path::new("root/data.txt:stream")).is_err());
        assert!(validate_archive_relative_path(Path::new("root/trailing. ")).is_err());
    }
}
