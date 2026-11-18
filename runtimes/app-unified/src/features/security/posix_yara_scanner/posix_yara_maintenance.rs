use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::yara_maintenance::{YaraMaintainer, YaraMaintenanceResult, YaraMaintenanceStatus};
use reqwest::header::ACCEPT;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use yara_x::{Compiler, Rules};
use zip::ZipArchive;

const RULES_API: &str =
    "https://api.github.com/repos/reversinglabs/reversinglabs-yara-rules/commits/develop";
const MAX_API_BYTES: usize = 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 100_000;
const MAX_ARCHIVE_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_RULE_FILES: usize = 50_000;
const MAX_RULE_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RULE_SOURCE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_COMPILED_RULE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_INSTALLED_RULE_VERSIONS: usize = 3;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_UPDATE_DURATION: Duration = Duration::from_secs(30 * 60);
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(100);
const MAX_RULE_DEPTH: usize = 64;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Default)]
pub struct PosixYaraMaintainer {
    active_cancellation: Arc<Mutex<Option<CancellationToken>>>,
}

impl YaraMaintainer for PosixYaraMaintainer {
    fn update_runtime(&self) -> Result<YaraMaintenanceResult, AppError> {
        let version = yara_x::VERSION.to_owned();
        Ok(maintenance_result(
            "YaraXRuntimeUpdate",
            YaraMaintenanceStatus::Success,
            Some(version.clone()),
            Some(version.clone()),
            Some("YARA-X is provided by the bundled Rust crate.".to_owned()),
            "YARA-X Rust 引擎已就绪，无需下载或安装独立扫描器。",
            format!("内置 YARA-X crate {version}"),
            Instant::now(),
        ))
    }

    fn update_rules(&self) -> Result<YaraMaintenanceResult, AppError> {
        let cancellation = CancellationToken::default();
        {
            let mut active = self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("YARA-X 更新状态锁不可用。"))?;
            if active.is_some() {
                return Err(AppError::new("YARA-X 规则更新已在运行。"));
            }
            *active = Some(cancellation.clone());
        }
        let _active = UpdateActivity {
            state: Arc::clone(&self.active_cancellation),
        };
        update_rules(&cancellation)
    }

    fn cancel_update(&self) -> Result<(), AppError> {
        let active = self
            .active_cancellation
            .lock()
            .map_err(|_| AppError::new("YARA-X 更新状态锁不可用。"))?;
        if let Some(token) = active.as_ref() {
            token.cancel();
            return Ok(());
        }
        Err(AppError::new("当前没有正在运行的 YARA-X 更新。"))
    }
}

struct UpdateActivity {
    state: Arc<Mutex<Option<CancellationToken>>>,
}

impl Drop for UpdateActivity {
    fn drop(&mut self) {
        if let Ok(mut active) = self.state.lock() {
            *active = None;
        }
    }
}

pub(super) fn user_database_root() -> Result<PathBuf, AppError> {
    let data_root = app_platform_posix::PosixMalwareActionProvider::kudu_user_data_directory()
        .map_err(|error| AppError::new(format!("无法准备 YARA-X 用户数据目录：{error}")))?;
    Ok(data_root.join("databases").join("yaraX"))
}

fn update_rules(cancellation: &CancellationToken) -> Result<YaraMaintenanceResult, AppError> {
    let started = Instant::now();
    let current_version = super::active_rules()
        .ok()
        .map(|(_, commit)| format!("{commit}-{}", yara_x::VERSION));
    match update_rules_inner(cancellation, started, current_version.clone()) {
        Ok(result) => Ok(result),
        Err(error) if cancellation.is_cancelled() => Ok(maintenance_result(
            "YaraXRulesUpdate",
            YaraMaintenanceStatus::Cancelled,
            current_version.clone(),
            None,
            None,
            "YARA-X 规则更新已取消；现有规则库保持不变。",
            error.to_string(),
            started,
        )),
        Err(error) if current_version.is_some() => Ok(maintenance_result(
            "YaraXRulesUpdate",
            YaraMaintenanceStatus::Partial,
            current_version,
            None,
            None,
            format!("YARA-X 规则更新失败，继续使用现有规则库：{error}"),
            error.to_string(),
            started,
        )),
        Err(error) => Err(error),
    }
}

fn update_rules_inner(
    cancellation: &CancellationToken,
    started: Instant,
    current_version: Option<String>,
) -> Result<YaraMaintenanceResult, AppError> {
    check_cancelled(cancellation)?;
    let database_root = user_database_root()?;
    let data_root = database_root
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| AppError::new("YARA-X 用户数据库路径无效。"))?;
    ensure_private_children(data_root, Path::new("databases/yaraX/downloads"))?;
    let downloads = database_root.join("downloads");
    let client = http_client()?;
    let runtime = network_runtime()?;
    let release = latest_rules(&client, &runtime, cancellation)?;
    let scanner_version = yara_x::VERSION.to_owned();
    let destination_version = format!("{}-{scanner_version}", release.commit);
    if let Some(current_commit) = current_version
        .as_deref()
        .and_then(|version| version.split_once('-').map(|(commit, _)| commit))
    {
        if current_commit.eq_ignore_ascii_case(&release.commit) {
            return Ok(maintenance_result(
                "YaraXRulesUpdate",
                YaraMaintenanceStatus::Success,
                current_version.clone(),
                Some(destination_version),
                Some(release.archive_uri),
                "YARA-X 规则库已是最新提交。",
                String::new(),
                started,
            ));
        }
    }
    check_update_deadline(started, cancellation)?;
    let archive_cache_path =
        downloads.join(format!("ReversingLabsYaraRules-{}.zip", release.commit));
    let cached_archive_hash = verified_cached_archive_hash(
        &database_root,
        &archive_cache_path,
        &release,
        cancellation,
        started,
    )?;
    let (archive_path, archive_hash, pending_archive) =
        if let Some(archive_hash) = cached_archive_hash {
            (archive_cache_path.clone(), archive_hash, None)
        } else {
            let temporary_path = downloads.join(format!(
                "ReversingLabsYaraRules-{}-{}.part",
                release.commit,
                unique_suffix()
            ));
            let temporary = TemporaryFile::new(temporary_path);
            let archive_hash = download_archive(
                &client,
                &runtime,
                &release.archive_uri,
                &temporary.path,
                cancellation,
                started,
            )?;
            (temporary.path.clone(), archive_hash, Some(temporary))
        };
    check_update_deadline(started, cancellation)?;
    let mut stage = TemporaryDirectory::create(&downloads, "YaraRulesStage")?;
    extract_zip_with_single_root_stripped(
        &archive_path,
        &archive_hash,
        &stage.path,
        cancellation,
        started,
    )?;
    let rules_directory = stage.path.join("yara");
    let source_count = compile_rule_tree(&rules_directory, &stage.path, cancellation, started)?;
    validate_license(&stage.path.join("LICENSE"), cancellation)?;
    check_update_deadline(started, cancellation)?;
    let compiled_path = stage.path.join("yara-rules.yarc");
    let compiled_hash = sha256_file(&compiled_path, cancellation)?;
    let rule_count = validate_compiled_rules(&compiled_path, cancellation)?;
    let manifest = serde_json::json!({
        "Engine": "YARA-X",
        "YaraXVersion": scanner_version,
        "RuleSource": "ReversingLabs/reversinglabs-yara-rules",
        "Commit": release.commit,
        "ArchiveUri": release.archive_uri,
        "ArchiveSha256": archive_hash,
        "RuleCount": rule_count,
        "RuleFileCount": source_count,
        "CompiledRulesSha256": compiled_hash,
        "License": "MIT",
        "LicensePath": "LICENSE"
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| AppError::new(format!("序列化 YARA-X 规则清单失败：{error}")))?;
    write_new_file(
        &stage.path.join("RuleDatabaseManifest.json"),
        &manifest_bytes,
    )?;
    let release_commit = manifest
        .get("Commit")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| AppError::new("YARA-X 规则清单缺少提交版本。"))?;
    validate_rule_directory(&stage.path, release_commit, &scanner_version, cancellation)?;
    check_cancelled(cancellation)?;

    let versions = database_root.join("versions");
    ensure_private_children(data_root, Path::new("databases/yaraX/versions"))?;
    check_cancelled(cancellation)?;
    let destination = versions.join(&destination_version);
    match fs::symlink_metadata(&destination) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            validate_rule_directory(
                &destination,
                &release.commit,
                &scanner_version,
                cancellation,
            )?;
        }
        Ok(_) => return Err(AppError::new("YARA-X 目标版本路径不是普通目录。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::rename(&stage.path, &destination)
                .map_err(|error| AppError::new(format!("安装 YARA-X 规则版本失败：{error}")))?;
            stage.keep();
            sync_directory(&versions)?;
        }
        Err(error) => {
            return Err(AppError::new(format!("检查 YARA-X 目标版本失败：{error}")));
        }
    }
    let archive_cache_warning = if let Some(temporary) = pending_archive.as_ref() {
        match persist_verified_archive_cache(
            &temporary.path,
            &archive_cache_path,
            &archive_hash,
            cancellation,
            started,
        ) {
            Ok(()) => None,
            Err(error) => {
                // Cache persistence is optional, but cancellation and the update deadline still
                // apply to the rule installation itself.
                check_update_deadline(started, cancellation)?;
                Some(error.to_string())
            }
        }
    } else {
        None
    };
    prune_old_versions(
        &versions,
        current_version.as_deref(),
        &destination_version,
        cancellation,
    )?;
    check_cancelled(cancellation)?;
    write_active_version(&database_root, &destination_version)?;
    let cache_detail = archive_cache_warning.map(|error| {
        format!("规则库已更新，但未能保留 ZIP 下载缓存；后续更新需要时会重新下载。原因：{error}")
    });
    let mut output = format!("Compiled {rule_count} YARA-X rules from {source_count} files.");
    if let Some(detail) = &cache_detail {
        output.push('\n');
        output.push_str(detail);
    }
    Ok(maintenance_result(
        "YaraXRulesUpdate",
        YaraMaintenanceStatus::Success,
        current_version,
        Some(destination_version),
        Some(release.archive_uri),
        format!("ReversingLabs YARA 规则库已校验并更新，共 {source_count} 个规则文件。"),
        output,
        started,
    ))
}

fn latest_rules(
    client: &reqwest::Client,
    runtime: &tokio::runtime::Runtime,
    cancellation: &CancellationToken,
) -> Result<RulesRelease, AppError> {
    let response = runtime.block_on(get_bounded_response(
        client,
        RULES_API,
        MAX_API_BYTES as u64,
        cancellation,
    ))?;
    let value: serde_json::Value = serde_json::from_slice(&response)
        .map_err(|error| AppError::new(format!("解析 ReversingLabs 规则提交失败：{error}")))?;
    let commit = value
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

struct RulesRelease {
    commit: String,
    archive_uri: String,
}

fn http_client() -> Result<reqwest::Client, AppError> {
    reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(REQUEST_TIMEOUT)
        .user_agent(concat!("OSXUtility/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.url().scheme() == "https" && attempt.previous().len() < 5 {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|error| AppError::new(format!("创建 YARA-X HTTPS 客户端失败：{error}")))
}

fn network_runtime() -> Result<tokio::runtime::Runtime, AppError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| AppError::new(format!("启动 YARA-X 更新网络运行时失败：{error}")))
}

async fn get_bounded_response(
    client: &reqwest::Client,
    url: &str,
    maximum: u64,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, AppError> {
    let request = client
        .get(url)
        .header(ACCEPT, "application/vnd.github+json")
        .send();
    tokio::pin!(request);
    let response = loop {
        check_cancelled(cancellation)?;
        let result = tokio::select! {
            result = &mut request => Some(result),
            _ = tokio::time::sleep(CANCEL_POLL_INTERVAL) => None,
        };
        if let Some(result) = result {
            break result
                .map_err(|error| AppError::new(format!("下载 YARA-X 更新信息失败：{error}")))?;
        }
    };
    verify_response(&response, maximum)?;
    let mut response = response;
    let mut body = Vec::with_capacity(
        response
            .content_length()
            .and_then(|length| usize::try_from(length).ok())
            .unwrap_or_default()
            .min(1024 * 1024),
    );
    loop {
        check_cancelled(cancellation)?;
        let chunk = tokio::select! {
            result = response.chunk() => Some(result),
            _ = tokio::time::sleep(CANCEL_POLL_INTERVAL) => None,
        };
        let Some(chunk) = chunk else {
            continue;
        };
        let chunk =
            chunk.map_err(|error| AppError::new(format!("读取 YARA-X 更新信息失败：{error}")))?;
        let Some(chunk) = chunk else {
            break;
        };
        if body.len().saturating_add(chunk.len()) as u64 > maximum {
            return Err(AppError::new("YARA-X 更新信息超过安全大小上限。"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn download_archive(
    client: &reqwest::Client,
    runtime: &tokio::runtime::Runtime,
    uri: &str,
    destination: &Path,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<String, AppError> {
    if !uri.starts_with("https://codeload.github.com/reversinglabs/reversinglabs-yara-rules/zip/") {
        return Err(AppError::new("ReversingLabs 规则包 URL 不符合预期。"));
    }
    runtime.block_on(download_archive_async(
        client,
        uri,
        destination,
        cancellation,
        started,
    ))
}

async fn download_archive_async(
    client: &reqwest::Client,
    uri: &str,
    destination: &Path,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<String, AppError> {
    let request = client.get(uri).send();
    tokio::pin!(request);
    let mut response = loop {
        check_update_deadline(started, cancellation)?;
        let result = tokio::select! {
            result = &mut request => Some(result),
            _ = tokio::time::sleep(CANCEL_POLL_INTERVAL) => None,
        };
        if let Some(result) = result {
            let response = result.map_err(|error| {
                AppError::new(format!("下载 ReversingLabs 规则包失败：{error}"))
            })?;
            verify_response(&response, MAX_ARCHIVE_BYTES)?;
            break response;
        }
    };
    let mut output = create_private_file(destination)?;
    let mut total_bytes = 0u64;
    let mut hash = Sha256::new();
    loop {
        check_update_deadline(started, cancellation)?;
        let chunk = tokio::select! {
            result = response.chunk() => Some(result),
            _ = tokio::time::sleep(CANCEL_POLL_INTERVAL) => None,
        };
        let Some(chunk) = chunk else {
            continue;
        };
        let chunk = chunk
            .map_err(|error| AppError::new(format!("读取 ReversingLabs 规则包失败：{error}")))?;
        let Some(chunk) = chunk else {
            break;
        };
        total_bytes = total_bytes.saturating_add(chunk.len() as u64);
        if total_bytes > MAX_ARCHIVE_BYTES {
            return Err(AppError::new("ReversingLabs 规则包超过 1 GiB 下载限制。"));
        }
        hash.update(&chunk);
        output
            .write_all(&chunk)
            .map_err(|error| AppError::new(format!("写入 ReversingLabs 暂存包失败：{error}")))?;
    }
    if total_bytes == 0 {
        return Err(AppError::new("ReversingLabs 规则包为空。"));
    }
    output
        .sync_all()
        .map_err(|error| AppError::new(format!("刷新 ReversingLabs 暂存包失败：{error}")))?;
    Ok(format!("{:x}", hash.finalize()))
}

fn verified_cached_archive_hash(
    database_root: &Path,
    archive_path: &Path,
    release: &RulesRelease,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<Option<String>, AppError> {
    let metadata = match fs::symlink_metadata(archive_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(AppError::new(format!(
                "检查 ReversingLabs 下载缓存失败：{error}"
            )));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(AppError::new(
            "ReversingLabs 下载缓存必须是普通文件，拒绝跟随链接。",
        ));
    }
    if metadata.len() == 0 || metadata.len() > MAX_ARCHIVE_BYTES {
        remove_archive_cache(archive_path)?;
        return Ok(None);
    }

    let Some(expected_hash) = active_archive_hash(database_root, release, cancellation)? else {
        // A ZIP without a matching installed manifest has no trusted digest.
        remove_archive_cache(archive_path)?;
        return Ok(None);
    };
    let (actual_hash, actual_size) = hash_archive_file(archive_path, cancellation, started)?;
    if actual_size != metadata.len() || !actual_hash.eq_ignore_ascii_case(&expected_hash) {
        remove_archive_cache(archive_path)?;
        return Ok(None);
    }
    Ok(Some(actual_hash))
}

fn active_archive_hash(
    database_root: &Path,
    release: &RulesRelease,
    cancellation: &CancellationToken,
) -> Result<Option<String>, AppError> {
    let active_path = database_root.join("ActiveVersion.txt");
    let active_bytes = match read_bounded_file(&active_path, 256, cancellation) {
        Ok(bytes) => bytes,
        Err(error) if cancellation.is_cancelled() => return Err(error),
        Err(_) => return Ok(None),
    };
    let Ok(version) = std::str::from_utf8(&active_bytes) else {
        return Ok(None);
    };
    let version = version.trim();
    let Some((commit, engine_version)) = version.split_once('-') else {
        return Ok(None);
    };
    if commit.len() != 40
        || !commit.eq_ignore_ascii_case(&release.commit)
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !is_engine_version(engine_version)
    {
        return Ok(None);
    }

    let versions = database_root.join("versions");
    if validate_directory(&versions).is_err() {
        return Ok(None);
    }
    let directory = versions.join(version);
    if validate_directory(&directory).is_err() {
        return Ok(None);
    }
    let manifest_bytes = match read_bounded_file(
        &directory.join("RuleDatabaseManifest.json"),
        MAX_MANIFEST_BYTES,
        cancellation,
    ) {
        Ok(bytes) => bytes,
        Err(error) if cancellation.is_cancelled() => return Err(error),
        Err(_) => return Ok(None),
    };
    let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&manifest_bytes) else {
        return Ok(None);
    };
    let field = |name: &str| manifest.get(name).and_then(serde_json::Value::as_str);
    let archive_hash = field("ArchiveSha256").unwrap_or_default();
    let compiled_hash = field("CompiledRulesSha256").unwrap_or_default();
    let rule_count = manifest
        .get("RuleCount")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default();
    if field("Commit").is_none_or(|value| !value.eq_ignore_ascii_case(&release.commit))
        || field("YaraXVersion") != Some(engine_version)
        || field("ArchiveUri") != Some(release.archive_uri.as_str())
        || field("Engine") != Some("YARA-X")
        || field("RuleSource") != Some("ReversingLabs/reversinglabs-yara-rules")
        || field("License") != Some("MIT")
        || field("LicensePath") != Some("LICENSE")
        || rule_count == 0
        || !valid_sha256(archive_hash)
        || !valid_sha256(compiled_hash)
    {
        return Ok(None);
    }
    if validate_license(&directory.join("LICENSE"), cancellation).is_err() {
        if cancellation.is_cancelled() {
            return Err(AppError::new("YARA-X 更新已取消。"));
        }
        return Ok(None);
    }
    Ok(Some(archive_hash.to_ascii_lowercase()))
}

fn is_engine_version(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn hash_archive_file(
    path: &Path,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<(String, u64), AppError> {
    let (mut file, opened) = open_bounded_archive_file(path)?;
    hash_open_archive_file(&mut file, &opened, cancellation, started)
}

fn hash_open_archive_file(
    file: &mut File,
    opened: &fs::Metadata,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<(String, u64), AppError> {
    file.seek(SeekFrom::Start(0))
        .map_err(|error| AppError::new(format!("定位 YARA-X ZIP 文件失败：{error}")))?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 128 * 1024];
    loop {
        check_update_deadline(started, cancellation)?;
        let count = file.read(&mut buffer).map_err(|error| {
            AppError::new(format!("读取 YARA-X ZIP 计算 SHA-256 失败：{error}"))
        })?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        if total > MAX_ARCHIVE_BYTES {
            return Err(AppError::new("YARA-X ZIP 超过 1 GiB 上限。"));
        }
        hash.update(&buffer[..count]);
    }
    if total == 0 || total != opened.len() || file_metadata_changed(file, opened) {
        return Err(AppError::new("YARA-X ZIP 在校验期间发生变化。"));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|error| AppError::new(format!("重置 YARA-X ZIP 文件位置失败：{error}")))?;
    Ok((format!("{:x}", hash.finalize()), total))
}

fn file_metadata_changed(file: &File, opened: &fs::Metadata) -> bool {
    file.metadata()
        .ok()
        .is_none_or(|after| file_identity(&after) != file_identity(opened))
}

fn open_bounded_archive_file(path: &Path) -> Result<(File, fs::Metadata), AppError> {
    let before = fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("检查 YARA-X ZIP 文件失败：{error}")))?;
    if before.file_type().is_symlink()
        || !before.is_file()
        || before.len() == 0
        || before.len() > MAX_ARCHIVE_BYTES
    {
        return Err(AppError::new(
            "YARA-X ZIP 必须是非空、受大小限制的普通文件。",
        ));
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY);
    let file = options
        .open(path)
        .map_err(|error| AppError::new(format!("安全打开 YARA-X ZIP 文件失败：{error}")))?;
    let opened = file
        .metadata()
        .map_err(|error| AppError::new(format!("检查 YARA-X ZIP 文件句柄失败：{error}")))?;
    if !opened.is_file() || file_identity(&opened) != file_identity(&before) {
        return Err(AppError::new("YARA-X ZIP 文件在打开期间发生变化。"));
    }
    Ok((file, opened))
}

fn remove_archive_cache(path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(AppError::new(
                "拒绝移除非普通文件形式的 ReversingLabs 下载缓存。",
            ));
        }
        Ok(_) => fs::remove_file(path)
            .map_err(|error| AppError::new(format!("移除无效 YARA-X 下载缓存失败：{error}")))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AppError::new(format!(
                "检查无效 YARA-X 下载缓存失败：{error}"
            )));
        }
    }
    if let Some(parent) = path.parent() {
        sync_directory(parent)?;
    }
    Ok(())
}

fn persist_verified_archive_cache(
    source: &Path,
    destination: &Path,
    expected_hash: &str,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<(), AppError> {
    let (source_hash, _) = hash_archive_file(source, cancellation, started)?;
    if !source_hash.eq_ignore_ascii_case(expected_hash) {
        return Err(AppError::new(
            "已下载的 ReversingLabs ZIP 与下载时计算的 SHA-256 不一致。",
        ));
    }
    match fs::hard_link(source, destination) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let (existing_hash, _) = hash_archive_file(destination, cancellation, started)?;
            if !existing_hash.eq_ignore_ascii_case(expected_hash) {
                return Err(AppError::new("ReversingLabs 下载缓存目标已存在不同内容。"));
            }
        }
        Err(error) => {
            return Err(AppError::new(format!(
                "保留 ReversingLabs 下载缓存失败：{error}"
            )));
        }
    }
    if let Some(parent) = destination.parent() {
        sync_directory(parent)?;
    }
    Ok(())
}

fn verify_response(response: &reqwest::Response, maximum: u64) -> Result<(), AppError> {
    if !response.status().is_success() {
        return Err(AppError::new(format!(
            "ReversingLabs 更新服务器返回 HTTP {}。",
            response.status()
        )));
    }
    if response.url().scheme() != "https"
        || !matches!(
            response.url().host_str(),
            Some(
                "api.github.com"
                    | "codeload.github.com"
                    | "github.com"
                    | "objects.githubusercontent.com"
                    | "release-assets.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
    {
        return Err(AppError::new("YARA-X 更新响应跳转到了不受信任的主机。"));
    }
    if response
        .content_length()
        .is_some_and(|length| length > maximum)
    {
        return Err(AppError::new("YARA-X 下载内容超过安全大小上限。"));
    }
    Ok(())
}

fn extract_zip_with_single_root_stripped(
    archive_path: &Path,
    expected_archive_hash: &str,
    destination: &Path,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<(), AppError> {
    let (mut file, opened_metadata) = open_bounded_archive_file(archive_path)?;
    let (actual_archive_hash, _) =
        hash_open_archive_file(&mut file, &opened_metadata, cancellation, started)?;
    if !actual_archive_hash.eq_ignore_ascii_case(expected_archive_hash) {
        return Err(AppError::new(
            "YARA-X ZIP 在校验与解压之间发生变化，SHA-256 不匹配。",
        ));
    }
    let opened_identity = file_identity(&opened_metadata);
    let mut archive = ZipArchive::new(file)
        .map_err(|error| AppError::new(format!("读取 YARA-X ZIP 文件失败：{error}")))?;
    if archive.is_empty() || archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(AppError::new("YARA-X ZIP 文件条目数超出允许范围。"));
    }
    let mut total_size = 0u64;
    let mut root_component: Option<String> = None;
    for index in 0..archive.len() {
        check_update_deadline(started, cancellation)?;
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
    for index in 0..archive.len() {
        check_update_deadline(started, cancellation)?;
        let mut entry = archive
            .by_index(index)
            .map_err(|error| AppError::new(format!("读取 YARA-X ZIP 条目失败：{error}")))?;
        let mut relative = safe_archive_path(&entry)?;
        let mut components = relative.components();
        let _root = components.next();
        relative = components.as_path().to_path_buf();
        if relative.as_os_str().is_empty() {
            continue;
        }
        if relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
        {
            return Err(AppError::new("YARA-X ZIP 包含不安全的文件路径。"));
        }
        let target = destination.join(relative);
        if !target.starts_with(destination) {
            return Err(AppError::new("YARA-X ZIP 条目越过暂存目录边界。"));
        }
        if entry.is_dir() {
            create_private_directories(destination, &target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            create_private_directories(destination, parent)?;
        }
        let mut output = create_private_file(&target)?;
        let mut copied = 0u64;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            check_update_deadline(started, cancellation)?;
            let count = entry
                .read(&mut buffer)
                .map_err(|error| AppError::new(format!("解压 YARA-X 文件失败：{error}")))?;
            if count == 0 {
                break;
            }
            copied = copied.saturating_add(count as u64);
            if copied > entry.size() || copied > MAX_ARCHIVE_UNPACKED_BYTES {
                return Err(AppError::new("YARA-X ZIP 条目超过声明或安全长度。"));
            }
            output
                .write_all(&buffer[..count])
                .map_err(|error| AppError::new(format!("写入解压 YARA-X 文件失败：{error}")))?;
        }
        if copied != entry.size() {
            return Err(AppError::new("YARA-X ZIP 条目解压后的长度与清单不符。"));
        }
        output
            .sync_all()
            .map_err(|error| AppError::new(format!("刷新解压 YARA-X 文件失败：{error}")))?;
    }
    let after = fs::symlink_metadata(archive_path)
        .map_err(|error| AppError::new(format!("复查 YARA-X ZIP 文件失败：{error}")))?;
    if after.file_type().is_symlink()
        || !after.is_file()
        || file_identity(&after) != opened_identity
    {
        return Err(AppError::new("YARA-X ZIP 文件在解压期间发生变化。"));
    }
    Ok(())
}

fn safe_archive_path(entry: &zip::read::ZipFile<'_>) -> Result<PathBuf, AppError> {
    let name = entry.name();
    if name.contains('\\') || name.contains(':') || name.as_bytes().contains(&0) {
        return Err(AppError::new("YARA-X ZIP 含有不安全的路径字符。"));
    }
    let relative = entry
        .enclosed_name()
        .ok_or_else(|| AppError::new("YARA-X ZIP 含有绝对路径或路径穿越条目。"))?;
    if relative
        .components()
        .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
    {
        return Err(AppError::new("YARA-X ZIP 含有不安全的路径组件。"));
    }
    Ok(relative)
}

fn compile_rule_tree(
    rules_directory: &Path,
    workspace: &Path,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<usize, AppError> {
    let rules_root = fs::canonicalize(rules_directory)
        .map_err(|error| AppError::new(format!("解析 ReversingLabs 规则目录失败：{error}")))?;
    let mut pending = vec![(rules_root.clone(), 0usize)];
    let mut sources = Vec::new();
    let mut source_bytes = 0u64;
    while let Some((directory, depth)) = pending.pop() {
        check_update_deadline(started, cancellation)?;
        if depth > MAX_RULE_DEPTH {
            return Err(AppError::new("ReversingLabs 规则目录深度超过安全限制。"));
        }
        for entry in fs::read_dir(&directory)
            .map_err(|error| AppError::new(format!("读取 ReversingLabs 规则目录失败：{error}")))?
        {
            check_update_deadline(started, cancellation)?;
            let path = entry
                .map_err(|error| {
                    AppError::new(format!("读取 ReversingLabs 规则目录失败：{error}"))
                })?
                .path();
            let metadata = fs::symlink_metadata(&path).map_err(|error| {
                AppError::new(format!("读取 ReversingLabs 规则属性失败：{error}"))
            })?;
            if metadata.file_type().is_symlink() {
                return Err(AppError::new("ReversingLabs 规则树包含符号链接。"));
            }
            if metadata.is_dir() {
                pending.push((path, depth + 1));
            } else if metadata.is_file()
                && path.extension().is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("yar") || extension.eq_ignore_ascii_case("yara")
                })
            {
                if metadata.len() > MAX_RULE_FILE_BYTES || sources.len() >= MAX_RULE_FILES {
                    return Err(AppError::new("ReversingLabs 规则文件超出安全上限。"));
                }
                source_bytes = source_bytes.saturating_add(metadata.len());
                if source_bytes > MAX_RULE_SOURCE_BYTES {
                    return Err(AppError::new("ReversingLabs 规则源总大小超过 512 MiB。"));
                }
                let relative = path
                    .strip_prefix(&rules_root)
                    .map_err(|_| AppError::new("ReversingLabs 规则文件越过规则目录。"))?
                    .to_string_lossy()
                    .replace('\\', "/");
                sources.push((relative, path));
            }
        }
    }
    sources.sort_by(|left, right| left.0.cmp(&right.0));
    if sources.is_empty() {
        return Err(AppError::new("ReversingLabs 规则包中没有 YARA 规则文件。"));
    }
    let mut include_files = HashSet::new();
    let mut include_bytes = 0u64;
    for (_, source_path) in &sources {
        validate_include_tree(
            source_path,
            &rules_root,
            0,
            &mut include_files,
            &mut include_bytes,
            cancellation,
            started,
        )?;
    }
    if include_bytes > MAX_RULE_SOURCE_BYTES {
        return Err(AppError::new(
            "ReversingLabs 规则和包含文件总大小超过 512 MiB。",
        ));
    }
    let mut compiler = Compiler::new();
    compiler
        .relaxed_re_syntax(true)
        .add_include_dir(&rules_root);
    for (index, (_, source_path)) in sources.iter().enumerate() {
        check_update_deadline(started, cancellation)?;
        let source = read_bounded_text(source_path, MAX_RULE_FILE_BYTES, cancellation)?;
        compiler.new_namespace(&format!("ReversingLabs{index}"));
        compiler
            .add_source(source.as_str())
            .map_err(|_| AppError::new("YARA-X 无法编译 ReversingLabs 规则源。"))?;
    }
    check_update_deadline(started, cancellation)?;
    let rules = compiler.build();
    check_update_deadline(started, cancellation)?;
    let rule_count = rules.iter().len();
    if rule_count == 0 {
        return Err(AppError::new("YARA-X 编译结果不包含规则。"));
    }
    let serialized = rules
        .serialize()
        .map_err(|_| AppError::new("YARA-X 无法序列化编译规则。"))?;
    if serialized.len() as u64 > MAX_COMPILED_RULE_BYTES {
        return Err(AppError::new("YARA-X 编译结果超过 512 MiB 限制。"));
    }
    check_cancelled(cancellation)?;
    write_new_file(&workspace.join("yara-rules.yarc"), &serialized)?;
    Ok(rule_count)
}

fn validate_include_tree(
    source_path: &Path,
    root: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    total_bytes: &mut u64,
    cancellation: &CancellationToken,
    started: Instant,
) -> Result<(), AppError> {
    check_update_deadline(started, cancellation)?;
    if depth > MAX_RULE_DEPTH {
        return Err(AppError::new("YARA include 嵌套深度超过安全限制。"));
    }
    let canonical = fs::canonicalize(source_path)
        .map_err(|error| AppError::new(format!("解析 YARA include 文件失败：{error}")))?;
    if !canonical.starts_with(root) {
        return Err(AppError::new("YARA include 路径越过下载的规则目录。"));
    }
    if !visited.insert(canonical.clone()) {
        return Ok(());
    }
    let metadata = fs::symlink_metadata(&canonical)
        .map_err(|error| AppError::new(format!("检查 YARA include 文件失败：{error}")))?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_RULE_FILE_BYTES
    {
        return Err(AppError::new("YARA include 文件不是受限的普通文件。"));
    }
    *total_bytes = total_bytes.saturating_add(metadata.len());
    if *total_bytes > MAX_RULE_SOURCE_BYTES {
        return Err(AppError::new("YARA include 文件总大小超过安全上限。"));
    }
    let source = read_bounded_text(&canonical, MAX_RULE_FILE_BYTES, cancellation)?;
    for include in parse_rule_includes(&source)? {
        let relative = Path::new(&include);
        if relative.is_absolute()
            || include.contains(':')
            || include.contains('\\')
            || relative
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(AppError::new("YARA include 路径必须位于下载的规则目录中。"));
        }
        let parent = canonical
            .parent()
            .ok_or_else(|| AppError::new("YARA include 文件缺少父目录。"))?;
        let included = parent.join(relative);
        validate_include_tree(
            &included,
            root,
            depth + 1,
            visited,
            total_bytes,
            cancellation,
            started,
        )?;
    }
    Ok(())
}

fn parse_rule_includes(source: &str) -> Result<Vec<String>, AppError> {
    let mut without_comments = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut in_block_comment = false;
    let mut in_string = false;
    let mut escaped = false;
    let mut in_line_comment = false;
    while let Some(character) = chars.next() {
        if in_line_comment {
            if character == '\n' {
                in_line_comment = false;
                without_comments.push('\n');
            }
            continue;
        }
        if in_block_comment {
            if character == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_block_comment = false;
                without_comments.push(' ');
            } else if character == '\n' {
                without_comments.push('\n');
            }
            continue;
        }
        if in_string {
            without_comments.push(character);
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        if character == '"' {
            in_string = true;
            without_comments.push(character);
        } else if character == '/' && chars.peek() == Some(&'/') {
            chars.next();
            in_line_comment = true;
        } else if character == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_block_comment = true;
        } else {
            without_comments.push(character);
        }
    }
    if in_block_comment || in_string {
        return Err(AppError::new("YARA 规则源包含未闭合的注释或字符串。"));
    }
    let mut includes = Vec::new();
    for line in without_comments.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("include") else {
            continue;
        };
        if !rest.chars().next().is_some_and(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('"') else {
            return Err(AppError::new("YARA include 必须使用带引号的相对路径。"));
        };
        let Some((path, remainder)) = rest.split_once('"') else {
            return Err(AppError::new("YARA include 路径缺少结束引号。"));
        };
        if path.is_empty()
            || path.contains('\\')
            || path.contains('"')
            || !remainder.trim().is_empty()
        {
            return Err(AppError::new("YARA include 路径或指令格式无效。"));
        }
        includes.push(path.to_owned());
    }
    Ok(includes)
}

fn validate_license(path: &Path, cancellation: &CancellationToken) -> Result<(), AppError> {
    let license = read_bounded_text(path, 128 * 1024, cancellation)?;
    if !license.contains("Permission is hereby granted, free of charge")
        || !license.contains("The above copyright notice and this permission notice")
        || !license.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
    {
        return Err(AppError::new("ReversingLabs 规则许可证校验失败。"));
    }
    Ok(())
}

fn validate_compiled_rules(
    path: &Path,
    cancellation: &CancellationToken,
) -> Result<usize, AppError> {
    let bytes = read_bounded_file(path, MAX_COMPILED_RULE_BYTES, cancellation)?;
    let rules = Rules::deserialize(bytes)
        .map_err(|_| AppError::new("YARA-X 编译规则库无法由当前引擎载入。"))?;
    let count = rules.iter().len();
    if count == 0 {
        return Err(AppError::new("YARA-X 编译规则库不包含规则。"));
    }
    check_cancelled(cancellation)?;
    Ok(count)
}

fn validate_rule_directory(
    directory: &Path,
    expected_commit: &str,
    engine_version: &str,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    validate_directory(directory)?;
    let manifest_bytes = read_bounded_file(
        &directory.join("RuleDatabaseManifest.json"),
        MAX_MANIFEST_BYTES,
        cancellation,
    )?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| AppError::new("YARA-X 规则清单无法解析。"))?;
    let field = |name: &str| manifest.get(name).and_then(serde_json::Value::as_str);
    let actual_commit = field("Commit").unwrap_or_default();
    let actual_engine = field("YaraXVersion").unwrap_or_default();
    let rule_count = manifest
        .get("RuleCount")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default();
    let expected_hash = field("CompiledRulesSha256").unwrap_or_default();
    let archive_hash = field("ArchiveSha256").unwrap_or_default();
    if !actual_commit.eq_ignore_ascii_case(expected_commit)
        || actual_engine != engine_version
        || rule_count == 0
        || field("Engine") != Some("YARA-X")
        || field("RuleSource") != Some("ReversingLabs/reversinglabs-yara-rules")
        || field("License") != Some("MIT")
        || field("LicensePath") != Some("LICENSE")
        || !valid_sha256(expected_hash)
        || !valid_sha256(archive_hash)
    {
        return Err(AppError::new(
            "YARA-X 活动规则库清单无效或与当前引擎不匹配。",
        ));
    }
    validate_license(&directory.join("LICENSE"), cancellation)?;
    let compiled = read_bounded_file(
        &directory.join("yara-rules.yarc"),
        MAX_COMPILED_RULE_BYTES,
        cancellation,
    )?;
    let actual_hash = format!("{:x}", Sha256::digest(&compiled));
    if !actual_hash.eq_ignore_ascii_case(expected_hash) {
        return Err(AppError::new("YARA-X 编译规则库 SHA-256 校验失败。"));
    }
    let rules = Rules::deserialize(compiled)
        .map_err(|_| AppError::new("YARA-X 编译规则库无法由当前引擎载入。"))?;
    if usize::try_from(rule_count).ok() != Some(rules.iter().len()) || rules.iter().len() == 0 {
        return Err(AppError::new("YARA-X 编译规则数与活动清单不匹配。"));
    }
    check_cancelled(cancellation)?;
    Ok(())
}

fn write_active_version(database_root: &Path, version: &str) -> Result<(), AppError> {
    ensure_directory(database_root)?;
    let active = database_root.join("ActiveVersion.txt");
    match fs::symlink_metadata(&active) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err(AppError::new("YARA-X ActiveVersion.txt 必须是普通文件。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(AppError::new(format!("检查 YARA-X 活动版本失败：{error}"))),
    }
    let temporary = database_root.join(format!("ActiveVersion-{}.tmp", unique_suffix()));
    let mut file = create_private_file(&temporary)?;
    file.write_all(version.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| AppError::new(format!("写入 YARA-X 活动版本失败：{error}")))?;
    fs::rename(&temporary, &active)
        .map_err(|error| AppError::new(format!("原子切换 YARA-X 活动规则版本失败：{error}")))?;
    sync_directory(database_root)
}

fn prune_old_versions(
    versions: &Path,
    previous_version: Option<&str>,
    new_version: &str,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    let protected = previous_version
        .into_iter()
        .chain(std::iter::once(new_version))
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    let mut owned_versions = Vec::new();
    for entry in fs::read_dir(versions)
        .map_err(|error| AppError::new(format!("读取 YARA-X 版本目录失败：{error}")))?
    {
        check_cancelled(cancellation)?;
        let path = entry
            .map_err(|error| AppError::new(format!("读取 YARA-X 版本目录失败：{error}")))?
            .path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(AppError::new(format!("检查 YARA-X 版本目录失败：{error}")));
            }
        };
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some((commit, engine_version)) = name.split_once('-') else {
            continue;
        };
        if commit.len() != 40
            || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
            || engine_version.is_empty()
            || !engine_version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte))
        {
            continue;
        }
        let manifest = match read_bounded_file(
            &path.join("RuleDatabaseManifest.json"),
            MAX_MANIFEST_BYTES,
            cancellation,
        ) {
            Ok(bytes) => bytes,
            Err(error) if cancellation.is_cancelled() => return Err(error),
            Err(_) => continue,
        };
        let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&manifest) else {
            continue;
        };
        let field = |name: &str| manifest.get(name).and_then(serde_json::Value::as_str);
        if field("Engine") != Some("YARA-X")
            || field("RuleSource") != Some("ReversingLabs/reversinglabs-yara-rules")
            || field("License") != Some("MIT")
            || field("Commit").is_none_or(|value| !value.eq_ignore_ascii_case(commit))
            || field("YaraXVersion") != Some(engine_version)
        {
            continue;
        }
        let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
        owned_versions.push((name.to_owned(), path, modified));
    }
    owned_versions.sort_by(|left, right| right.2.cmp(&left.2));
    let mut retained_count = owned_versions
        .iter()
        .filter(|(name, _, _)| protected.contains(name))
        .count();
    for (name, path, _) in owned_versions {
        check_cancelled(cancellation)?;
        if protected.contains(&name) {
            continue;
        }
        if retained_count < MAX_INSTALLED_RULE_VERSIONS {
            retained_count += 1;
            continue;
        }
        fs::remove_dir_all(&path)
            .map_err(|error| AppError::new(format!("清理旧 YARA-X 规则版本失败：{error}")))?;
    }
    sync_directory(versions)
}

fn read_bounded_text(
    path: &Path,
    maximum: u64,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    let bytes = read_bounded_file(path, maximum, cancellation)?;
    String::from_utf8(bytes).map_err(|_| AppError::new("YARA-X 规则源不是有效 UTF-8。"))
}

fn read_bounded_file(
    path: &Path,
    maximum: u64,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, AppError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("YARA-X 规则资源不可用：{error}")))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > maximum {
        return Err(AppError::new(
            "YARA-X 规则资源不是有效的普通文件或超过大小上限。",
        ));
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY);
    let mut file = options
        .open(path)
        .map_err(|error| AppError::new(format!("安全打开 YARA-X 规则资源失败：{error}")))?;
    let opened = file
        .metadata()
        .map_err(|error| AppError::new(format!("读取 YARA-X 规则文件句柄失败：{error}")))?;
    if !opened.is_file() || file_identity(&opened) != file_identity(&metadata) {
        return Err(AppError::new("YARA-X 规则资源在读取前发生变化。"));
    }
    let mut bytes = Vec::with_capacity(metadata.len().min(1024 * 1024) as usize);
    let mut buffer = [0u8; 64 * 1024];
    loop {
        check_cancelled(cancellation)?;
        let count = file
            .read(&mut buffer)
            .map_err(|error| AppError::new(format!("读取 YARA-X 规则资源失败：{error}")))?;
        if count == 0 {
            break;
        }
        if bytes.len().saturating_add(count) as u64 > maximum {
            return Err(AppError::new("YARA-X 规则资源超过大小上限。"));
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    if file
        .metadata()
        .ok()
        .is_none_or(|after| file_identity(&after) != file_identity(&opened))
    {
        return Err(AppError::new("YARA-X 规则资源在读取期间发生变化。"));
    }
    Ok(bytes)
}

fn create_private_file(path: &Path) -> Result<File, AppError> {
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    options
        .open(path)
        .map_err(|error| AppError::new(format!("创建 YARA-X 暂存文件失败：{error}")))
}

fn write_new_file(path: &Path, contents: &[u8]) -> Result<(), AppError> {
    let mut file = create_private_file(path)?;
    file.write_all(contents)
        .and_then(|()| file.sync_all())
        .map_err(|error| AppError::new(format!("写入 YARA-X 暂存文件失败：{error}")))
}

fn create_private_directories(root: &Path, destination: &Path) -> Result<(), AppError> {
    let relative = destination
        .strip_prefix(root)
        .map_err(|_| AppError::new("YARA-X 暂存目录越过工作区。"))?;
    let mut current = root.to_path_buf();
    ensure_directory(&current)?;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(AppError::new("YARA-X 暂存目录包含不安全路径组件。"));
        };
        current.push(name);
        ensure_directory(&current)?;
    }
    Ok(())
}

fn ensure_private_children(root: &Path, relative: &Path) -> Result<(), AppError> {
    if !root.is_absolute()
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(AppError::new("YARA-X 用户数据目录路径无效。"));
    }
    ensure_directory(root)?;
    create_private_directories(root, &root.join(relative))
}

fn ensure_directory(path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            if metadata.mode() & 0o077 != 0 {
                fs::set_permissions(path, fs::Permissions::from_mode(0o700))
                    .map_err(|error| AppError::new(format!("限制 YARA-X 目录权限失败：{error}")))?;
            }
            Ok(())
        }
        Ok(_) => Err(AppError::new("YARA-X 数据路径包含非目录或符号链接。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path)
                .map_err(|error| AppError::new(format!("创建 YARA-X 数据目录失败：{error}")))?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))
                .map_err(|error| AppError::new(format!("设置 YARA-X 目录权限失败：{error}")))
        }
        Err(error) => Err(AppError::new(format!("检查 YARA-X 数据目录失败：{error}"))),
    }
}

fn validate_directory(path: &Path) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("YARA-X 规则目录不可用：{error}")))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(AppError::new("YARA-X 规则目录必须是普通目录。"));
    }
    Ok(())
}

fn sha256_file(path: &Path, cancellation: &CancellationToken) -> Result<String, AppError> {
    let mut file = File::open(path)
        .map_err(|error| AppError::new(format!("打开 YARA-X 文件计算 SHA-256 失败：{error}")))?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 128 * 1024];
    loop {
        check_cancelled(cancellation)?;
        let count = file
            .read(&mut buffer)
            .map_err(|error| AppError::new(format!("计算 YARA-X 文件 SHA-256 失败：{error}")))?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn sync_directory(path: &Path) -> Result<(), AppError> {
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| AppError::new(format!("刷新 YARA-X 目录变更失败：{error}")))
}

fn file_identity(metadata: &fs::Metadata) -> (u64, u64, u64, i64, i64) {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.len(),
        metadata.mtime(),
        metadata.mtime_nsec(),
    )
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("YARA-X 更新已取消。"))
    } else {
        Ok(())
    }
}

fn check_update_deadline(
    started: Instant,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    check_cancelled(cancellation)?;
    if started.elapsed() > MAX_UPDATE_DURATION {
        return Err(AppError::new("YARA-X 更新超过 30 分钟安全时限。"));
    }
    Ok(())
}

fn maintenance_result(
    component: &str,
    status: YaraMaintenanceStatus,
    current_version: Option<String>,
    latest_version: Option<String>,
    detail: Option<String>,
    message: impl Into<String>,
    output: impl Into<String>,
    started: Instant,
) -> YaraMaintenanceResult {
    YaraMaintenanceResult {
        component: component.to_owned(),
        status,
        current_version,
        latest_version,
        detail,
        elapsed_milliseconds: started.elapsed().as_millis(),
        output: output.into(),
        message: message.into(),
    }
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn unique_suffix() -> String {
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    format!("{}-{id}", std::process::id())
}

struct TemporaryFile {
    path: PathBuf,
}

impl TemporaryFile {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

struct TemporaryDirectory {
    path: PathBuf,
    keep: bool,
}

impl TemporaryDirectory {
    fn create(parent: &Path, prefix: &str) -> Result<Self, AppError> {
        let path = parent.join(format!("{prefix}-{}", unique_suffix()));
        fs::create_dir(&path)
            .map_err(|error| AppError::new(format!("创建 YARA-X 暂存目录失败：{error}")))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
            .map_err(|error| AppError::new(format!("设置 YARA-X 暂存目录权限失败：{error}")))?;
        Ok(Self { path, keep: false })
    }

    fn keep(&mut self) {
        self.keep = true;
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}
