use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::kudu_malware_rules::{
    compile_rule_sources_with_fallback, KuduMalwareRuleCompileSummary, KuduMalwareRuleFile,
    MAX_RULE_BUNDLE_BYTES, MAX_RULE_COUNT, MAX_RULE_FILE_BYTES,
};
use app_core::yara_scan::{
    parse_ndjson, scan_status, validate_custom_path, YaraScanRequest, YaraScanResult,
    YaraScanStatus, YaraScanner,
};
use app_platform_windows::sha256_file;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use yara_x::{Compiler, Rules, Scanner};

#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use windows::Win32::Foundation::HANDLE;
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ,
};

use crate::{CommandSpec, ProcessRunner};

const MAX_WORKER_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const MAX_WORKER_DIAGNOSTIC_BYTES: usize = 1024 * 1024;
const MAX_COMPILED_RULE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_RULE_SOURCE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_SCAN_LIST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_WORKER_SCAN_FILES: usize = 250_000;
const MAX_WORKER_SCAN_DIRECTORIES: usize = 100_000;
const MAX_WORKER_MATCHES_PER_FILE: usize = 10_000;
const MAX_WORKER_MATCHES: usize = 100_000;
const MAX_KUDU_SCAN_FILES: usize = 128;
const MAX_KUDU_SCAN_FILE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_KUDU_SCAN_BATCH_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RULE_SOURCE_FILES: usize = 100_000;
const MAX_RULE_SOURCE_TREE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_RULE_SOURCE_DEPTH: usize = 64;
const MAX_WORKER_SCAN_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1000;
const GENERIC_SCAN_TIMEOUT: Duration = Duration::from_secs(24 * 60 * 60);
const WORKER_PARTIAL_EXIT_CODE: i32 = 10;
const WORKER_TIMEOUT_EXIT_CODE: i32 = 124;
const MAX_MATCHES_PER_PATTERN: usize = 1_000_000;

#[derive(Clone, Debug, Default)]
pub struct WindowsYaraScanner {
    active_cancellation: Arc<Mutex<Option<CancellationToken>>>,
}

impl YaraScanner for WindowsYaraScanner {
    fn scan(&self, request: &YaraScanRequest) -> Result<YaraScanResult, AppError> {
        #[cfg(windows)]
        {
            let cancellation = CancellationToken::default();
            *self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("YARA-X 扫描状态锁不可用。"))? =
                Some(cancellation.clone());
            let result = scan_with_yarax(request, &cancellation);
            if let Ok(mut active) = self.active_cancellation.lock() {
                *active = None;
            }
            result
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            Err(AppError::new("YARA-X 扫描目前仅支持 Windows。"))
        }
    }

    fn ensure_local_scan_ready(&self) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            let root = application_root()?;
            active_rules(&root, yara_x::VERSION)?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("YARA-X 扫描目前仅支持 Windows。"))
        }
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

#[cfg(windows)]
fn scan_with_yarax(
    request: &YaraScanRequest,
    cancellation: &CancellationToken,
) -> Result<YaraScanResult, AppError> {
    let custom_path = validate_custom_path(request.custom_path.as_deref())?;
    let target = match custom_path.as_deref() {
        Some(path) => PathBuf::from(path),
        None => system_users_path()?,
    };
    let target = std::fs::canonicalize(&target)
        .map_err(|error| AppError::new(format!("解析 YARA-X 扫描目标失败：{error}")))?;
    let root = application_root()?;
    let runtime_version = yara_x::VERSION.to_owned();
    let (rules_directory, manifest) = active_rules(&root, &runtime_version)?;
    if manifest.engine_version != runtime_version {
        return Err(AppError::new(format!(
            "YARA-X 规则由版本 {} 编译，当前随包引擎版本为 {}；请先更新运行时和规则库。",
            manifest.engine_version, runtime_version
        )));
    }
    let compiled = rules_directory.join("yara-rules.yarc");
    let (executable, worker_hash) = internal_worker_executable().map_err(AppError::new)?;
    let execution = ProcessRunner.run_with_output_limits_redacted(
        &CommandSpec {
            executable,
            arguments: worker_arguments(&[
                OsString::from("scan-target"),
                compiled.as_os_str().to_owned(),
                target.as_os_str().to_owned(),
                OsString::from(GENERIC_SCAN_TIMEOUT.as_millis().to_string()),
            ]),
            working_directory: Some(root),
            timeout: Duration::from_secs(24 * 60 * 60),
            expected_sha256: Some(worker_hash),
        },
        cancellation,
        MAX_WORKER_OUTPUT_BYTES,
        MAX_WORKER_DIAGNOSTIC_BYTES,
    )?;
    let findings = parse_ndjson(&execution.stdout);
    let finding_count = findings.len();
    let worker_partial = matches!(execution.exit_code, Some(WORKER_PARTIAL_EXIT_CODE));
    let worker_timed_out = matches!(execution.exit_code, Some(WORKER_TIMEOUT_EXIT_CODE));
    let status = scan_status(
        execution.exit_code,
        finding_count,
        execution.cancelled,
        execution.timed_out || worker_partial || worker_timed_out,
    );
    let message = match status {
        YaraScanStatus::Success => "YARA-X 扫描完成，未发现规则匹配。".to_owned(),
        YaraScanStatus::Partial if worker_partial => {
            "YARA-X 扫描未能覆盖全部目标文件或达到安全上限，结果可能不完整。".to_owned()
        }
        YaraScanStatus::Partial if worker_timed_out || execution.timed_out => {
            "YARA-X 扫描超时，结果可能不完整。".to_owned()
        }
        YaraScanStatus::Partial if finding_count > 0 => format!(
            "YARA-X 规则匹配 {} 个文件/规则组合；仅报告结果，不自动隔离或删除。",
            finding_count
        ),
        YaraScanStatus::Partial => format!(
            "YARA-X 规则匹配 {} 个文件/规则组合；结果可能不完整，未自动隔离或删除。",
            finding_count
        ),
        YaraScanStatus::Failure => format!("YARA-X 扫描失败，退出代码 {:?}。", execution.exit_code),
        YaraScanStatus::Cancelled => "YARA-X 扫描已取消。".to_owned(),
    };
    let output = join_output(&execution.stdout, &execution.stderr)
        .chars()
        .take(200_000)
        .collect();
    Ok(YaraScanResult {
        status,
        target_path: target.display().to_string(),
        engine_version: runtime_version,
        rule_commit: manifest.commit,
        match_count: finding_count,
        findings: findings.into_iter().take(500).collect(),
        exit_code: execution.exit_code,
        elapsed_milliseconds: execution.elapsed.as_millis(),
        output,
        message,
    })
}

#[cfg(windows)]
struct RuleManifest {
    commit: String,
    engine_version: String,
}

#[cfg(windows)]
fn active_rules(root: &Path, engine_version: &str) -> Result<(PathBuf, RuleManifest), AppError> {
    let database_root = root.join(r"databases\yaraX");
    let active = std::fs::read_to_string(database_root.join("ActiveVersion.txt"))
        .map_err(|error| AppError::new(format!("YARA-X 活动规则库不可用：{error}")))?;
    let version = active.trim();
    let (commit, rules_version) = version
        .split_once('-')
        .ok_or_else(|| AppError::new("YARA-X 活动规则库版本格式无效。"))?;
    if commit.len() != 40
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !valid_version(rules_version)
    {
        return Err(AppError::new("YARA-X 活动规则库版本格式无效。"));
    }
    let directory = database_root.join("versions").join(version);
    let manifest_path = directory.join("RuleDatabaseManifest.json");
    let manifest_text = std::fs::read_to_string(&manifest_path)
        .map_err(|error| AppError::new(format!("读取 YARA-X 规则清单失败：{error}")))?;
    let manifest: serde_json::Value = serde_json::from_str(&manifest_text)
        .map_err(|error| AppError::new(format!("解析 YARA-X 规则清单失败：{error}")))?;
    let field = |name: &str| manifest.get(name).and_then(serde_json::Value::as_str);
    let manifest_commit = field("Commit").unwrap_or_default();
    let manifest_version = field("YaraXVersion").unwrap_or_default();
    let rule_count = manifest
        .get("RuleCount")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let compiled_hash = field("CompiledRulesSha256").unwrap_or_default();
    let archive_hash = field("ArchiveSha256").unwrap_or_default();
    let valid_hash =
        |value: &str| value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit());
    if manifest_commit != commit
        || manifest_version != rules_version
        || rule_count == 0
        || field("License") != Some("MIT")
        || field("LicensePath") != Some("LICENSE")
        || !valid_hash(compiled_hash)
        || !valid_hash(archive_hash)
        || rules_version != engine_version
    {
        return Err(AppError::new(
            "YARA-X 活动规则库清单无效或与当前引擎不匹配。",
        ));
    }
    let compiled = directory.join("yara-rules.yarc");
    if sha256_file(&compiled)? != compiled_hash.to_ascii_lowercase() {
        return Err(AppError::new("YARA-X 编译规则库 SHA-256 校验失败。"));
    }
    let license = std::fs::read_to_string(directory.join("LICENSE"))
        .map_err(|error| AppError::new(format!("读取 YARA-X 规则许可证失败：{error}")))?;
    if !license.contains("Permission is hereby granted, free of charge")
        || !license.contains("The above copyright notice and this permission notice")
        || !license.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
    {
        return Err(AppError::new("YARA-X 规则许可证校验失败。"));
    }
    Ok((
        directory,
        RuleManifest {
            commit: commit.to_ascii_lowercase(),
            engine_version: rules_version.to_owned(),
        },
    ))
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
fn system_users_path() -> Result<PathBuf, AppError> {
    let drive = std::env::var_os("SystemDrive")
        .ok_or_else(|| AppError::new("无法读取 SystemDrive 环境变量。"))?;
    let drive = drive.to_string_lossy();
    Ok(PathBuf::from(if drive.ends_with('\\') {
        drive.into_owned()
    } else {
        format!("{drive}\\")
    })
    .join("Users"))
}

fn valid_version(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn join_output(stdout: &str, stderr: &str) -> String {
    match (stdout.trim(), stderr.trim()) {
        ("", _) => stderr.trim().to_owned(),
        (_, "") => stdout.trim().to_owned(),
        (stdout, stderr) => format!("{stdout}\n{stderr}"),
    }
}

#[cfg(windows)]
pub(crate) fn internal_worker_executable() -> Result<(PathBuf, String), String> {
    let current = std::env::current_exe().map_err(|_| "读取 AntiDefender 程序路径失败。")?;
    let candidate = if current
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("antidefender-cli.exe"))
    {
        current
    } else {
        current
            .parent()
            .ok_or("无法确定 AntiDefender 程序目录。")?
            .join("antidefender-cli.exe")
    };
    let executable = canonical_regular_file(&candidate, "AntiDefender CLI")?;
    let digest = sha256_file(&executable).map_err(|_| "校验 AntiDefender CLI 失败。")?;
    Ok((executable, digest))
}

pub(crate) fn worker_arguments(arguments: &[OsString]) -> Vec<OsString> {
    let mut result = Vec::with_capacity(arguments.len() + 1);
    result.push(OsString::from("--internal-yara-worker"));
    result.extend(arguments.iter().cloned());
    result
}

pub fn run_yara_worker(args: &[OsString]) -> Result<(), (u8, String)> {
    #[cfg(not(windows))]
    {
        let _ = args;
        Err((2, "YARA-X worker is available only on Windows.".to_owned()))
    }
    #[cfg(windows)]
    {
        run_yara_worker_windows(args)
    }
}

#[cfg(windows)]
fn run_yara_worker_windows(args: &[OsString]) -> Result<(), (u8, String)> {
    let mode = args
        .first()
        .and_then(|arg| arg.to_str())
        .ok_or((2, "Invalid YARA-X worker protocol.".to_owned()))?;
    match mode {
        "scan-target" if args.len() == 4 => {
            let root = worker_application_root().map_err(worker_error)?;
            let runtime_version = yara_x::VERSION.to_owned();
            let (rules_directory, _) = active_rules(&root, &runtime_version)
                .map_err(|error| worker_error(error.to_string()))?;
            let rules_path = path_argument(&args[1])?;
            let expected_rules_path = canonical_regular_file(
                &rules_directory.join("yara-rules.yarc"),
                "active YARA-X rules",
            )
            .map_err(worker_error)?;
            let rules_path =
                canonical_regular_file(&rules_path, "active YARA-X rules").map_err(worker_error)?;
            if !same_path(&rules_path, &expected_rules_path) {
                return Err((
                    2,
                    "YARA-X rules are outside the active rule set.".to_owned(),
                ));
            }
            let target_path = path_argument(&args[2])?;
            ensure_no_reparse_ancestors(&target_path).map_err(worker_error)?;
            let target = canonical_path(&target_path, "scan target").map_err(worker_error)?;
            let timeout = parse_timeout(&args[3])?;
            let rules = load_compiled_rules(&rules_path).map_err(worker_error)?;
            let (files, incomplete) = discover_target_files(&target);
            let outcome = scan_worker_files(&rules, &files, &target, timeout, incomplete, true)
                .map_err(worker_error)?;
            if outcome.timed_out {
                return Err((
                    WORKER_TIMEOUT_EXIT_CODE as u8,
                    "YARA-X scan reached the per-file timeout.".to_owned(),
                ));
            }
            if outcome.incomplete {
                return Err((
                    WORKER_PARTIAL_EXIT_CODE as u8,
                    "YARA-X scan completed with bounded or inaccessible files.".to_owned(),
                ));
            }
            Ok(())
        }
        "scan-list" if args.len() == 5 => {
            let rules_path = path_argument(&args[1])?;
            let list_path = path_argument(&args[2])?;
            let workspace_path = path_argument(&args[3])?;
            let timeout = parse_timeout(&args[4])?;
            ensure_no_reparse_ancestors(&workspace_path).map_err(worker_error)?;
            let workspace = validate_kudu_workspace(&workspace_path).map_err(worker_error)?;
            let expected_rules =
                canonical_regular_file(&workspace.join("kudu-rules.yarc"), "Kudu YARA rules")
                    .map_err(worker_error)?;
            let rules_path =
                canonical_regular_file(&rules_path, "Kudu YARA rules").map_err(worker_error)?;
            if !same_path(&rules_path, &expected_rules) {
                return Err((
                    2,
                    "Kudu YARA rules are outside the private workspace.".to_owned(),
                ));
            }
            let list_path =
                canonical_regular_file(&list_path, "Kudu YARA scan list").map_err(worker_error)?;
            validate_workspace_child(&list_path, &workspace, "scan-list-").map_err(worker_error)?;
            if !list_path
                .file_name()
                .and_then(OsStr::to_str)
                .is_some_and(valid_scan_list_name)
            {
                return Err((2, "Kudu YARA scan list name is invalid.".to_owned()));
            }
            let files = read_kudu_scan_list(&list_path, &workspace).map_err(worker_error)?;
            let rules = load_compiled_rules(&rules_path).map_err(worker_error)?;
            let outcome = scan_worker_files(&rules, &files, &workspace, timeout, false, false)
                .map_err(worker_error)?;
            if outcome.timed_out {
                return Err((
                    WORKER_TIMEOUT_EXIT_CODE as u8,
                    "Kudu YARA scan reached the per-file timeout.".to_owned(),
                ));
            }
            if outcome.incomplete {
                return Err((
                    WORKER_PARTIAL_EXIT_CODE as u8,
                    "Kudu YARA scan completed with bounded or inaccessible files.".to_owned(),
                ));
            }
            Ok(())
        }
        "compile-kudu-scan" | "compile-kudu-validate" if args.len() == 4 => {
            let source_path = path_argument(&args[1])?;
            let output_path = path_argument(&args[2])?;
            let workspace_path = path_argument(&args[3])?;
            let workspace = validate_kudu_workspace(&workspace_path).map_err(worker_error)?;
            let output_path =
                absolute_path(&output_path, "Kudu compiled YARA rules").map_err(worker_error)?;
            validate_compile_paths(mode, &source_path, &output_path, &workspace)
                .map_err(worker_error)?;
            let (compile_errors, summary) =
                compile_kudu_rules(&source_path, &output_path).map_err(worker_error)?;
            if mode == "compile-kudu-scan" {
                println!("KUDU_COMPILE_DIAGNOSTICS_V1\t{compile_errors}");
            }
            let summary = serde_json::to_string(&summary)
                .map_err(|_| worker_error("Unable to encode Kudu compile summary.".to_owned()))?;
            eprintln!("KUDU_COMPILE_SUMMARY_V1\t{summary}");
            Ok(())
        }
        "compile-rule-tree" if args.len() == 5 => {
            let rules_path = path_argument(&args[1])?;
            let output_path = path_argument(&args[2])?;
            let workspace_path = path_argument(&args[3])?;
            let timeout = parse_timeout(&args[4])?;
            let (workspace, rules_directory, output) =
                validate_rule_tree_compile_paths(&rules_path, &output_path, &workspace_path)
                    .map_err(worker_error)?;
            compile_rule_tree(&rules_directory, &output, &workspace, timeout).map_err(worker_error)
        }
        _ => Err((2, "Invalid YARA-X worker protocol.".to_owned())),
    }
}

#[cfg(windows)]
fn worker_error(message: String) -> (u8, String) {
    (2, message)
}

#[cfg(windows)]
fn worker_application_root() -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|_| "读取 AntiDefender 程序路径失败。")?;
    let parent = executable
        .parent()
        .ok_or_else(|| "无法确定 AntiDefender 程序目录。".to_owned())?;
    let root = if parent
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("runtimes"))
    {
        parent
            .parent()
            .ok_or_else(|| "运行时目录缺少应用根目录。".to_owned())?
    } else {
        parent
    };
    canonical_path(root, "AntiDefender application root")
}

#[cfg(windows)]
fn path_argument(value: &OsStr) -> Result<PathBuf, (u8, String)> {
    let path = PathBuf::from(value);
    absolute_path(&path, "YARA-X worker path").map_err(worker_error)
}

#[cfg(windows)]
fn parse_timeout(value: &OsStr) -> Result<Duration, (u8, String)> {
    let milliseconds = value
        .to_str()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| (1..=MAX_WORKER_SCAN_TIMEOUT_MS).contains(value))
        .ok_or((2, "YARA-X worker timeout is invalid.".to_owned()))?;
    Ok(Duration::from_millis(milliseconds))
}

#[cfg(windows)]
fn absolute_path(path: &Path, label: &str) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("{label} must be an absolute path."));
    }
    Ok(path.to_path_buf())
}

#[cfg(windows)]
fn canonical_path(path: &Path, label: &str) -> Result<PathBuf, String> {
    absolute_path(path, label)?;
    fs::canonicalize(path).map_err(|_| format!("{label} is unavailable."))
}

#[cfg(windows)]
fn canonical_regular_file(path: &Path, label: &str) -> Result<PathBuf, String> {
    absolute_path(path, label)?;
    ensure_no_reparse_ancestors(path)?;
    let metadata = fs::symlink_metadata(path).map_err(|_| format!("{label} is unavailable."))?;
    if !is_regular_non_reparse_file(&metadata) {
        return Err(format!("{label} must be a regular file."));
    }
    let canonical = fs::canonicalize(path).map_err(|_| format!("{label} is unavailable."))?;
    let canonical_metadata =
        fs::symlink_metadata(&canonical).map_err(|_| format!("{label} is unavailable."))?;
    if !is_regular_non_reparse_file(&canonical_metadata) {
        return Err(format!("{label} must be a regular file."));
    }
    Ok(canonical)
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), String> {
    for ancestor in path.ancestors() {
        let metadata = fs::symlink_metadata(ancestor)
            .map_err(|_| "YARA-X path contains an unavailable directory.".to_owned())?;
        if is_reparse_point(&metadata) {
            return Err("YARA-X path contains a reparse point.".to_owned());
        }
        if ancestor != path && !metadata.is_dir() {
            return Err("YARA-X path contains a non-directory ancestor.".to_owned());
        }
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(windows)]
fn is_regular_non_reparse_file(metadata: &fs::Metadata) -> bool {
    metadata.is_file() && !is_reparse_point(metadata)
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WorkerFileIdentity {
    volume: u32,
    index: u64,
    size: u64,
    last_write_time: u64,
}

#[cfg(windows)]
fn worker_file_identity(file: &File) -> Option<WorkerFileIdentity> {
    let mut information = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    let succeeded = unsafe {
        GetFileInformationByHandle(
            HANDLE(file.as_raw_handle() as isize),
            information.as_mut_ptr(),
        )
    };
    if !succeeded.as_bool() {
        return None;
    }
    let information = unsafe { information.assume_init() };
    Some(WorkerFileIdentity {
        volume: information.dwVolumeSerialNumber,
        index: (u64::from(information.nFileIndexHigh) << 32) | u64::from(information.nFileIndexLow),
        size: (u64::from(information.nFileSizeHigh) << 32) | u64::from(information.nFileSizeLow),
        last_write_time: (u64::from(information.ftLastWriteTime.dwHighDateTime) << 32)
            | u64::from(information.ftLastWriteTime.dwLowDateTime),
    })
}

#[cfg(windows)]
fn worker_file_identity_at_path(path: &Path) -> Option<WorkerFileIdentity> {
    let path_metadata = fs::symlink_metadata(path).ok()?;
    if !is_regular_non_reparse_file(&path_metadata) {
        return None;
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)
        .ok()?;
    let opened_metadata = file.metadata().ok()?;
    if !is_regular_non_reparse_file(&opened_metadata) {
        return None;
    }
    worker_file_identity(&file)
}

#[cfg(windows)]
fn verify_scan_target(path: &Path, allowed_root: &Path, identity: WorkerFileIdentity) -> bool {
    ensure_no_reparse_ancestors(path).is_ok()
        && fs::canonicalize(path).ok().is_some_and(|canonical| {
            same_path(&canonical, path) && path_is_within(&canonical, allowed_root)
        })
        && worker_file_identity_at_path(path) == Some(identity)
}

#[cfg(windows)]
fn lock_scan_target(
    path: &Path,
    allowed_root: &Path,
) -> Result<(PathBuf, File, WorkerFileIdentity), String> {
    let canonical = validate_scan_target(path, allowed_root)?;
    let before = fs::symlink_metadata(&canonical)
        .map_err(|_| "YARA scan target is unavailable.".to_owned())?;
    if !is_regular_non_reparse_file(&before) {
        return Err("YARA scan target is not a regular file.".to_owned());
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .share_mode(FILE_SHARE_READ.0)
        .open(&canonical)
        .map_err(|_| "YARA scan target could not be locked.".to_owned())?;
    let opened = file
        .metadata()
        .map_err(|_| "YARA scan target handle is unavailable.".to_owned())?;
    let identity = worker_file_identity(&file)
        .ok_or_else(|| "YARA scan target identity is unavailable.".to_owned())?;
    if !is_regular_non_reparse_file(&opened)
        || identity.size != before.len()
        || !verify_scan_target(&canonical, allowed_root, identity)
    {
        return Err("YARA scan target changed while it was locked.".to_owned());
    }
    Ok((canonical, file, identity))
}

#[cfg(windows)]
fn same_path(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

#[cfg(windows)]
fn path_is_within(path: &Path, root: &Path) -> bool {
    let path = normalized_path(path);
    let root = normalized_path(root);
    path == root
        || path
            .strip_prefix(&root)
            .is_some_and(|suffix| suffix.starts_with('\\'))
}

#[cfg(windows)]
fn normalized_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

#[cfg(windows)]
fn validate_kudu_workspace(path: &Path) -> Result<PathBuf, String> {
    ensure_no_reparse_ancestors(path)?;
    let path = canonical_path(path, "Kudu YARA workspace")?;
    ensure_no_reparse_ancestors(&path)?;
    let metadata = fs::symlink_metadata(&path)
        .map_err(|_| "Kudu YARA workspace is unavailable.".to_owned())?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("Kudu YARA workspace must be a regular directory.".to_owned());
    }
    let temp_root = canonical_path(&std::env::temp_dir(), "system temporary directory")?;
    if !path
        .parent()
        .is_some_and(|parent| same_path(parent, &temp_root))
        || !path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(valid_kudu_workspace_name)
    {
        return Err("Kudu YARA workspace is outside its private temporary root.".to_owned());
    }
    Ok(path)
}

#[cfg(windows)]
fn valid_kudu_workspace_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("antidefender-kudu-scan-") else {
        return false;
    };
    let Some((process, id)) = rest.split_once('-') else {
        return false;
    };
    !process.is_empty()
        && !id.is_empty()
        && process.bytes().all(|byte| byte.is_ascii_digit())
        && id.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(windows)]
fn validate_workspace_child(path: &Path, workspace: &Path, prefix: &str) -> Result<(), String> {
    if !path_is_within(path, workspace)
        || !path
            .parent()
            .is_some_and(|parent| same_path(parent, workspace))
        || !path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| name.starts_with(prefix))
    {
        return Err("Kudu YARA file is outside the private workspace.".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn valid_scan_list_name(name: &str) -> bool {
    name.strip_prefix("scan-list-")
        .and_then(|rest| rest.strip_suffix(".txt"))
        .is_some_and(|index| !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(windows)]
fn validate_compile_paths(
    mode: &str,
    source: &Path,
    output: &Path,
    workspace: &Path,
) -> Result<(), String> {
    ensure_no_reparse_ancestors(source)?;
    let canonical_source = canonical_path(source, "Kudu YARA source directory")?;
    let expected_output = if mode == "compile-kudu-scan" {
        "kudu-rules.yarc"
    } else {
        "kudu-update-validation.yarc"
    };
    if !source
        .parent()
        .is_some_and(|parent| same_path(parent, workspace))
        || !output
            .parent()
            .is_some_and(|parent| same_path(parent, workspace))
        || source.file_name().and_then(OsStr::to_str) != Some("kudu-rule-sources")
        || !same_path(&canonical_source, &workspace.join("kudu-rule-sources"))
        || !fs::symlink_metadata(source)
            .is_ok_and(|metadata| metadata.is_dir() && !is_reparse_point(&metadata))
        || output.file_name().and_then(OsStr::to_str) != Some(expected_output)
        || !path_is_within(source, workspace)
        || !path_is_within(output, workspace)
    {
        return Err("Kudu YARA compilation paths are outside the private workspace.".to_owned());
    }
    if output.exists() {
        return Err("Kudu YARA compiled output already exists.".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn compile_kudu_rules(
    source_directory: &Path,
    output_path: &Path,
) -> Result<(usize, KuduMalwareRuleCompileSummary), String> {
    let rule_sources = load_kudu_rule_sources(source_directory)?;
    let source_refs = rule_sources.iter().collect::<Vec<_>>();
    let (_, (serialized, rule_count), summary) = compile_rule_sources_with_fallback(
        &source_refs,
        || Ok(()),
        |sources| {
            let total_bytes = sources
                .iter()
                .try_fold(0usize, |total, source| {
                    total.checked_add(source.content.len())
                })
                .ok_or_else(|| "Kudu YARA source size overflowed.".to_owned())?;
            let mut combined = String::new();
            combined
                .try_reserve(total_bytes.saturating_add(sources.len()))
                .map_err(|_| "Cannot allocate Kudu YARA source buffer.".to_owned())?;
            for source in sources {
                combined.push_str(&source.content);
                combined.push('\n');
            }
            // Kudu's cloud bundle is a flat set of rule sources. It has no
            // trusted include-root contract, so never resolve includes from
            // the worker's current directory.
            let mut compiler = Compiler::new();
            compiler.enable_includes(false);
            compiler
                .add_source(combined.as_str())
                .map_err(|error| error.to_string())?;
            let rules = compiler.build();
            rule_count_and_serialized(&rules)
        },
    )?;
    if rule_count == 0 || serialized.len() as u64 > MAX_COMPILED_RULE_BYTES {
        return Err(
            "Compiled Kudu YARA rules are empty or exceed the worker size limit.".to_owned(),
        );
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output_path)
        .map_err(|_| "Cannot create the Kudu YARA compiled output.".to_owned())?;
    output
        .write_all(&serialized)
        .and_then(|()| output.sync_all())
        .map_err(|_| "Cannot write the Kudu YARA compiled output.".to_owned())?;
    Ok((summary.rejected_source_count, summary))
}

#[cfg(windows)]
fn rule_count_and_serialized(rules: &yara_x::Rules) -> Result<(Vec<u8>, usize), String> {
    let rule_count = rules.iter().len();
    if rule_count == 0 {
        return Err("Kudu YARA source produced no valid rules.".to_owned());
    }
    let serialized = rules
        .serialize()
        .map_err(|_| "YARA-X could not serialize the Kudu rule set.".to_owned())?;
    if serialized.len() as u64 > MAX_COMPILED_RULE_BYTES {
        return Err("Compiled Kudu YARA rules exceed the worker size limit.".to_owned());
    }
    Ok((serialized, rule_count))
}

#[cfg(windows)]
fn load_kudu_rule_sources(directory: &Path) -> Result<Vec<KuduMalwareRuleFile>, String> {
    let canonical = canonical_path(directory, "Kudu YARA source directory")?;
    let metadata = fs::symlink_metadata(&canonical)
        .map_err(|_| "Kudu YARA source directory is unavailable.".to_owned())?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("Kudu YARA source directory must be a regular directory.".to_owned());
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(&canonical)
        .map_err(|_| "Cannot enumerate Kudu YARA source directory.".to_owned())?
    {
        if entries.len() >= MAX_RULE_COUNT {
            return Err("Kudu YARA source file count exceeds the safety limit.".to_owned());
        }
        entries.push(entry.map_err(|_| "Cannot enumerate Kudu YARA source directory.".to_owned())?);
    }
    entries.sort_by_key(|entry| entry.file_name());
    let mut sources = Vec::with_capacity(entries.len());
    let mut total_bytes = 0u64;
    for entry in entries {
        let filename = entry
            .file_name()
            .into_string()
            .map_err(|_| "Kudu YARA source filename is not valid ASCII.".to_owned())?;
        if !valid_kudu_rule_filename(&filename) {
            return Err("Kudu YARA source filename is invalid.".to_owned());
        }
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|_| "Kudu YARA source changed during compilation.".to_owned())?;
        if !is_regular_non_reparse_file(&metadata) || metadata.len() == 0 {
            return Err("Kudu YARA source is not a nonempty regular file.".to_owned());
        }
        let bytes = read_bounded_file(&path, MAX_RULE_FILE_BYTES as u64, "Kudu YARA source")?;
        total_bytes = total_bytes
            .checked_add(bytes.len() as u64)
            .filter(|total| *total <= MAX_RULE_BUNDLE_BYTES as u64)
            .ok_or_else(|| "Kudu YARA source bundle exceeds the safety limit.".to_owned())?;
        let content = String::from_utf8(bytes)
            .map_err(|_| "Kudu YARA source is not valid UTF-8.".to_owned())?;
        sources.push(KuduMalwareRuleFile { filename, content });
    }
    if sources.is_empty() {
        return Err("Kudu YARA source directory is empty.".to_owned());
    }
    Ok(sources)
}

#[cfg(windows)]
fn valid_kudu_rule_filename(filename: &str) -> bool {
    let valid = filename.len() <= 255
        && filename.ends_with(".yar")
        && !filename.is_empty()
        && !filename.contains("..")
        && filename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    if !valid {
        return false;
    }
    let stem = filename
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !["COM", "LPT"].into_iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit() && suffix != "0"
            })
        })
}

#[cfg(windows)]
fn validate_rule_tree_compile_paths(
    rules_path: &Path,
    output_path: &Path,
    workspace_path: &Path,
) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let root = worker_application_root()?;
    let downloads = canonical_path(&root.join("downloads"), "YARA rules download directory")?;
    ensure_no_reparse_ancestors(workspace_path)?;
    let workspace = canonical_path(workspace_path, "YARA rules workspace")?;
    let workspace_name = workspace
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| "YARA rules workspace name is invalid.".to_owned())?;
    let suffix = workspace_name
        .strip_prefix("YaraRulesStage-")
        .ok_or_else(|| "YARA rules workspace name is invalid.".to_owned())?;
    if suffix.is_empty()
        || !suffix
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
        || !same_path(workspace.parent().unwrap_or(Path::new("")), &downloads)
    {
        return Err("YARA rules workspace is outside the private download area.".to_owned());
    }
    let expected_rules = workspace.join("yara");
    let rules = canonical_path(rules_path, "YARA rules source directory")?;
    let rules_metadata = fs::symlink_metadata(&rules)
        .map_err(|_| "YARA rules source directory is unavailable.".to_owned())?;
    if !rules_metadata.is_dir() || is_reparse_point(&rules_metadata) {
        return Err("YARA rules source must be a regular directory.".to_owned());
    }
    if !same_path(&rules, &expected_rules) {
        return Err("YARA rules source is outside the private workspace.".to_owned());
    }
    let output = absolute_path(output_path, "compiled YARA rules")?;
    if output.file_name().and_then(OsStr::to_str) != Some("yara-rules.yarc") {
        return Err("Compiled YARA rules path is outside the private workspace.".to_owned());
    }
    let output_parent_path = output.parent().unwrap_or(Path::new(""));
    ensure_no_reparse_ancestors(output_parent_path)?;
    let output_parent = canonical_path(output_parent_path, "compiled YARA rules directory")?;
    ensure_no_reparse_ancestors(&output_parent)?;
    if !same_path(&output_parent, &workspace) {
        return Err("Compiled YARA rules path is outside the private workspace.".to_owned());
    }
    let output = output_parent.join("yara-rules.yarc");
    match fs::symlink_metadata(&output) {
        Ok(_) => {
            return Err(
                "Compiled YARA rules path already exists in the private workspace.".to_owned(),
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {
            return Err("Compiled YARA rules output is unavailable.".to_owned());
        }
    }
    Ok((workspace, rules, output))
}

#[cfg(windows)]
fn compile_rule_tree(
    rules_directory: &Path,
    output_path: &Path,
    _workspace: &Path,
    timeout: Duration,
) -> Result<(), String> {
    if timeout.is_zero() || timeout > Duration::from_secs(24 * 60 * 60) {
        return Err("YARA rule compilation timeout is invalid.".to_owned());
    }
    let sources = collect_rule_sources(rules_directory)?;
    if sources.is_empty() || sources.len() > MAX_RULE_SOURCE_FILES {
        return Err("YARA rules source file count is invalid.".to_owned());
    }
    let canonical_root = canonical_path(rules_directory, "YARA rules source directory")?;
    let mut include_files = HashSet::new();
    let mut include_bytes = 0u64;
    for (_, source_path) in &sources {
        validate_rule_include_tree(
            source_path,
            &canonical_root,
            0,
            &mut include_files,
            &mut include_bytes,
        )?;
    }
    let mut compiler = Compiler::new();
    compiler
        .relaxed_re_syntax(true)
        .add_include_dir(rules_directory);
    for (namespace, source_path) in &sources {
        let metadata = fs::symlink_metadata(source_path)
            .map_err(|_| "YARA rules source changed during compilation.".to_owned())?;
        if !is_regular_non_reparse_file(&metadata) || metadata.len() > MAX_RULE_SOURCE_BYTES {
            return Err("YARA rules source contains a non-regular or oversized file.".to_owned());
        }
        let source = read_bounded_file(source_path, MAX_RULE_SOURCE_BYTES, "YARA rules source")?;
        let source = std::str::from_utf8(&source)
            .map_err(|_| "YARA rules source is not valid UTF-8.".to_owned())?;
        compiler.new_namespace(namespace);
        if compiler.add_source(source).is_err() {
            return Err("YARA-X rejected one or more rule sources.".to_owned());
        }
    }
    let rules = compiler.build();
    if rules.iter().len() == 0 {
        return Err("YARA-X rules compilation produced no valid rules.".to_owned());
    }
    let serialized = rules
        .serialize()
        .map_err(|_| "YARA-X could not serialize the compiled rule set.".to_owned())?;
    if serialized.len() as u64 > MAX_COMPILED_RULE_BYTES {
        return Err("Compiled YARA rules exceed the output size limit.".to_owned());
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output_path)
        .map_err(|_| "Cannot create compiled YARA output in the private workspace.".to_owned())?;
    output
        .write_all(&serialized)
        .and_then(|()| output.sync_all())
        .map_err(|_| "Cannot write compiled YARA output.".to_owned())
}

#[cfg(windows)]
fn collect_rule_sources(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    let mut sources = Vec::new();
    let mut total_bytes = 0u64;
    while let Some((directory, depth)) = pending.pop() {
        if depth > MAX_RULE_SOURCE_DEPTH {
            return Err("YARA rules source directory depth exceeds the limit.".to_owned());
        }
        for entry in fs::read_dir(&directory)
            .map_err(|_| "YARA rules source directory is unavailable.".to_owned())?
        {
            let path = entry
                .map_err(|_| "YARA rules source directory is unavailable.".to_owned())?
                .path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|_| "YARA rules source metadata is unavailable.".to_owned())?;
            if is_reparse_point(&metadata) {
                return Err("YARA rules source tree contains a reparse point.".to_owned());
            }
            if metadata.is_dir() {
                pending.push((path, depth + 1));
            } else if metadata.is_file()
                && path.extension().is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("yar") || extension.eq_ignore_ascii_case("yara")
                })
            {
                total_bytes = total_bytes.saturating_add(metadata.len());
                if total_bytes > MAX_RULE_SOURCE_TREE_BYTES
                    || sources.len() >= MAX_RULE_SOURCE_FILES
                {
                    return Err("YARA rules source tree exceeds the safety limit.".to_owned());
                }
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| "YARA rules source escapes its root.".to_owned())?
                    .to_string_lossy()
                    .replace('\\', "/");
                sources.push((relative, path));
            }
        }
    }
    sources.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(sources)
}

#[cfg(windows)]
fn validate_rule_include_tree(
    source_path: &Path,
    root: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    total_bytes: &mut u64,
) -> Result<(), String> {
    if depth > MAX_RULE_SOURCE_DEPTH {
        return Err("YARA include nesting exceeds the safety limit.".to_owned());
    }
    let canonical = canonical_path(source_path, "YARA included source")?;
    if !path_is_within(&canonical, root) {
        return Err("YARA include path escapes the downloaded rule tree.".to_owned());
    }
    if !visited.insert(canonical.clone()) {
        return Ok(());
    }
    let metadata = fs::symlink_metadata(&canonical)
        .map_err(|_| "YARA included source is unavailable.".to_owned())?;
    if !is_regular_non_reparse_file(&metadata) || metadata.len() > MAX_RULE_SOURCE_BYTES {
        return Err("YARA included source is non-regular or oversized.".to_owned());
    }
    *total_bytes = total_bytes.saturating_add(metadata.len());
    if *total_bytes > MAX_RULE_SOURCE_TREE_BYTES {
        return Err("YARA included source tree exceeds the size limit.".to_owned());
    }
    let bytes = read_bounded_file(&canonical, MAX_RULE_SOURCE_BYTES, "YARA included source")?;
    let source = std::str::from_utf8(&bytes)
        .map_err(|_| "YARA included source is not valid UTF-8.".to_owned())?;
    for include in parse_rule_includes(source)? {
        let relative = Path::new(&include);
        if relative.is_absolute()
            || include.contains(':')
            || relative
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
        {
            return Err(
                "YARA include path must remain inside the downloaded rule tree.".to_owned(),
            );
        }
        let parent = canonical
            .parent()
            .ok_or_else(|| "YARA included source has no parent directory.".to_owned())?;
        let included = parent.join(relative);
        let included = canonical_path(&included, "YARA included source")?;
        if !path_is_within(&included, root) {
            return Err("YARA include path escapes the downloaded rule tree.".to_owned());
        }
        validate_rule_include_tree(&included, root, depth + 1, visited, total_bytes)?;
    }
    Ok(())
}

#[cfg(windows)]
fn parse_rule_includes(source: &str) -> Result<Vec<String>, String> {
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
        return Err("YARA rule source contains an unterminated comment or string.".to_owned());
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
            return Err("YARA include directive is not a quoted relative path.".to_owned());
        };
        let Some((path, remainder)) = rest.split_once('"') else {
            return Err("YARA include directive has an unterminated path.".to_owned());
        };
        if path.is_empty() || path.contains('\\') || path.contains('"') {
            return Err("YARA include path contains unsupported characters.".to_owned());
        }
        let remainder = remainder.trim();
        if !remainder.is_empty() {
            return Err("YARA include directive contains unexpected trailing content.".to_owned());
        }
        includes.push(path.to_owned());
    }
    Ok(includes)
}

#[cfg(windows)]
fn load_compiled_rules(path: &Path) -> Result<Rules, String> {
    let path = canonical_regular_file(path, "compiled YARA rules")?;
    let file = File::open(&path).map_err(|_| "Compiled YARA rules are unavailable.".to_owned())?;
    let metadata = file
        .metadata()
        .map_err(|_| "Compiled YARA rules are unavailable.".to_owned())?;
    if metadata.len() == 0 || metadata.len() > MAX_COMPILED_RULE_BYTES {
        return Err("Compiled YARA rules exceed the worker size limit.".to_owned());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_COMPILED_RULE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| "Compiled YARA rules could not be read.".to_owned())?;
    if bytes.len() as u64 > MAX_COMPILED_RULE_BYTES {
        return Err("Compiled YARA rules exceed the worker size limit.".to_owned());
    }
    let rules = Rules::deserialize(bytes)
        .map_err(|_| "Compiled YARA rules could not be loaded by this engine.".to_owned())?;
    if rules.iter().len() == 0 {
        return Err("Compiled YARA rules contain no rules.".to_owned());
    }
    Ok(rules)
}

#[cfg(windows)]
fn read_bounded_file(path: &Path, limit: u64, label: &str) -> Result<Vec<u8>, String> {
    let path = canonical_regular_file(path, label)?;
    let metadata = fs::metadata(&path).map_err(|_| format!("{label} is unavailable."))?;
    if metadata.len() > limit {
        return Err(format!("{label} exceeds the worker size limit."));
    }
    let file = File::open(path).map_err(|_| format!("{label} is unavailable."))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| format!("{label} could not be read."))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{label} exceeds the worker size limit."));
    }
    Ok(bytes)
}

#[cfg(windows)]
fn read_kudu_scan_list(path: &Path, workspace: &Path) -> Result<Vec<PathBuf>, String> {
    let bytes = read_bounded_file(path, MAX_SCAN_LIST_BYTES, "Kudu YARA scan list")?;
    let content = std::str::from_utf8(&bytes)
        .map_err(|_| "Kudu YARA scan list is not valid UTF-8.".to_owned())?;
    let mut files = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut total_bytes = 0u64;
    for line in content.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if files.len() >= MAX_KUDU_SCAN_FILES {
            return Err("Kudu YARA scan list exceeds the batch file limit.".to_owned());
        }
        let raw = PathBuf::from(line);
        let canonical = canonical_regular_file(&raw, "Kudu YARA snapshot")?;
        let parent = canonical
            .parent()
            .ok_or_else(|| "Kudu YARA snapshot path has no parent.".to_owned())?;
        validate_workspace_child(parent, workspace, "snapshot-")?;
        let directory_name = parent
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default();
        if !directory_name
            .strip_prefix("snapshot-")
            .is_some_and(|id| id.len() == 8 && id.bytes().all(|byte| byte.is_ascii_digit()))
            || !path_is_within(&canonical, workspace)
        {
            return Err("Kudu YARA snapshot is outside the private workspace.".to_owned());
        }
        let metadata = fs::metadata(&canonical)
            .map_err(|_| "Kudu YARA snapshot is unavailable.".to_owned())?;
        if metadata.len() > MAX_KUDU_SCAN_FILE_BYTES {
            return Err("Kudu YARA snapshot exceeds the per-file size limit.".to_owned());
        }
        total_bytes = total_bytes.saturating_add(metadata.len());
        if total_bytes > MAX_KUDU_SCAN_BATCH_BYTES {
            return Err("Kudu YARA batch exceeds the total size limit.".to_owned());
        }
        let key = normalized_path(&canonical);
        if !seen.insert(key) {
            return Err("Kudu YARA scan list contains a duplicate path.".to_owned());
        }
        files.push(canonical);
    }
    if files.is_empty() {
        return Err("Kudu YARA scan list contains no files.".to_owned());
    }
    Ok(files)
}

#[cfg(windows)]
fn discover_target_files(root: &Path) -> (Vec<PathBuf>, bool) {
    let mut files = Vec::new();
    let mut incomplete = false;
    let Ok(metadata) = fs::symlink_metadata(root) else {
        return (files, true);
    };
    if is_reparse_point(&metadata) {
        return (files, true);
    }
    if metadata.is_file() {
        files.push(root.to_path_buf());
        return (files, false);
    }
    if !metadata.is_dir() {
        return (files, true);
    }
    let mut pending = vec![root.to_path_buf()];
    let mut visited_directories = 0usize;
    while let Some(directory) = pending.pop() {
        visited_directories = visited_directories.saturating_add(1);
        if visited_directories > MAX_WORKER_SCAN_DIRECTORIES {
            incomplete = true;
            break;
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                incomplete = true;
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            if is_reparse_point(&metadata) {
                incomplete = true;
            } else if metadata.is_dir() {
                if pending.len().saturating_add(visited_directories) >= MAX_WORKER_SCAN_DIRECTORIES
                {
                    incomplete = true;
                } else {
                    pending.push(path);
                }
            } else if metadata.is_file() {
                if files.len() >= MAX_WORKER_SCAN_FILES {
                    incomplete = true;
                    return (files, incomplete);
                }
                files.push(path);
            }
        }
    }
    files.sort_by(|left, right| normalized_path(left).cmp(&normalized_path(right)));
    (files, incomplete)
}

#[cfg(windows)]
#[derive(Default)]
struct WorkerScanOutcome {
    incomplete: bool,
    timed_out: bool,
}

#[cfg(windows)]
fn scan_worker_files(
    rules: &Rules,
    files: &[PathBuf],
    allowed_root: &Path,
    timeout: Duration,
    initially_incomplete: bool,
    use_mmap: bool,
) -> Result<WorkerScanOutcome, String> {
    let mut scanner = Scanner::new(rules);
    scanner
        .use_mmap(use_mmap)
        .max_matches_per_pattern(MAX_MATCHES_PER_PATTERN);
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut output_bytes = 0usize;
    let mut emitted_matches = 0usize;
    let mut outcome = WorkerScanOutcome {
        incomplete: initially_incomplete,
        timed_out: false,
    };
    for file in files {
        let (scan_file, _file_guard, identity) = match lock_scan_target(file, allowed_root) {
            Ok(target) => target,
            Err(_) => {
                outcome.incomplete = true;
                continue;
            }
        };
        scanner.set_timeout(timeout);
        let results = match scanner.scan_file(&scan_file) {
            Ok(results) => results,
            Err(yara_x::ScanError::Timeout) => {
                outcome.timed_out = true;
                return Ok(outcome);
            }
            Err(_) => {
                outcome.incomplete = true;
                continue;
            }
        };
        if !verify_scan_target(&scan_file, allowed_root, identity) {
            outcome.incomplete = true;
            continue;
        }
        let mut matches = Vec::new();
        let mut match_limit_reached = false;
        for rule in results.matching_rules() {
            if matches.len() >= MAX_WORKER_MATCHES_PER_FILE
                || emitted_matches.saturating_add(matches.len()) >= MAX_WORKER_MATCHES
            {
                outcome.incomplete = true;
                match_limit_reached = true;
                break;
            }
            let identifier = rule.identifier();
            let metadata = metadata_object(rule.metadata().into_json());
            matches.push(serde_json::json!({
                "identifier": identifier,
                "meta": metadata,
            }));
        }
        if !matches.is_empty() {
            let match_count = matches.len();
            let line = serde_json::to_vec(&serde_json::json!({
                "path": scan_file.to_string_lossy().into_owned(),
                "rules": matches,
            }))
            .map_err(|_| "YARA-X match results could not be serialized.".to_owned())?;
            let required = line.len().saturating_add(1);
            if output_bytes.saturating_add(required) > MAX_WORKER_OUTPUT_BYTES {
                outcome.incomplete = true;
                break;
            }
            output
                .write_all(&line)
                .and_then(|()| output.write_all(b"\n"))
                .and_then(|()| output.flush())
                .map_err(|_| "YARA-X match results could not be returned.".to_owned())?;
            output_bytes = output_bytes.saturating_add(required);
            emitted_matches = emitted_matches.saturating_add(match_count);
        }
        if match_limit_reached {
            break;
        }
    }
    Ok(outcome)
}

#[cfg(windows)]
fn validate_scan_target(path: &Path, allowed_root: &Path) -> Result<PathBuf, String> {
    let canonical = canonical_regular_file(path, "YARA scan target")?;
    if !path_is_within(&canonical, allowed_root) {
        return Err("YARA scan target is outside the approved root.".to_owned());
    }
    Ok(canonical)
}

#[cfg(windows)]
fn metadata_object(value: Value) -> Value {
    let mut metadata = Map::new();
    if let Value::Array(entries) = value {
        for entry in entries {
            let Some(parts) = entry.as_array() else {
                continue;
            };
            let (Some(name), Some(value)) =
                (parts.first().and_then(Value::as_str), parts.get(1).cloned())
            else {
                continue;
            };
            metadata.insert(name.to_owned(), value);
        }
    }
    Value::Object(metadata)
}

#[cfg(test)]
mod tests {
    use super::{join_output, valid_version, worker_arguments};
    use std::ffi::OsString;

    #[test]
    fn accepts_only_numeric_three_part_versions() {
        assert!(valid_version("1.2.3"));
        assert!(!valid_version("1.2"));
        assert!(!valid_version("1.2.3-rc1"));
    }

    #[test]
    fn worker_arguments_use_only_the_fixed_internal_route() {
        assert_eq!(
            worker_arguments(&[
                OsString::from("scan-target"),
                OsString::from(r"C:\rules\compiled.yarc")
            ]),
            [
                "--internal-yara-worker",
                "scan-target",
                r"C:\rules\compiled.yarc"
            ]
            .map(OsString::from)
        );
    }

    #[test]
    fn joins_tool_output_streams_for_diagnostics() {
        assert_eq!(join_output("match", "warning"), "match\nwarning");
    }

    #[cfg(windows)]
    #[test]
    fn rule_tree_compilation_accepts_noncanonical_windows_workspace_paths() {
        use std::fs;
        use std::path::PathBuf;
        use std::time::{SystemTime, UNIX_EPOCH};

        let canonical_root = super::worker_application_root().expect("application root");
        let root_text = canonical_root.to_string_lossy();
        let normal_root = PathBuf::from(
            root_text
                .strip_prefix("\\\\?\\")
                .unwrap_or(root_text.as_ref()),
        );
        let downloads = normal_root.join("downloads");
        fs::create_dir_all(&downloads).expect("downloads directory");
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let workspace = downloads.join(format!("YaraRulesStage-{}-{suffix}", std::process::id()));
        let rules = workspace.join("yara");
        fs::create_dir_all(&rules).expect("rules staging directory");
        fs::write(
            rules.join("fixture.yar"),
            "rule Fixture { condition: true }",
        )
        .expect("fixture rule");
        let output = workspace.join("yara-rules.yarc");

        let result = super::validate_rule_tree_compile_paths(&rules, &output, &workspace);
        fs::remove_dir_all(&workspace).expect("remove isolated workspace");

        assert!(
            result.is_ok(),
            "normal Windows paths were rejected: {result:?}"
        );
    }
}
