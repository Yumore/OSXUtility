use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::yara_scan::{
    scan_status, validate_custom_path, YaraFinding, YaraScanRequest, YaraScanResult,
    YaraScanStatus, YaraScanner,
};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use yara_x::{Rules, Scanner};

#[path = "posix_yara_scanner/posix_yara_maintenance.rs"]
mod posix_yara_maintenance;
pub use posix_yara_maintenance::PosixYaraMaintainer;

const MAX_COMPILED_RULE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_SCAN_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_SCAN_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_SCAN_FILES: usize = 250_000;
const MAX_SCAN_DIRECTORIES: usize = 100_000;
const MAX_FINDINGS: usize = 100_000;
const MAX_REPORTED_FINDINGS: usize = 500;
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const PER_FILE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_SCAN_DURATION: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, Default)]
pub struct PosixYaraScanner {
    active_cancellation: Arc<Mutex<Option<CancellationToken>>>,
}

impl YaraScanner for PosixYaraScanner {
    fn scan(&self, request: &YaraScanRequest) -> Result<YaraScanResult, AppError> {
        let cancellation = CancellationToken::default();
        *self
            .active_cancellation
            .lock()
            .map_err(|_| AppError::new("YARA-X 扫描状态锁不可用。"))? = Some(cancellation.clone());
        let result = scan_request(request, &cancellation);
        if let Ok(mut active) = self.active_cancellation.lock() {
            *active = None;
        }
        result
    }

    fn ensure_local_scan_ready(&self) -> Result<(), AppError> {
        let (rules, _) = active_rules()?;
        drop(rules);
        Ok(())
    }

    fn cancel_scan(&self) -> Result<(), AppError> {
        if let Ok(active) = self.active_cancellation.lock() {
            if let Some(token) = active.as_ref() {
                token.cancel();
                return Ok(());
            }
        }
        Err(AppError::new("当前没有正在运行的 YARA-X 扫描。"))
    }
}

fn scan_request(
    request: &YaraScanRequest,
    cancellation: &CancellationToken,
) -> Result<YaraScanResult, AppError> {
    let target = if let Some(path) = validate_custom_path(request.custom_path.as_deref())? {
        PathBuf::from(path)
    } else {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| AppError::new("无法确定当前用户目录。"))?
    };
    let target = fs::canonicalize(&target)
        .map_err(|error| AppError::new(format!("解析 YARA-X 扫描目标失败：{error}")))?;
    let metadata = fs::symlink_metadata(&target)
        .map_err(|error| AppError::new(format!("读取 YARA-X 扫描目标失败：{error}")))?;
    if metadata.file_type().is_symlink() || !(metadata.is_dir() || metadata.is_file()) {
        return Err(AppError::new("YARA-X 扫描目标必须是普通文件或目录。"));
    }
    let started = Instant::now();
    let (rules, commit) = active_rules()?;
    let mut incomplete = false;
    let files = discover_files(&target, cancellation, &mut incomplete)?;
    let (findings, scan_incomplete, scan_cancelled, output) =
        scan_files(&rules, &files, &target, cancellation, incomplete)?;
    let incomplete = scan_incomplete;
    let cancelled = scan_cancelled || cancellation.is_cancelled();
    let finding_count = findings.len();
    let status = scan_status(
        if incomplete { Some(10) } else { Some(0) },
        finding_count,
        cancelled,
        incomplete,
    );
    let message = match status {
        YaraScanStatus::Success => "YARA-X 扫描完成，未发现规则匹配。".to_owned(),
        YaraScanStatus::Partial if cancelled => "YARA-X 扫描已取消。".to_owned(),
        YaraScanStatus::Partial if incomplete => {
            "YARA-X 扫描未能覆盖全部目标文件或达到安全上限，结果可能不完整。".to_owned()
        }
        YaraScanStatus::Partial => format!(
            "YARA-X 规则匹配 {} 个文件/规则组合；仅报告结果，不自动隔离或删除。",
            finding_count
        ),
        YaraScanStatus::Failure => "YARA-X 扫描失败，未能完成目标检查。".to_owned(),
        YaraScanStatus::Cancelled => "YARA-X 扫描已取消。".to_owned(),
    };
    Ok(YaraScanResult {
        status,
        target_path: target.display().to_string(),
        engine_version: yara_x::VERSION.to_owned(),
        rule_commit: commit,
        match_count: finding_count,
        findings: findings.into_iter().take(MAX_REPORTED_FINDINGS).collect(),
        exit_code: if cancelled {
            None
        } else if incomplete {
            Some(10)
        } else {
            Some(0)
        },
        elapsed_milliseconds: started.elapsed().as_millis(),
        output,
        message,
    })
}

fn discover_files(
    target: &Path,
    cancellation: &CancellationToken,
    incomplete: &mut bool,
) -> Result<Vec<PathBuf>, AppError> {
    let mut files = Vec::new();
    let target_metadata = fs::symlink_metadata(target)
        .map_err(|error| AppError::new(format!("读取 YARA-X 扫描目标失败：{error}")))?;
    if target_metadata.is_file() {
        return Ok(vec![target.to_path_buf()]);
    }
    let mut directories = vec![target.to_path_buf()];
    let mut visited_directories = 0usize;
    while let Some(directory) = directories.pop() {
        if cancellation.is_cancelled() {
            *incomplete = true;
            return Ok(files);
        }
        visited_directories = visited_directories.saturating_add(1);
        if visited_directories > MAX_SCAN_DIRECTORIES {
            *incomplete = true;
            break;
        }
        let canonical_directory = match fs::canonicalize(&directory) {
            Ok(path) if path.starts_with(target) => path,
            _ => {
                *incomplete = true;
                continue;
            }
        };
        let directory_metadata = match fs::symlink_metadata(&canonical_directory) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
            _ => {
                *incomplete = true;
                continue;
            }
        };
        let directory_identity = file_identity(&directory_metadata);
        let files_before = files.len();
        let directories_before = directories.len();
        let entries = match fs::read_dir(&canonical_directory) {
            Ok(entries) => entries,
            Err(_) => {
                *incomplete = true;
                continue;
            }
        };
        for entry in entries {
            if cancellation.is_cancelled() {
                *incomplete = true;
                return Ok(files);
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    *incomplete = true;
                    continue;
                }
            };
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    *incomplete = true;
                    continue;
                }
            };
            if metadata.file_type().is_symlink() {
                *incomplete = true;
            } else if metadata.is_dir() {
                if visited_directories.saturating_add(directories.len()) >= MAX_SCAN_DIRECTORIES {
                    *incomplete = true;
                } else {
                    directories.push(path);
                }
            } else if metadata.is_file() {
                if files.len() >= MAX_SCAN_FILES {
                    *incomplete = true;
                    return Ok(files);
                }
                files.push(path);
            }
        }
        let unchanged = fs::canonicalize(&directory).ok().as_deref()
            == Some(canonical_directory.as_path())
            && fs::symlink_metadata(&canonical_directory)
                .ok()
                .filter(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
                .is_some_and(|metadata| file_identity(&metadata) == directory_identity);
        if !unchanged {
            *incomplete = true;
            files.truncate(files_before);
            directories.truncate(directories_before);
        }
    }
    files.sort();
    Ok(files)
}

fn scan_files(
    rules: &Rules,
    files: &[PathBuf],
    allowed_root: &Path,
    cancellation: &CancellationToken,
    initially_incomplete: bool,
) -> Result<(Vec<YaraFinding>, bool, bool, String), AppError> {
    let mut scanner = Scanner::new(rules);
    scanner.max_matches_per_pattern(1_000_000);
    let mut findings = Vec::new();
    let mut total_bytes = 0u64;
    let mut incomplete = initially_incomplete;
    let mut output = Vec::new();
    let started = Instant::now();
    for path in files {
        if cancellation.is_cancelled() {
            return Ok((findings, true, true, String::new()));
        }
        if started.elapsed() >= MAX_SCAN_DURATION {
            incomplete = true;
            break;
        }
        let remaining_bytes = MAX_SCAN_TOTAL_BYTES.saturating_sub(total_bytes);
        if remaining_bytes == 0 {
            incomplete = true;
            break;
        }
        let file_limit = MAX_SCAN_FILE_BYTES.min(remaining_bytes);
        let (bytes, file, identity) = match open_scan_file(path, allowed_root, file_limit) {
            Ok(file) => file,
            Err(_) => {
                incomplete = true;
                continue;
            }
        };
        let file_size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        total_bytes = total_bytes.saturating_add(file_size);
        scanner.set_timeout(PER_FILE_TIMEOUT);
        let results = match scanner.scan(&bytes) {
            Ok(results) => results,
            Err(yara_x::ScanError::Timeout) => {
                incomplete = true;
                continue;
            }
            Err(_) => {
                incomplete = true;
                continue;
            }
        };
        if !scan_file_unchanged(path, allowed_root, &file, identity) {
            incomplete = true;
            continue;
        }
        let mut file_findings = Vec::new();
        for rule in results.matching_rules() {
            if findings.len().saturating_add(file_findings.len()) >= MAX_FINDINGS {
                incomplete = true;
                break;
            }
            let metadata = metadata_object(rule.metadata().into_json());
            let description = metadata
                .get("description")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(|value| value.chars().take(512).collect());
            file_findings.push(YaraFinding {
                path: path.display().to_string(),
                rule: rule.identifier().to_owned(),
                description,
            });
        }
        if !file_findings.is_empty() {
            let record = serde_json::json!({
                "path": path.to_string_lossy(),
                "rules": file_findings.iter().map(|finding| {
                    serde_json::json!({
                        "identifier": finding.rule,
                        "meta": { "description": finding.description },
                    })
                }).collect::<Vec<_>>(),
            });
            let line = serde_json::to_vec(&record)
                .map_err(|error| AppError::new(format!("序列化 YARA-X 结果失败：{error}")))?;
            if output.len().saturating_add(line.len()).saturating_add(1) > MAX_OUTPUT_BYTES {
                incomplete = true;
                break;
            }
            output.extend_from_slice(&line);
            output.push(b'\n');
            findings.extend(file_findings);
            if findings.len() >= MAX_FINDINGS {
                incomplete = true;
                break;
            }
        }
    }
    let output = String::from_utf8_lossy(&output).into_owned();
    Ok((findings, incomplete, false, output))
}

fn open_scan_file(
    path: &Path,
    allowed_root: &Path,
    maximum_bytes: u64,
) -> Result<(Vec<u8>, File, (u64, u64, u64, i64, i64)), String> {
    let canonical = fs::canonicalize(path).map_err(|_| "YARA scan file is unavailable.")?;
    if !canonical.starts_with(allowed_root) {
        return Err("YARA scan file is outside the selected root.".to_owned());
    }
    let before = fs::symlink_metadata(&canonical).map_err(|_| "YARA scan file is unavailable.")?;
    if before.file_type().is_symlink() || !before.is_file() || before.len() > maximum_bytes {
        return Err("YARA scan file is not a bounded regular file.".to_owned());
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY);
    let mut file = options
        .open(&canonical)
        .map_err(|_| "YARA scan file could not be opened safely.")?;
    let opened = file
        .metadata()
        .map_err(|_| "YARA scan file handle is unavailable.")?;
    let identity = file_identity(&opened);
    if !opened.is_file() || identity != file_identity(&before) {
        return Err("YARA scan file changed while it was opened.".to_owned());
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    file.by_ref()
        .take(maximum_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| "YARA scan file could not be read safely.")?;
    if bytes.len() as u64 > maximum_bytes
        || file
            .metadata()
            .ok()
            .map_or(true, |metadata| file_identity(&metadata) != identity)
    {
        return Err("YARA scan file exceeds the size limit.".to_owned());
    }
    Ok((bytes, file, identity))
}

fn scan_file_unchanged(
    path: &Path,
    allowed_root: &Path,
    file: &File,
    identity: (u64, u64, u64, i64, i64),
) -> bool {
    fs::canonicalize(path).ok().is_some_and(|canonical| {
        canonical.starts_with(allowed_root)
            && fs::symlink_metadata(&canonical)
                .ok()
                .filter(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
                .is_some_and(|metadata| file_identity(&metadata) == identity)
            && file
                .metadata()
                .ok()
                .is_some_and(|metadata| file_identity(&metadata) == identity)
    })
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

fn active_rules() -> Result<(Rules, String), AppError> {
    let mut last_error = None;
    for database_root in find_database_roots() {
        match active_rules_from_root(&database_root) {
            Ok(rules) => return Ok(rules),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        AppError::new("未找到 YARA-X 活动规则库；请提供有效的 databases/yaraX 资源。")
    }))
}

fn active_rules_from_root(database_root: &Path) -> Result<(Rules, String), AppError> {
    validate_directory(&database_root)?;
    let active_path = database_root.join("ActiveVersion.txt");
    let active = read_bounded_regular_file(&active_path, 256)?;
    let version = std::str::from_utf8(&active)
        .map_err(|_| AppError::new("YARA-X 活动规则库版本格式无效。"))?
        .trim();
    let (commit, version_number) = version
        .split_once('-')
        .ok_or_else(|| AppError::new("YARA-X 活动规则库版本格式无效。"))?;
    if commit.len() != 40
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !valid_version(version_number)
    {
        return Err(AppError::new("YARA-X 活动规则库版本格式无效。"));
    }
    let directory = database_root.join("versions").join(version);
    validate_directory(&database_root.join("versions"))?;
    validate_directory(&directory)?;
    let manifest_bytes = read_bounded_regular_file(
        &directory.join("RuleDatabaseManifest.json"),
        MAX_MANIFEST_BYTES,
    )?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| AppError::new("YARA-X 规则清单无法解析。"))?;
    let field = |name: &str| manifest.get(name).and_then(serde_json::Value::as_str);
    let manifest_commit = field("Commit").unwrap_or_default();
    let engine_version = field("YaraXVersion").unwrap_or_default();
    let rule_count = manifest
        .get("RuleCount")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default();
    let expected_hash = field("CompiledRulesSha256").unwrap_or_default();
    if manifest_commit != commit
        || engine_version != yara_x::VERSION
        || engine_version != version_number
        || rule_count == 0
        || field("Engine") != Some("YARA-X")
        || field("RuleSource") != Some("ReversingLabs/reversinglabs-yara-rules")
        || field("License") != Some("MIT")
        || field("LicensePath") != Some("LICENSE")
        || !valid_sha256(expected_hash)
    {
        return Err(AppError::new(
            "YARA-X 活动规则库清单无效或与当前引擎不匹配。",
        ));
    }
    let license = read_bounded_regular_file(&directory.join("LICENSE"), 128 * 1024)?;
    let license = String::from_utf8_lossy(&license);
    if !license.contains("Permission is hereby granted, free of charge")
        || !license.contains("The above copyright notice and this permission notice")
        || !license.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
    {
        return Err(AppError::new("YARA-X 规则许可证校验失败。"));
    }
    let compiled_path = directory.join("yara-rules.yarc");
    let compiled = read_bounded_regular_file(&compiled_path, MAX_COMPILED_RULE_BYTES)?;
    let actual_hash = format!("{:x}", Sha256::digest(&compiled));
    if !actual_hash.eq_ignore_ascii_case(expected_hash) {
        return Err(AppError::new("YARA-X 编译规则库 SHA-256 校验失败。"));
    }
    let rules = Rules::deserialize(compiled)
        .map_err(|_| AppError::new("YARA-X 编译规则库无法由当前引擎载入。"))?;
    if usize::try_from(rule_count).ok() != Some(rules.iter().len()) || rules.iter().len() == 0 {
        return Err(AppError::new("YARA-X 编译规则数与活动清单不匹配。"));
    }
    Ok((rules, commit.to_ascii_lowercase()))
}

fn find_database_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(database_root) = posix_yara_maintenance::user_database_root() {
        push_database_root(&mut roots, database_root);
    }
    let executable = std::env::current_exe().ok();
    if let Some(executable) = executable.as_deref() {
        for ancestor in executable.ancestors() {
            for candidate in [
                ancestor.join("databases/yaraX"),
                ancestor.join("Resources/databases/yaraX"),
                ancestor.join("Contents/Resources/databases/yaraX"),
            ] {
                push_database_root(&mut roots, candidate);
            }
        }
    }
    #[cfg(target_os = "linux")]
    append_linux_data_roots(&mut roots, executable.as_deref());
    roots
}

fn push_database_root(roots: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !roots.contains(&candidate) {
        roots.push(candidate);
    }
}

#[cfg(target_os = "linux")]
fn append_linux_data_roots(roots: &mut Vec<PathBuf>, executable: Option<&Path>) {
    let mut data_directories = Vec::new();

    if let Some(app_directory) = std::env::var_os("APPDIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        data_directories.push(app_directory.join("usr/share"));
    }

    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".local/share"))
        });
    if let Some(data_home) = data_home {
        data_directories.push(data_home);
    }

    if let Some(data_dirs) = std::env::var_os("XDG_DATA_DIRS").filter(|value| !value.is_empty()) {
        data_directories
            .extend(std::env::split_paths(&data_dirs).filter(|path| path.is_absolute()));
    } else {
        data_directories.extend([
            PathBuf::from("/usr/local/share"),
            PathBuf::from("/usr/share"),
        ]);
    }

    // A package may install shared resources beside the executable prefix (for example,
    // /usr/bin/osxutility-unified with data in /usr/share/osxutility).
    if let Some(executable) = executable {
        for ancestor in executable.ancestors() {
            data_directories.push(ancestor.join("share"));
        }
    }

    for data_directory in data_directories {
        for application_directory in ["osxutility", "OSXUtility"] {
            push_database_root(
                roots,
                data_directory
                    .join(application_directory)
                    .join("databases/yaraX"),
            );
        }
    }
}

fn validate_directory(path: &Path) -> Result<(), AppError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| AppError::new("YARA-X 规则目录不可用。"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(AppError::new("YARA-X 规则目录必须是普通目录。"));
    }
    Ok(())
}

fn read_bounded_regular_file(path: &Path, maximum: u64) -> Result<Vec<u8>, AppError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| AppError::new("YARA-X 规则资源不可用。"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > maximum {
        return Err(AppError::new("YARA-X 规则资源不是有效的普通文件。"));
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOCTTY);
    let mut file = options
        .open(path)
        .map_err(|_| AppError::new("YARA-X 规则资源无法安全读取。"))?;
    let opened = file
        .metadata()
        .map_err(|_| AppError::new("YARA-X 规则资源句柄不可用。"))?;
    if !opened.is_file() || file_identity(&opened) != file_identity(&metadata) {
        return Err(AppError::new("YARA-X 规则资源在读取期间发生变化。"));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.by_ref()
        .take(maximum.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| AppError::new("YARA-X 规则资源读取失败。"))?;
    if bytes.len() as u64 > maximum {
        return Err(AppError::new("YARA-X 规则资源超过安全上限。"));
    }
    Ok(bytes)
}

fn metadata_object(value: serde_json::Value) -> serde_json::Value {
    let mut metadata = serde_json::Map::new();
    if let serde_json::Value::Array(entries) = value {
        for entry in entries {
            let Some(parts) = entry.as_array() else {
                continue;
            };
            let (Some(name), Some(value)) = (
                parts.first().and_then(serde_json::Value::as_str),
                parts.get(1).cloned(),
            ) else {
                continue;
            };
            metadata.insert(name.to_owned(), value);
        }
    }
    serde_json::Value::Object(metadata)
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_version(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}
