use crate::kudu_config::WindowsKuduSettingsStore;
use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_registry_backup::{
    assess_registry_backup, backing_registry_keys, collect_registry_backup_targets,
    is_valid_registry_backup_name, KuduRegistryBackupProvider, RegistryBackup, RegistryBackupBlock,
    RegistryBackupSource, RegistryRestoreResult, KUDU_REGISTRY_BACKUP_MAX_BYTES,
    KUDU_REGISTRY_BACKUP_MAX_LISTED,
};
use app_core::kudu_registry_cleaner::RegistryEntry;
#[cfg(windows)]
use app_core::kudu_registry_cleaner::RegistryFixOperation;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
#[cfg(windows)]
use std::ffi::OsString;
use std::fs;
#[cfg(windows)]
use std::io::Read;
#[cfg(windows)]
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

const REG_HEADER: &str = "Windows Registry Editor Version 5.00";
const SEAL_ROOT: &str = "SOFTWARE\\Kudu\\RegistryBackupSeals";
const MAX_SEAL_NAME_UNITS: usize = 512;
const MAX_SEAL_DATA_BYTES: usize = 256;
const MAX_REG_COMMAND_OUTPUT_BYTES: u64 = 1024 * 1024;
const MAX_BACKUP_ARTIFACT_BYTES: u64 = 8 * 1024 * 1024;
const PRE_RESTORE_BACKUPS_KEPT: usize = 5;

static REGISTRY_BACKUP_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduRegistryBackup;

impl KuduRegistryBackupProvider for WindowsKuduRegistryBackup {
    fn list_backups(&self) -> Result<Vec<RegistryBackup>, String> {
        #[cfg(windows)]
        {
            list_backups_in(&backup_directory()?)
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 注册表备份仅支持 Windows。".to_owned())
        }
    }

    fn create_cleaner_backup(
        &self,
        entries: &[RegistryEntry],
        full: bool,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        #[cfg(windows)]
        {
            let _guard = REGISTRY_BACKUP_LOCK
                .lock()
                .map_err(|_| "Kudu 注册表备份操作锁已损坏。".to_owned())?;
            create_cleaner_backup(entries, full, cancel)
        }
        #[cfg(not(windows))]
        {
            let _ = (entries, full, cancel);
            Err("Kudu 注册表备份仅支持 Windows。".to_owned())
        }
    }

    fn create_privacy_trace_backup(
        &self,
        key: &str,
        cancel: &app_core::cancellation::CancellationToken,
    ) -> Result<(), String> {
        #[cfg(windows)]
        {
            let _guard = REGISTRY_BACKUP_LOCK
                .lock()
                .map_err(|_| "Kudu 注册表备份操作锁已损坏。".to_owned())?;
            create_privacy_trace_backup(key, cancel)
        }
        #[cfg(not(windows))]
        {
            let _ = (key, cancel);
            Err("隐私痕迹注册表备份仅支持 Windows。".to_owned())
        }
    }

    fn is_elevated(&self) -> bool {
        #[cfg(windows)]
        {
            unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn restore_backup(&self, name: &str) -> Result<RegistryRestoreResult, String> {
        #[cfg(windows)]
        {
            let _guard = REGISTRY_BACKUP_LOCK
                .lock()
                .map_err(|_| "Kudu 注册表备份操作锁已损坏。".to_owned())?;
            restore_backup(name)
        }
        #[cfg(not(windows))]
        {
            let _ = name;
            Err("Kudu 注册表备份仅支持 Windows。".to_owned())
        }
    }

    fn reveal_backup(&self, name: &str) -> Result<(), String> {
        #[cfg(windows)]
        {
            let path = resolve_backup_file(name)?;
            open_explorer(&path, true)
        }
        #[cfg(not(windows))]
        {
            let _ = name;
            Err("Kudu 注册表备份仅支持 Windows。".to_owned())
        }
    }

    fn open_backup_folder(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            let directory = backup_directory()?;
            fs::create_dir_all(&directory)
                .map_err(|error| format!("创建 Kudu 备份目录失败：{error}"))?;
            open_explorer(&directory, false)
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 注册表备份仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn backup_directory() -> Result<PathBuf, String> {
    let settings = WindowsKuduSettingsStore
        .read_config()?
        .and_then(|config| config.get("settings").cloned())
        .unwrap_or(Value::Null);
    if let Some(path) = settings.get("backupPath").and_then(Value::as_str) {
        let configured = PathBuf::from(path);
        if !path.is_empty() && configured.is_absolute() {
            return Ok(configured);
        }
    }
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "无法读取当前用户目录，不能定位 Kudu 备份。".to_owned())?;
    Ok(profile.join("Documents").join("Kudu Backups"))
}

#[cfg(windows)]
#[derive(Clone)]
struct RegistryBackupArtifact {
    name: String,
    bytes: Vec<u8>,
    targeted: bool,
}

#[cfg(windows)]
#[derive(Clone)]
struct TaskXmlArtifact {
    task_path: String,
    file_name: String,
    bytes: Vec<u8>,
}

#[cfg(windows)]
fn create_cleaner_backup(
    entries: &[RegistryEntry],
    full: bool,
    cancel: &AtomicBool,
) -> Result<(), String> {
    check_backup_cancelled(cancel)?;
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err("创建可验证的注册表安全备份需要管理员权限；未执行任何清理操作。".to_owned());
    }
    let directory = prepare_backup_directory(&backup_directory()?)?;
    let timestamp = system_time_to_iso8601(SystemTime::now())
        .ok_or_else(|| "读取系统时间失败，无法命名注册表备份。".to_owned())?
        .replace([':', '.'], "-");
    validate_cleaner_backup_entries(entries)?;
    let targets = collect_registry_backup_targets(entries);
    if targets.keys.is_empty() && targets.tasks.is_empty() {
        return Ok(());
    }
    let private = PrivateRegistryTempDir::create()?;
    let mut artifacts = if full {
        create_full_registry_artifacts(&private.0, &timestamp, cancel)?
    } else {
        create_targeted_registry_artifact(&targets.keys, &private.0, &timestamp, cancel)?
    };
    let task_artifacts = collect_task_xml_artifacts(&targets.tasks, &private.0, cancel)?;
    let total_bytes = artifacts
        .iter()
        .map(|artifact| artifact.bytes.len() as u64)
        .chain(task_artifacts.iter().map(|artifact| {
            artifact.bytes.len() as u64
                + (artifact.task_path.len() as u64).saturating_mul(2)
                + artifact.file_name.len() as u64
                + 32
        }))
        .try_fold(0_u64, u64::checked_add)
        .ok_or_else(|| "注册表安全备份大小溢出。".to_owned())?;
    if total_bytes > KUDU_REGISTRY_BACKUP_MAX_BYTES as u64 {
        return Err("本次注册表与任务备份总量超过 32 MiB 安全上限；未执行清理。".to_owned());
    }
    check_backup_cancelled(cancel)?;

    let task_directory_name = format!("registry-backup-tasks-{timestamp}");
    let mut created_files = Vec::<String>::new();
    let mut created_task_directory = false;
    let publish = (|| {
        for artifact in artifacts.drain(..) {
            check_backup_cancelled(cancel)?;
            publish_registry_backup(&directory, &artifact, cancel)?;
            created_files.push(artifact.name);
        }
        if !task_artifacts.is_empty() {
            check_backup_cancelled(cancel)?;
            publish_task_xml_directory(&directory, &task_directory_name, &task_artifacts)?;
            created_task_directory = true;
        }
        check_backup_cancelled(cancel)
    })();
    if let Err(error) = publish {
        for name in created_files {
            let _ = fs::remove_file(directory.join(&name));
            let _ = remove_backup_seal(&directory, &name);
        }
        if created_task_directory {
            let _ = fs::remove_dir_all(directory.join(task_directory_name));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
fn create_privacy_trace_backup(
    key: &str,
    cancellation: &app_core::cancellation::CancellationToken,
) -> Result<(), String> {
    if !super::kudu_privacy_traces::is_allowed_privacy_trace_key(key) {
        return Err("Privacy trace backup target is not in the allowlist.".to_owned());
    }
    if !key
        .get(.."HKEY_CURRENT_USER\\SOFTWARE\\".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("HKEY_CURRENT_USER\\SOFTWARE\\"))
    {
        return Err("Privacy trace backup target is outside HKCU SOFTWARE.".to_owned());
    }
    let cancel = cancellation.shared_flag();
    check_backup_cancelled(&cancel)?;
    let directory = prepare_backup_directory(&backup_directory()?)?;
    let mut random = [0u8; 16];
    getrandom::fill(&mut random)
        .map_err(|error| format!("Generate privacy trace backup id failed: {error}"))?;
    let suffix = random
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let staging_directory = directory.join(format!(".privacy-trace-stage-{suffix}"));
    fs::create_dir(&staging_directory)
        .map_err(|error| format!("Create privacy trace staging directory failed: {error}"))?;
    let result = (|| {
        let staging_metadata = fs::symlink_metadata(&staging_directory)
            .map_err(|error| format!("Check privacy trace staging directory failed: {error}"))?;
        let canonical_staging = fs::canonicalize(&staging_directory)
            .map_err(|error| format!("Resolve privacy trace staging directory failed: {error}"))?;
        if !staging_metadata.is_dir()
            || staging_metadata.file_type().is_symlink()
            || canonical_staging.parent() != Some(directory.as_path())
        {
            return Err(
                "Privacy trace staging directory is not an ordinary child directory.".to_owned(),
            );
        }
        let export_path = canonical_staging.join("privacy.reg");
        let args = vec![
            OsString::from("export"),
            OsString::from(key),
            export_path.as_os_str().to_os_string(),
            OsString::from("/y"),
        ];
        run_reg_cancellable(&args, Duration::from_secs(60), Some(&cancel))?;
        check_backup_cancelled(&cancel)?;
        let metadata = fs::symlink_metadata(&export_path)
            .map_err(|error| format!("Read privacy trace export status failed: {error}"))?;
        let canonical_export = fs::canonicalize(&export_path)
            .map_err(|error| format!("Resolve privacy trace export failed: {error}"))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || canonical_export.parent() != Some(canonical_staging.as_path())
        {
            return Err(
                "Privacy trace export is not a regular file in the private staging directory."
                    .to_owned(),
            );
        }
        let bytes = read_limited_file(&canonical_export, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)?;
        let parsed = app_core::kudu_registry_backup::parse_registry_export(&bytes, false)
            .map_err(|blocked| registry_block_message(blocked).to_owned())?;
        let expected_key = key.to_ascii_uppercase();
        if parsed.sections.is_empty()
            || parsed.sections.iter().any(|section| {
                let actual = section.key.to_ascii_uppercase();
                actual != expected_key && !actual.starts_with(&(expected_key.clone() + "\\"))
            })
        {
            return Err(
                "Privacy trace export contains data outside the reviewed registry list.".to_owned(),
            );
        }
        let timestamp = system_time_to_iso8601(SystemTime::now())
            .ok_or_else(|| "Read system time failed while naming privacy trace backup.".to_owned())?
            .replace([':', '.'], "-");
        let category = super::kudu_privacy_traces::privacy_trace_backup_category(key)
            .ok_or_else(|| "Privacy trace backup category is unknown.".to_owned())?;
        let name = format!("privacy-traces-backup-{timestamp}-{category}-{suffix}.reg");
        if !is_valid_registry_backup_name(&name) {
            return Err("Privacy trace backup name exceeded the supported limit.".to_owned());
        }
        let assessment = assess_registry_backup(&name, &bytes, true);
        if let Some(blocked) = assessment.blocked {
            return Err(format!(
                "Privacy trace backup was blocked: {}",
                registry_block_message(blocked)
            ));
        }
        if assessment.keys.len() != 1 || !assessment.keys[0].eq_ignore_ascii_case(key) {
            return Err(
                "Privacy trace backup root does not match the reviewed registry list.".to_owned(),
            );
        }
        check_backup_cancelled(&cancel)?;
        let destination = directory.join(&name);
        write_new_file(&destination, &bytes)?;
        let published = (|| {
            let file_metadata = fs::symlink_metadata(&destination)
                .map_err(|error| format!("Check published privacy trace backup failed: {error}"))?;
            let canonical = fs::canonicalize(&destination).map_err(|error| {
                format!("Resolve published privacy trace backup failed: {error}")
            })?;
            if !file_metadata.is_file()
                || file_metadata.file_type().is_symlink()
                || canonical.parent() != Some(directory.as_path())
                || file_metadata.len() != bytes.len() as u64
            {
                return Err(
                    "Published privacy trace backup is not a regular file in the backup directory."
                        .to_owned(),
                );
            }
            if read_limited_file(&canonical, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)? != bytes {
                return Err("Published privacy trace backup changed after export.".to_owned());
            }
            check_backup_cancelled(&cancel)?;
            write_privacy_trace_backup_seal(&directory, &name, &bytes)?;
            let seals = read_backup_seals(&directory)?;
            let expected =
                crate::sha256::sha256_bytes(&bytes).map_err(|error| error.to_string())?;
            if seals.get(&name.to_lowercase()) != Some(&expected)
                || read_limited_file(&canonical, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)? != bytes
            {
                return Err(
                    "Privacy trace backup integrity seal failed read-back verification.".to_owned(),
                );
            }
            check_backup_cancelled(&cancel)
        })();
        if published.is_err() {
            let _ = remove_backup_seal(&directory, &name);
            let _ = fs::remove_file(&destination);
        }
        published?;
        prune_privacy_trace_backups(&directory, &name, category);
        Ok(())
    })();
    let _ = fs::remove_dir_all(&staging_directory);
    result
}

#[cfg(windows)]
fn prepare_backup_directory(directory: &Path) -> Result<PathBuf, String> {
    if !directory.is_absolute() {
        return Err("Kudu 注册表备份目录必须是绝对路径。".to_owned());
    }
    fs::create_dir_all(directory).map_err(|error| format!("创建 Kudu 备份目录失败：{error}"))?;
    let metadata = fs::symlink_metadata(directory)
        .map_err(|error| format!("检查 Kudu 备份目录失败：{error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("Kudu 备份路径不是普通目录，拒绝写入。".to_owned());
    }
    let canonical =
        fs::canonicalize(directory).map_err(|error| format!("解析 Kudu 备份目录失败：{error}"))?;
    if !canonical.is_absolute() || !fs::metadata(&canonical).is_ok_and(|metadata| metadata.is_dir())
    {
        return Err("Kudu 备份目录解析结果无效。".to_owned());
    }
    Ok(canonical)
}

#[cfg(windows)]
fn create_targeted_registry_artifact(
    keys: &[String],
    private_directory: &Path,
    timestamp: &str,
    cancel: &AtomicBool,
) -> Result<Vec<RegistryBackupArtifact>, String> {
    let mut export_keys = Vec::<String>::new();
    let mut seen = HashSet::new();
    for original in keys {
        check_backup_cancelled(cancel)?;
        let backing = backing_registry_keys(original);
        let mut present_for_original = 0;
        for key in backing {
            let key = normalize_and_validate_target_key(&key)?;
            if !registry_key_exists(&key)? {
                continue;
            }
            present_for_original += 1;
            if seen.insert(key.to_ascii_lowercase()) {
                export_keys.push(key);
            }
        }
        if present_for_original == 0 {
            return Err(format!(
                "备份目标注册表键 {original} 当前不存在，拒绝继续清理。"
            ));
        }
    }
    if export_keys.is_empty() {
        return Ok(Vec::new());
    }

    let mut bodies = Vec::new();
    let mut exported_bytes = 0_u64;
    for (index, key) in export_keys.iter().enumerate() {
        check_backup_cancelled(cancel)?;
        let export_path = private_directory.join(format!("target-{index}.reg"));
        export_registry_key(key, &export_path, cancel)?;
        let bytes = read_limited_file(&export_path, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)?;
        exported_bytes = exported_bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| "定向注册表导出大小溢出。".to_owned())?;
        if exported_bytes > KUDU_REGISTRY_BACKUP_MAX_BYTES as u64 {
            return Err("定向注册表导出超过 32 MiB 安全上限。".to_owned());
        }
        let parsed = app_core::kudu_registry_backup::parse_registry_export(&bytes, false)
            .map_err(|blocked| registry_block_message(blocked).to_owned())?;
        let normalized_target = normalize_long_registry_key(key)?;
        if parsed.sections.iter().any(|section| {
            let exported = section.key.to_ascii_uppercase();
            let target = normalized_target.to_ascii_uppercase();
            exported != target && !exported.starts_with(&(target + "\\"))
        }) {
            return Err(format!("注册表导出 {key} 包含目标范围之外的键，拒绝保存。"));
        }
        bodies.push(strip_registry_export_header(&bytes)?);
    }

    let name = format!("registry-backup-targeted-{timestamp}.reg");
    let bytes = encode_registry_export(&format!("{REG_HEADER}\r\n\r\n{}", bodies.concat()));
    if bytes.len() > KUDU_REGISTRY_BACKUP_MAX_BYTES {
        return Err("定向注册表备份超过 32 MiB 安全上限。".to_owned());
    }
    let assessment = assess_registry_backup(&name, &bytes, true);
    if let Some(blocked) = assessment.blocked {
        return Err(format!(
            "生成的定向备份无法通过安全检查：{}",
            registry_block_message(blocked)
        ));
    }
    Ok(vec![RegistryBackupArtifact {
        name,
        bytes,
        targeted: true,
    }])
}

#[cfg(windows)]
fn create_full_registry_artifacts(
    private_directory: &Path,
    timestamp: &str,
    cancel: &AtomicBool,
) -> Result<Vec<RegistryBackupArtifact>, String> {
    let mut targets = vec![
        (
            format!("registry-backup-{timestamp}.reg"),
            "HKLM\\SOFTWARE".to_owned(),
            false,
        ),
        (
            format!("registry-backup-HKCU-{timestamp}.reg"),
            "HKCU\\SOFTWARE".to_owned(),
            true,
        ),
        (
            format!("registry-backup-SYSTEM-{timestamp}.reg"),
            "HKLM\\SYSTEM\\CurrentControlSet\\Services".to_owned(),
            true,
        ),
    ];
    for (key, label) in [
        ("HKCR\\CLSID", "CLSID"),
        ("HKCR\\Interface", "Interface"),
        ("HKCR\\MIME", "MIME"),
        ("HKCR\\*\\shellex", "AllFileTypes-shellex"),
        ("HKCR\\Directory\\shellex", "Directory-shellex"),
        ("HKCR\\Folder\\shellex", "Folder-shellex"),
    ] {
        for backing_key in backing_registry_keys(key) {
            let hive = backing_key.split('\\').next().unwrap_or("HKLM");
            targets.push((
                format!("registry-backup-{hive}-Classes-{label}-{timestamp}.reg"),
                backing_key,
                true,
            ));
        }
    }

    let mut artifacts = Vec::new();
    let mut exported_bytes = 0_u64;
    for (index, (name, key, optional)) in targets.into_iter().enumerate() {
        check_backup_cancelled(cancel)?;
        let key = normalize_long_registry_key(&key)?;
        if !registry_key_exists(&key)? {
            if optional {
                continue;
            }
            return Err(format!("完整备份目标 {key} 当前不存在，拒绝继续清理。"));
        }
        let path = private_directory.join(format!("full-{index}.reg"));
        export_registry_key(&key, &path, cancel)?;
        let bytes = read_limited_file(&path, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)?;
        exported_bytes = exported_bytes
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| "完整注册表导出大小溢出。".to_owned())?;
        if exported_bytes > KUDU_REGISTRY_BACKUP_MAX_BYTES as u64 {
            return Err("完整注册表导出超过 32 MiB 安全上限。".to_owned());
        }
        let parsed = app_core::kudu_registry_backup::parse_registry_export(&bytes, false)
            .map_err(|blocked| registry_block_message(blocked).to_owned())?;
        let target = key.to_ascii_uppercase();
        if parsed.sections.iter().any(|section| {
            let exported = section.key.to_ascii_uppercase();
            exported != target && !exported.starts_with(&(target.clone() + "\\"))
        }) {
            return Err(format!("完整备份导出 {key} 包含范围外注册表键，拒绝保存。"));
        }
        artifacts.push(RegistryBackupArtifact {
            name,
            bytes,
            targeted: false,
        });
    }
    Ok(artifacts)
}

#[cfg(windows)]
fn collect_task_xml_artifacts(
    task_paths: &[String],
    private_directory: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<TaskXmlArtifact>, String> {
    let mut artifacts = Vec::new();
    let mut total_bytes = 0_u64;
    for (index, task_path) in task_paths.iter().enumerate() {
        check_backup_cancelled(cancel)?;
        let normalized = validate_task_backup_path(task_path)?;
        let maximum_bytes = usize::try_from(MAX_BACKUP_ARTIFACT_BYTES)
            .map_err(|_| "计划任务 XML 备份大小上限超出支持范围。".to_owned())?;
        let bytes = super::kudu_task_scheduler::read_task_xml(&normalized, cancel, maximum_bytes)?;
        decode_and_validate_task_xml(&bytes)?;
        let xml_bytes = bytes;
        total_bytes = total_bytes
            .checked_add(xml_bytes.len() as u64)
            .ok_or_else(|| "计划任务 XML 备份大小溢出。".to_owned())?;
        if total_bytes > KUDU_REGISTRY_BACKUP_MAX_BYTES as u64 {
            return Err("计划任务 XML 备份超过 32 MiB 安全上限。".to_owned());
        }
        let file_name = format!("task-{index:04}.xml");
        let staging = private_directory.join(&file_name);
        write_new_file(&staging, &xml_bytes)?;
        let checked = read_limited_file(&staging, MAX_BACKUP_ARTIFACT_BYTES)?;
        artifacts.push(TaskXmlArtifact {
            task_path: normalized,
            file_name,
            bytes: checked,
        });
    }
    Ok(artifacts)
}

#[cfg(windows)]
fn publish_registry_backup(
    directory: &Path,
    artifact: &RegistryBackupArtifact,
    cancel: &AtomicBool,
) -> Result<(), String> {
    check_backup_cancelled(cancel)?;
    if !is_valid_registry_backup_name(&artifact.name)
        || artifact.bytes.len() > KUDU_REGISTRY_BACKUP_MAX_BYTES
    {
        return Err("注册表备份名称或大小超出安全范围。".to_owned());
    }
    if artifact.targeted {
        let assessment = assess_registry_backup(&artifact.name, &artifact.bytes, true);
        if let Some(blocked) = assessment.blocked {
            return Err(format!(
                "拒绝写入不安全的定向备份：{}",
                registry_block_message(blocked)
            ));
        }
    }
    let path = directory.join(&artifact.name);
    let mut created = false;
    let result = (|| {
        write_new_file(&path, &artifact.bytes)?;
        created = true;
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("检查新注册表备份失败：{error}"))?;
        let canonical =
            fs::canonicalize(&path).map_err(|error| format!("解析新注册表备份失败：{error}"))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || canonical.parent() != Some(directory)
            || metadata.len() != artifact.bytes.len() as u64
        {
            return Err("新注册表备份不是备份目录中的普通文件，拒绝继续。".to_owned());
        }
        if read_limited_file(&path, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)? != artifact.bytes {
            return Err("新注册表备份内容与已验证数据不一致。".to_owned());
        }
        check_backup_cancelled(cancel)?;
        write_backup_seal(directory, &artifact.name, &artifact.bytes)?;
        let seals = read_backup_seals(directory)?;
        let expected =
            crate::sha256::sha256_bytes(&artifact.bytes).map_err(|error| error.to_string())?;
        let written = read_limited_file(&path, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)?;
        if written != artifact.bytes || seals.get(&artifact.name.to_lowercase()) != Some(&expected)
        {
            return Err("注册表备份完整性密封未能通过回读验证。".to_owned());
        }
        check_backup_cancelled(cancel)
    })();
    if result.is_err() && created {
        let _ = remove_backup_seal(directory, &artifact.name);
        let _ = fs::remove_file(&path);
    }
    result
}

#[cfg(windows)]
fn publish_task_xml_directory(
    directory: &Path,
    name: &str,
    artifacts: &[TaskXmlArtifact],
) -> Result<(), String> {
    if !name.starts_with("registry-backup-tasks-")
        || name.contains("..")
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
    {
        return Err("计划任务 XML 目录名无效。".to_owned());
    }
    let task_directory = directory.join(name);
    fs::create_dir(&task_directory).map_err(|error| format!("创建任务备份目录失败：{error}"))?;
    let result = (|| {
        let canonical_directory = fs::canonicalize(directory)
            .map_err(|error| format!("解析 Kudu 备份目录失败：{error}"))?;
        let canonical_task_directory = fs::canonicalize(&task_directory)
            .map_err(|error| format!("解析任务备份目录失败：{error}"))?;
        let metadata = fs::symlink_metadata(&task_directory)
            .map_err(|error| format!("检查任务备份目录失败：{error}"))?;
        if !metadata.is_dir()
            || metadata.file_type().is_symlink()
            || canonical_task_directory.parent() != Some(canonical_directory.as_path())
        {
            return Err("计划任务备份目录不在 Kudu 备份目录中。".to_owned());
        }
        for artifact in artifacts {
            if !artifact.file_name.ends_with(".xml")
                || !artifact
                    .file_name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
                || artifact.bytes.len() as u64 > MAX_BACKUP_ARTIFACT_BYTES
            {
                return Err("计划任务 XML 文件名或大小无效。".to_owned());
            }
            let path = task_directory.join(&artifact.file_name);
            write_new_file(&path, &artifact.bytes)?;
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("检查计划任务 XML 文件失败：{error}"))?;
            let canonical = fs::canonicalize(&path)
                .map_err(|error| format!("解析计划任务 XML 文件失败：{error}"))?;
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || canonical.parent() != Some(canonical_task_directory.as_path())
                || metadata.len() != artifact.bytes.len() as u64
            {
                return Err("计划任务 XML 不是备份目录中的普通文件。".to_owned());
            }
        }
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct TaskManifestEntry<'a> {
            task_path: &'a str,
            file_name: &'a str,
        }
        let manifest = artifacts
            .iter()
            .map(|artifact| TaskManifestEntry {
                task_path: &artifact.task_path,
                file_name: &artifact.file_name,
            })
            .collect::<Vec<_>>();
        let manifest_bytes = serde_json::to_vec(&manifest)
            .map_err(|error| format!("序列化任务 XML 清单失败：{error}"))?;
        if manifest_bytes.len() as u64 > MAX_BACKUP_ARTIFACT_BYTES {
            return Err("计划任务 XML 清单超过安全上限。".to_owned());
        }
        let manifest_path = task_directory.join("tasks.json");
        write_new_file(&manifest_path, &manifest_bytes)?;
        let manifest_metadata = fs::symlink_metadata(&manifest_path)
            .map_err(|error| format!("检查任务 XML 清单失败：{error}"))?;
        if !manifest_metadata.is_file() || manifest_metadata.file_type().is_symlink() {
            return Err("计划任务 XML 清单不是普通文件。".to_owned());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&task_directory);
    }
    result
}

#[cfg(windows)]
fn validate_task_backup_path(path: &str) -> Result<String, String> {
    let normalized = path.replace('/', "\\");
    if normalized.len() > 512
        || !normalized.starts_with('\\')
        || normalized.ends_with('\\')
        || normalized.contains("\\\\")
        || normalized.chars().any(|character| {
            !(character.is_alphanumeric()
                || character.is_whitespace()
                || "\\-._(){},".contains(character))
        })
        || normalized
            .split('\\')
            .any(|part| part == "." || part == "..")
    {
        return Err(format!("计划任务路径 {path} 不符合安全备份格式。"));
    }
    Ok(normalized)
}

#[cfg(windows)]
fn decode_and_validate_task_xml(bytes: &[u8]) -> Result<String, String> {
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        if bytes.len() % 2 != 0 {
            return Err("计划任务 XML 是截断的 UTF-16LE 数据。".to_owned());
        }
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        String::from_utf16(&units)
            .map_err(|error| format!("计划任务 XML UTF-16LE 无效：{error}"))?
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        if bytes.len() % 2 != 0 {
            return Err("计划任务 XML 是截断的 UTF-16BE 数据。".to_owned());
        }
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        String::from_utf16(&units)
            .map_err(|error| format!("计划任务 XML UTF-16BE 无效：{error}"))?
    } else {
        String::from_utf8(bytes.to_vec())
            .map_err(|error| format!("计划任务 XML 不是 UTF-8：{error}"))?
    };
    let trimmed = text.trim().trim_start_matches('\u{feff}');
    let root_start = trimmed.find("<Task").is_some_and(|start| {
        let prefix = trimmed[..start].trim_start();
        let root_boundary = trimmed[start + "<Task".len()..]
            .chars()
            .next()
            .is_some_and(|character| character.is_whitespace() || character == '>');
        root_boundary && (prefix.is_empty() || prefix.starts_with("<?xml"))
    });
    if trimmed.is_empty()
        || trimmed.len() as u64 > MAX_BACKUP_ARTIFACT_BYTES
        || !root_start
        || !trimmed.ends_with("</Task>")
        || trimmed.contains('\0')
    {
        return Err("计划任务服务返回的 Task XML 不完整或无法识别；拒绝继续备份。".to_owned());
    }
    Ok(trimmed.to_owned())
}

#[cfg(windows)]
fn normalize_and_validate_target_key(key: &str) -> Result<String, String> {
    let normalized = normalize_long_registry_key(key)?;
    let (_, subkey) = normalized
        .split_once('\\')
        .ok_or_else(|| "定向备份目标必须包含注册表子路径。".to_owned())?;
    if subkey.is_empty()
        || subkey
            .split('\\')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || normalized
            .chars()
            .any(|character| character.is_control() || character == '/' || character == '"')
    {
        return Err(format!("定向备份注册表路径 {key} 无效。"));
    }
    if !app_core::kudu_registry_backup::is_deletable_registry_ancestor(
        &normalized,
        app_core::kudu_registry_backup::backup_scopes(RegistryBackupSource::Registry),
    ) {
        return Err(format!("定向备份注册表路径 {key} 超出允许范围。"));
    }
    Ok(normalized)
}

#[cfg(windows)]
fn normalize_long_registry_key(key: &str) -> Result<String, String> {
    for (alias, hive) in [
        ("HKLM\\", "HKEY_LOCAL_MACHINE\\"),
        ("HKCU\\", "HKEY_CURRENT_USER\\"),
        ("HKCR\\", "HKEY_CLASSES_ROOT\\"),
    ] {
        if key
            .get(..alias.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(alias))
        {
            return Ok(format!("{hive}{}", &key[alias.len()..]));
        }
    }
    if [
        "HKEY_LOCAL_MACHINE\\",
        "HKEY_CURRENT_USER\\",
        "HKEY_CLASSES_ROOT\\",
    ]
    .iter()
    .any(|prefix| {
        key.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    }) {
        Ok(key.to_owned())
    } else {
        Err(format!("不支持注册表备份路径 {key}。"))
    }
}

#[cfg(windows)]
fn registry_key_exists(key: &str) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ,
    };

    let normalized = normalize_long_registry_key(key)?;
    let (hive, subkey) = normalized
        .split_once('\\')
        .ok_or_else(|| "注册表备份键缺少子路径。".to_owned())?;
    let root = match hive {
        "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        _ => return Err("注册表备份包含不支持的注册表根键。".to_owned()),
    };
    let subkey = to_wide(subkey);
    let mut opened = HKEY(0);
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut opened,
        )
    };
    if status.0 == 2 || status.0 == 3 {
        return Ok(false);
    }
    if status.0 != 0 {
        return Err(format!("检查注册表备份键 {key} 失败：Win32 {}。", status.0));
    }
    unsafe { RegCloseKey(opened) };
    Ok(true)
}

#[cfg(windows)]
fn export_registry_key(key: &str, path: &Path, cancel: &AtomicBool) -> Result<(), String> {
    check_backup_cancelled(cancel)?;
    let args = vec![
        OsString::from("export"),
        OsString::from(key),
        path.as_os_str().to_os_string(),
        OsString::from("/y"),
    ];
    run_reg_cancellable(&args, Duration::from_secs(60), Some(cancel)).map(|_| ())
}

#[cfg(windows)]
fn strip_registry_export_header(bytes: &[u8]) -> Result<String, String> {
    let text = decode_registry_export(bytes)?;
    let prefix = format!("{REG_HEADER}\r\n\r\n");
    let body = text
        .strip_prefix(&prefix)
        .ok_or_else(|| "注册表导出缺少标准文件头。".to_owned())?;
    if body.trim().is_empty() {
        return Err("注册表导出没有包含任何键。".to_owned());
    }
    Ok(body.to_owned())
}

#[cfg(windows)]
fn check_backup_cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        Err("注册表备份已取消；未执行清理操作。".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn validate_cleaner_backup_entries(entries: &[RegistryEntry]) -> Result<(), String> {
    for entry in entries {
        let Some(fix) = &entry.fix else {
            continue;
        };
        match fix.op {
            RegistryFixOperation::DeleteValue
            | RegistryFixOperation::DeleteKey
            | RegistryFixOperation::SetValue => {
                let key = fix
                    .key
                    .as_deref()
                    .filter(|key| !key.is_empty())
                    .unwrap_or(&entry.key_path);
                if key.is_empty() {
                    return Err("清理项目缺少注册表备份路径，拒绝继续。".to_owned());
                }
                for backing in backing_registry_keys(key) {
                    normalize_and_validate_target_key(&backing)?;
                }
            }
            RegistryFixOperation::DisableTask | RegistryFixOperation::DeleteTask => {
                validate_task_backup_path(&entry.key_path)?;
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn list_backups_in(directory: &Path) -> Result<Vec<RegistryBackup>, String> {
    let seals_before = read_backup_seals(directory).unwrap_or_default();
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取 Kudu 备份目录失败：{error}")),
    };
    let canonical_directory =
        fs::canonicalize(directory).map_err(|error| format!("解析 Kudu 备份目录失败：{error}"))?;
    let mut files = Vec::new();
    let mut present_names = HashSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("读取 Kudu 备份文件列表失败：{error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_valid_registry_backup_name(&name) {
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        let Ok(canonical_file) = fs::canonicalize(entry.path()) else {
            continue;
        };
        if canonical_file.parent() != Some(canonical_directory.as_path()) {
            continue;
        }
        present_names.insert(name.to_lowercase());
        files.push((canonical_file, name, metadata));
    }
    let seals = sweep_backup_seals(directory, seals_before, &present_names);
    let mut backups = Vec::new();
    for (canonical_file, name, metadata) in files {
        let expected_seal = seals.get(&name.to_lowercase()).map(String::as_str);
        backups.push(describe_backup(
            &canonical_file,
            name,
            metadata.len(),
            metadata.modified(),
            expected_seal,
        ));
    }
    backups.sort_by(|left, right| right.modified_at.cmp(&left.modified_at));
    backups.truncate(KUDU_REGISTRY_BACKUP_MAX_LISTED);
    Ok(backups)
}

#[cfg(windows)]
fn describe_backup(
    path: &Path,
    name: String,
    size: u64,
    modified: std::io::Result<SystemTime>,
    expected_seal: Option<&str>,
) -> RegistryBackup {
    let (source, targeted) = classify_backup_name(&name);
    let mut backup = RegistryBackup {
        name: name.clone(),
        source,
        size,
        modified_at: modified
            .ok()
            .and_then(system_time_to_iso8601)
            .unwrap_or_else(|| "1970-01-01T00:00:00.000Z".to_owned()),
        keys: Vec::new(),
        key_count: 0,
        restorable: false,
        blocked: None,
        requires_admin: false,
    };
    if size > KUDU_REGISTRY_BACKUP_MAX_BYTES as u64 {
        backup.blocked = Some(if targeted {
            RegistryBackupBlock::TooLarge
        } else {
            RegistryBackupBlock::FullExport
        });
        backup.keys = read_first_registry_key(path).unwrap_or_default();
    } else {
        match read_limited_file(path, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64) {
            Ok(bytes) => {
                let sealed = expected_seal.is_some_and(|expected| {
                    crate::sha256::sha256_bytes(&bytes).is_ok_and(|actual| actual == expected)
                });
                let assessment = assess_registry_backup(&name, &bytes, sealed);
                backup.keys = assessment.keys;
                backup.key_count = backup.keys.len();
                backup.requires_admin = assessment.requires_admin;
                backup.blocked = assessment.blocked;
                backup.restorable = backup.blocked.is_none();
            }
            Err(error) => {
                backup.blocked = Some(if error.contains("超过") {
                    RegistryBackupBlock::TooLarge
                } else {
                    RegistryBackupBlock::Unreadable
                })
            }
        }
    }
    if backup.key_count == 0 {
        backup.key_count = backup.keys.len();
    }
    backup
        .keys
        .truncate(app_core::kudu_registry_backup::KUDU_REGISTRY_BACKUP_MAX_KEYS_SHOWN);
    backup
}

#[cfg(windows)]
fn restore_backup(name: &str) -> Result<RegistryRestoreResult, String> {
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(
            "还原注册表备份需要管理员权限，请以管理员身份重新启动 AntiDefender。".to_owned(),
        );
    }
    let path = resolve_backup_file(name)?;
    let directory = path
        .parent()
        .ok_or_else(|| "注册表备份路径缺少父目录。".to_owned())?;
    let metadata =
        fs::metadata(&path).map_err(|error| format!("读取注册表备份状态失败：{error}"))?;
    if metadata.len() > KUDU_REGISTRY_BACKUP_MAX_BYTES as u64 {
        return Err(registry_block_message(RegistryBackupBlock::TooLarge).to_owned());
    }
    let seals_before = read_backup_seals(directory)?;
    let present = backup_file_names(directory)?;
    let seals = sweep_backup_seals(directory, seals_before, &present);
    let bytes = read_limited_file(&path, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)?;
    let sealed = seals.get(&name.to_lowercase()).is_some_and(|expected| {
        crate::sha256::sha256_bytes(&bytes).is_ok_and(|actual| actual == *expected)
    });
    let assessment = assess_registry_backup(name, &bytes, sealed);
    if let Some(blocked) = assessment.blocked {
        return Err(registry_block_message(blocked).to_owned());
    }

    let private = PrivateRegistryTempDir::create()?;
    let pre_restore_backup =
        create_pre_restore_backup(name, &assessment, directory, private.path())?;
    let import_file = private.path().join("restore.reg");
    write_new_file(&import_file, &bytes)?;
    let import_args = vec![
        OsString::from("import"),
        import_file.as_os_str().to_os_string(),
    ];
    if let Err(error) = run_reg(&import_args, Duration::from_secs(120)) {
        return Err(match pre_restore_backup.as_deref() {
            Some(backup) => format!("注册表导入失败：{error}。导入前状态已保存到 {backup}。"),
            None => format!("注册表导入失败：{error}。"),
        });
    }
    Ok(RegistryRestoreResult {
        name: name.to_owned(),
        keys: assessment.keys,
        pre_restore_backup,
    })
}

#[cfg(not(windows))]
fn restore_backup(_name: &str) -> Result<RegistryRestoreResult, String> {
    Err("Kudu 注册表备份仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn create_pre_restore_backup(
    source_name: &str,
    assessment: &app_core::kudu_registry_backup::RegistryBackupAssessment,
    directory: &Path,
    private_directory: &Path,
) -> Result<Option<String>, String> {
    let scopes = app_core::kudu_registry_backup::backup_scopes(
        app_core::kudu_registry_backup::classify_registry_backup_name(source_name).0,
    );
    let mut probes = HashMap::<String, RegistryProbe>::new();
    for section in &assessment.sections {
        let probe = probes
            .entry(section.key.to_ascii_uppercase())
            .or_insert_with(|| RegistryProbe {
                key: section.key.clone(),
                names: Vec::new(),
            });
        probe.names.extend(
            section
                .values
                .iter()
                .chain(&section.deleted_values)
                .cloned(),
        );
    }
    for section in &assessment.sections {
        let mut parent = app_core::kudu_registry_backup::registry_parent_key(&section.key);
        while let Some(key) = parent {
            if !app_core::kudu_registry_backup::is_deletable_registry_ancestor(key, scopes) {
                break;
            }
            probes
                .entry(key.to_ascii_uppercase())
                .or_insert_with(|| RegistryProbe {
                    key: key.to_owned(),
                    names: Vec::new(),
                });
            parent = app_core::kudu_registry_backup::registry_parent_key(key);
        }
    }
    let states = probe_registry_keys(&probes)?;
    let present_roots = assessment
        .keys
        .iter()
        .filter(|key| {
            states
                .get(&key.to_ascii_uppercase())
                .is_some_and(|state| state.exists)
        })
        .collect::<Vec<_>>();
    let mut bodies = Vec::new();
    let header_bytes = 2 + (REG_HEADER.encode_utf16().count() + 4) * 2;
    let mut body_bytes = 0usize;
    for (index, key) in present_roots.iter().enumerate() {
        let export_path = private_directory.join(format!("pre-{index}.reg"));
        let args = vec![
            OsString::from("export"),
            OsString::from(short_registry_hive(key)?),
            export_path.as_os_str().to_os_string(),
            OsString::from("/y"),
        ];
        run_reg(&args, Duration::from_secs(60))
            .map_err(|error| format!("无法在还原前备份 {key}，因此没有导入任何内容：{error}"))?;
        let export = read_limited_file(&export_path, KUDU_REGISTRY_BACKUP_MAX_BYTES as u64)
            .map_err(|error| format!("无法读取还原前导出 {key}，因此没有导入任何内容：{error}"))?;
        let parsed = app_core::kudu_registry_backup::parse_registry_export(&export, false)
            .map_err(|_| format!("还原前导出 {key} 格式无效，因此没有导入任何内容。"))?;
        let exported_text = decode_registry_export(&export)?;
        let body = exported_text
            .strip_prefix(&format!("{REG_HEADER}\r\n\r\n"))
            .ok_or_else(|| format!("还原前导出 {key} 缺少标准头，因此没有导入任何内容。"))?;
        if parsed.sections.iter().any(|section| {
            !scopes.iter().any(|scope| {
                let path = section.key.to_ascii_uppercase();
                let root = scope.to_ascii_uppercase();
                path == root || path.starts_with(&(root + "\\"))
            })
        }) {
            return Err(format!(
                "还原前导出 {key} 包含范围外路径，因此没有导入任何内容。"
            ));
        }
        let next_body_bytes = body.encode_utf16().count().saturating_mul(2);
        if header_bytes
            .saturating_add(body_bytes)
            .saturating_add(next_body_bytes)
            > KUDU_REGISTRY_BACKUP_MAX_BYTES
        {
            return Err("还原前状态超过 32 MiB 安全上限，因此没有导入任何内容。".to_owned());
        }
        body_bytes = body_bytes.saturating_add(next_body_bytes);
        bodies.push(body.to_owned());
    }
    let tombstones = app_core::kudu_registry_backup::build_registry_tombstones(
        &assessment.sections,
        &states,
        scopes,
    );
    if bodies.is_empty() && tombstones.is_empty() {
        return Ok(None);
    }
    if header_bytes
        .saturating_add(body_bytes)
        .saturating_add(tombstones.encode_utf16().count().saturating_mul(2))
        > KUDU_REGISTRY_BACKUP_MAX_BYTES
    {
        return Err("还原前状态超过 32 MiB 安全上限，因此没有导入任何内容。".to_owned());
    }
    let timestamp = system_time_to_iso8601(SystemTime::now())
        .ok_or_else(|| "读取系统时间失败，无法命名还原前快照。".to_owned())?
        .replace([':', '.'], "-");
    let backup_name = format!("pre-restore-backup-{timestamp}.reg");
    let backup_bytes = encode_registry_export(&format!(
        "{REG_HEADER}\r\n\r\n{}{}",
        bodies.concat(),
        tombstones
    ));
    let snapshot = assess_registry_backup(&backup_name, &backup_bytes, true);
    if let Some(blocked) = snapshot.blocked {
        return Err(format!(
            "当前状态无法生成可安全还原的快照（{}），因此没有导入任何内容。",
            registry_block_message(blocked)
        ));
    }
    let backup_path = directory.join(&backup_name);
    write_new_file(&backup_path, &backup_bytes)
        .map_err(|error| format!("无法保存还原前快照，因此没有导入任何内容：{error}"))?;
    if let Err(error) = write_backup_seal(directory, &backup_name, &backup_bytes) {
        let _ = fs::remove_file(&backup_path);
        return Err(format!(
            "无法记录还原前快照的完整性密封，因此没有导入任何内容：{error}"
        ));
    }
    prune_pre_restore_backups(directory, &backup_name);
    Ok(Some(backup_name))
}

#[cfg(windows)]
#[derive(Default)]
struct RegistryProbe {
    key: String,
    names: Vec<String>,
}

#[cfg(windows)]
struct RegistryKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKeyGuard {
    fn drop(&mut self) {
        unsafe {
            windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(windows)]
fn probe_registry_keys(
    probes: &HashMap<String, RegistryProbe>,
) -> Result<HashMap<String, app_core::kudu_registry_backup::RegistryKeyState>, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::Registry::{
        RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let mut states = HashMap::new();
    for probe in probes.values() {
        let (hive, subkey) = split_registry_key(&probe.key)?;
        let root = match hive {
            "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
            "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
            "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
            _ => return Err("注册表备份包含不支持的注册表根键。".to_owned()),
        };
        let wide_subkey = to_wide(subkey);
        let mut key = HKEY(0);
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR::from_raw(wide_subkey.as_ptr()),
                0,
                KEY_READ,
                &mut key,
            )
        };
        if status.0 == 2 {
            states.insert(
                probe.key.to_ascii_uppercase(),
                app_core::kudu_registry_backup::RegistryKeyState {
                    exists: false,
                    present_values: HashSet::new(),
                },
            );
            continue;
        }
        if status.0 != 0 {
            return Err(format!(
                "读取注册表键 {} 失败：Win32 {}。",
                probe.key, status.0
            ));
        }
        let guard = RegistryKeyGuard(key);
        let mut present_values = HashSet::new();
        let requested_names = probe
            .names
            .iter()
            .map(|name| name.to_lowercase())
            .collect::<HashSet<_>>();
        if requested_names.is_empty() {
            drop(guard);
            states.insert(
                probe.key.to_ascii_uppercase(),
                app_core::kudu_registry_backup::RegistryKeyState {
                    exists: true,
                    present_values,
                },
            );
            continue;
        }
        let mut name = vec![0u16; 16_384];
        for index in 0..=65_536u32 {
            let mut name_length = name.len() as u32;
            let status = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    PWSTR::from_raw(name.as_mut_ptr()),
                    &mut name_length,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status.0 != 0 {
                return Err(format!(
                    "读取注册表键 {} 的值名称失败：Win32 {}。",
                    probe.key, status.0
                ));
            }
            let name = String::from_utf16_lossy(&name[..name_length as usize]);
            let name = name.to_lowercase();
            if requested_names.contains(&name) {
                present_values.insert(name);
            }
            if present_values.len() == requested_names.len() {
                break;
            }
            if index == 65_536 {
                return Err(format!(
                    "注册表键 {} 超出 65,536 个值的检查上限。",
                    probe.key
                ));
            }
        }
        drop(guard);
        states.insert(
            probe.key.to_ascii_uppercase(),
            app_core::kudu_registry_backup::RegistryKeyState {
                exists: true,
                present_values,
            },
        );
    }
    Ok(states)
}

#[cfg(windows)]
fn read_backup_seals(directory: &Path) -> Result<HashMap<String, String>, String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let mut seals = read_backup_seals_from_hive(directory, HKEY_CURRENT_USER).unwrap_or_default();
    // A machine seal is authoritative if both stores contain the same name.
    seals.extend(read_backup_seals_from_hive(directory, HKEY_LOCAL_MACHINE)?);
    Ok(seals)
}

#[cfg(windows)]
fn read_backup_seals_from_hive(
    directory: &Path,
    hive: windows::Win32::System::Registry::HKEY,
) -> Result<HashMap<String, String>, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{
        RegEnumValueW, RegOpenKeyExW, HKEY, KEY_READ, KEY_WOW64_64KEY, REG_SZ,
    };

    let seal_key = seal_key_for(directory)?;
    let wide_path = to_wide(&seal_key);
    let mut key = HKEY(0);
    let status = unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if status.0 == 2 {
        return Ok(HashMap::new());
    }
    if status.0 != 0 {
        return Err(format!(
            "读取注册表备份完整性密封失败：Win32 {}。",
            status.0
        ));
    }
    let _guard = RegistryKeyGuard(key);
    let mut seals = HashMap::new();
    let mut name = vec![0u16; MAX_SEAL_NAME_UNITS];
    let mut data = vec![0u8; MAX_SEAL_DATA_BYTES];
    for index in 0..=65_536u32 {
        let mut name_length = name.len() as u32;
        let mut value_type = 0u32;
        let mut data_length = data.len() as u32;
        let status = unsafe {
            RegEnumValueW(
                key,
                index,
                PWSTR::from_raw(name.as_mut_ptr()),
                &mut name_length,
                None,
                Some(&mut value_type),
                Some(data.as_mut_ptr()),
                Some(&mut data_length),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status == ERROR_MORE_DATA {
            // A malformed or unusually large foreign value cannot make another file restorable.
            continue;
        }
        if status.0 != 0 {
            return Err(format!(
                "枚举注册表备份完整性密封失败：Win32 {}。",
                status.0
            ));
        }
        if value_type != REG_SZ.0 || data_length % 2 != 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&name[..name_length as usize]);
        if !is_sealable_name(&name) {
            continue;
        }
        let units = data[..data_length as usize]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect::<Vec<_>>();
        let digest = String::from_utf16_lossy(&units).to_ascii_lowercase();
        if is_sha256_hex(&digest) {
            seals.insert(name.to_lowercase(), digest);
        }
        if index == 65_536 {
            return Err("注册表备份完整性密封超过枚举上限。".to_owned());
        }
    }
    Ok(seals)
}

#[cfg(windows)]
fn write_backup_seal(directory: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err("写入注册表备份完整性密封需要管理员权限。".to_owned());
    }
    write_backup_seal_for_hive(
        directory,
        name,
        bytes,
        windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
    )
}

#[cfg(windows)]
fn write_privacy_trace_backup_seal(
    directory: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    write_backup_seal_for_hive(
        directory,
        name,
        bytes,
        windows::Win32::System::Registry::HKEY_CURRENT_USER,
    )
}

#[cfg(windows)]
fn write_backup_seal_for_hive(
    directory: &Path,
    name: &str,
    bytes: &[u8],
    hive: windows::Win32::System::Registry::HKEY,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, KEY_WOW64_64KEY, KEY_WRITE,
        REG_OPEN_CREATE_OPTIONS, REG_SZ,
    };

    if !is_sealable_name(name) {
        return Err("注册表备份名称不符合密封规则。".to_owned());
    }
    let digest = crate::sha256::sha256_bytes(bytes).map_err(|error| error.to_string())?;
    let subkey = to_wide(&seal_key_for(directory)?);
    let mut key = HKEY(0);
    let status = unsafe {
        RegCreateKeyExW(
            hive,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPEN_CREATE_OPTIONS(0),
            KEY_WRITE | KEY_WOW64_64KEY,
            None,
            &mut key,
            None,
        )
    };
    if status.0 != 0 {
        return Err(format!("创建注册表备份密封键失败：Win32 {}。", status.0));
    }
    let name_wide = to_wide(name);
    let mut data = digest.encode_utf16().collect::<Vec<_>>();
    data.push(0);
    let raw = data
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect::<Vec<_>>();
    let status = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(name_wide.as_ptr()),
            0,
            REG_SZ,
            Some(&raw),
        )
    };
    unsafe { RegCloseKey(key) };
    if status.0 != 0 {
        return Err(format!(
            "写入注册表备份完整性密封失败：Win32 {}。",
            status.0
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn remove_backup_seal(directory: &Path, name: &str) -> Result<(), String> {
    if !is_sealable_name(name) {
        return Ok(());
    }
    remove_backup_seal_from_hive(
        directory,
        name,
        windows::Win32::System::Registry::HKEY_CURRENT_USER,
    )?;
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        remove_backup_seal_from_hive(
            directory,
            name,
            windows::Win32::System::Registry::HKEY_LOCAL_MACHINE,
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn remove_backup_seal_from_hive(
    directory: &Path,
    name: &str,
    hive: windows::Win32::System::Registry::HKEY,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, KEY_WOW64_64KEY, KEY_WRITE,
    };

    let subkey = to_wide(&seal_key_for(directory)?);
    let mut key = HKEY(0);
    let status = unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_WRITE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if status.0 == 2 {
        return Ok(());
    }
    if status.0 != 0 {
        return Err(format!("打开注册表备份密封键失败：Win32 {}。", status.0));
    }
    let name = to_wide(name);
    let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(name.as_ptr())) };
    unsafe { RegCloseKey(key) };
    if status.0 != 0 && status.0 != 2 {
        return Err(format!("删除过期注册表备份密封失败：Win32 {}。", status.0));
    }
    Ok(())
}

#[cfg(windows)]
fn sweep_backup_seals(
    directory: &Path,
    seals: HashMap<String, String>,
    present: &HashSet<String>,
) -> HashMap<String, String> {
    let mut kept = HashMap::new();
    for (name, hash) in seals {
        if present.contains(&name) {
            kept.insert(name, hash);
        } else {
            let _ = remove_backup_seal(directory, &name);
        }
    }
    kept
}

#[cfg(windows)]
fn prune_pre_restore_backups(directory: &Path, current: &str) {
    let Ok(names) = backup_file_names(directory) else {
        return;
    };
    let mut older = names
        .into_iter()
        .filter(|name| {
            name != &current.to_lowercase()
                && app_core::kudu_registry_backup::classify_registry_backup_name(name).0
                    == RegistryBackupSource::PreRestore
                && app_core::kudu_registry_backup::classify_registry_backup_name(name).1
        })
        .collect::<Vec<_>>();
    older.sort_by(|left, right| right.cmp(left));
    for name in older.into_iter().skip(PRE_RESTORE_BACKUPS_KEPT - 1) {
        if fs::remove_file(directory.join(&name)).is_ok() {
            let _ = remove_backup_seal(directory, &name);
        }
    }
}

#[cfg(windows)]
fn prune_privacy_trace_backups(directory: &Path, current: &str, category: &str) {
    let Ok(names) = backup_file_names(directory) else {
        return;
    };
    let marker = format!("-{category}-").to_ascii_lowercase();
    let mut older = names
        .into_iter()
        .filter(|name| {
            name != &current.to_lowercase()
                && name.starts_with("privacy-traces-backup-")
                && name.contains(&marker)
        })
        .collect::<Vec<_>>();
    older.sort_by(|left, right| right.cmp(left));
    for name in older.into_iter().skip(2) {
        if fs::remove_file(directory.join(&name)).is_ok() {
            let _ = remove_backup_seal(directory, &name);
        }
    }
}

#[cfg(windows)]
fn seal_key_for(directory: &Path) -> Result<String, String> {
    let real = fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
    let identity = normalize_windows_path_for_seal(&real.to_string_lossy());
    let id = crate::sha256::sha256_bytes(identity.to_lowercase().as_bytes())
        .map_err(|error| error.to_string())?;
    Ok(format!("{SEAL_ROOT}\\{}", &id[..32]))
}

fn normalize_windows_path_for_seal(path: &str) -> String {
    let path = path.replace('/', "\\");
    if let Some(unc) = path.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{unc}")
    } else if let Some(local) = path.strip_prefix("\\\\?\\") {
        local.to_owned()
    } else {
        path
    }
}

#[cfg(windows)]
fn backup_file_names(directory: &Path) -> Result<HashSet<String>, String> {
    let mut names = HashSet::new();
    let entries =
        fs::read_dir(directory).map_err(|error| format!("读取 Kudu 备份目录失败：{error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("读取 Kudu 备份目录项目失败：{error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_valid_registry_backup_name(&name) {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| format!("读取注册表备份文件状态失败：{error}"))?;
        if metadata.is_file() && !metadata.file_type().is_symlink() {
            names.insert(name.to_lowercase());
        }
    }
    Ok(names)
}

fn is_sealable_name(name: &str) -> bool {
    name.len() <= 200
        && name.ends_with(".reg")
        && !name.contains("..")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
        && name
            .as_bytes()
            .first()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(byte))
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(windows)]
fn windows_directory() -> Result<PathBuf, String> {
    let mut buffer = vec![0u16; 32_768];
    let length = unsafe {
        windows::Win32::System::SystemInformation::GetWindowsDirectoryW(Some(&mut buffer))
    } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(format!(
            "读取 Windows 目录失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

#[cfg(windows)]
fn system_directory() -> Result<PathBuf, String> {
    let mut buffer = vec![0u16; 32_768];
    let length = unsafe {
        windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buffer))
    } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(format!(
            "读取 Windows 系统目录失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

fn registry_block_message(blocked: RegistryBackupBlock) -> &'static str {
    match blocked {
        RegistryBackupBlock::FullExport => "该备份是完整分支导出，可能覆盖无关更改，拒绝还原。",
        RegistryBackupBlock::TooLarge => "该注册表备份超过 32 MiB 安全上限，拒绝还原。",
        RegistryBackupBlock::Format => "该文件不是受支持的 Windows 注册表导出格式。",
        RegistryBackupBlock::Deletion => "该备份包含不允许执行的注册表删除项。",
        RegistryBackupBlock::ForbiddenKey => "该备份包含不允许操作的注册表路径。",
        RegistryBackupBlock::Empty => "该备份不包含注册表项。",
        RegistryBackupBlock::Unreadable => "无法读取该注册表备份。",
        RegistryBackupBlock::Unverified => "备份完整性密封不存在或与文件内容不匹配，拒绝还原。",
        RegistryBackupBlock::ClassesRoot => {
            "HKCR 是合并视图，无法安全确定实际注册表分支，拒绝还原。"
        }
    }
}

#[cfg(windows)]
fn short_registry_hive(key: &str) -> Result<String, String> {
    let (hive, subkey) = split_registry_key(key)?;
    let short = match hive {
        "HKEY_LOCAL_MACHINE" => "HKLM",
        "HKEY_CURRENT_USER" => "HKCU",
        "HKEY_CLASSES_ROOT" => "HKCR",
        _ => return Err("注册表备份包含不支持的注册表根键。".to_owned()),
    };
    Ok(format!("{short}\\{subkey}"))
}

#[cfg(windows)]
fn split_registry_key(key: &str) -> Result<(&str, &str), String> {
    let (hive, subkey) = key
        .split_once('\\')
        .ok_or_else(|| "注册表备份键缺少子路径。".to_owned())?;
    if subkey.is_empty() {
        return Err("注册表备份不允许直接导入注册表根键。".to_owned());
    }
    Ok((hive, subkey))
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn read_limited_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("读取文件状态失败：{error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > max_bytes {
        return Err(format!(
            "文件不是普通文件或超过 {} 字节安全上限。",
            max_bytes
        ));
    }
    let file = fs::File::open(path).map_err(|error| format!("打开文件失败：{error}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取文件失败：{error}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("文件超过 {} 字节安全上限。", max_bytes));
    }
    Ok(bytes)
}

#[cfg(windows)]
fn decode_registry_export(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < 2 || bytes[..2] != [0xff, 0xfe] || bytes.len() % 2 != 0 {
        return Err("注册表导出文件编码无效。".to_owned());
    }
    let units = bytes[2..]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    String::from_utf16(&units).map_err(|error| format!("注册表导出文件包含无效 UTF-16：{error}"))
}

#[cfg(windows)]
fn encode_registry_export(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

#[cfg(windows)]
fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("创建新文件失败：{error}"))?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("写入或同步文件失败：{error}"));
    if result.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    result
}

#[cfg(windows)]
struct PrivateRegistryTempDir(PathBuf);

#[cfg(windows)]
impl PrivateRegistryTempDir {
    fn create() -> Result<Self, String> {
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{FALSE, HLOCAL};
        use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
        use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
        use windows::Win32::Storage::FileSystem::CreateDirectoryW;
        use windows::Win32::System::Memory::LocalFree;

        if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
            return Err("创建注册表还原私有目录需要管理员权限。".to_owned());
        }
        let root = windows_directory()?.join("Temp");
        let root_metadata = fs::symlink_metadata(&root)
            .map_err(|error| format!("读取 Windows 临时目录失败：{error}"))?;
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            return Err("Windows 临时目录不是受支持的普通目录。".to_owned());
        }
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)
            .map_err(|error| format!("生成私有目录随机名称失败：{error}"))?;
        let suffix = random
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let path = root.join(format!("kudu-reg-restore-{suffix}"));
        let sddl = to_wide("D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;OW)");
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        if !unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR::from_raw(sddl.as_ptr()),
                1,
                &mut descriptor,
                None,
            )
        }
        .as_bool()
        {
            return Err(format!(
                "构建注册表还原私有目录 ACL 失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: FALSE,
        };
        let path_wide = path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let created =
            unsafe { CreateDirectoryW(PCWSTR::from_raw(path_wide.as_ptr()), Some(&attributes)) }
                .as_bool();
        let _ = unsafe { LocalFree(HLOCAL(descriptor.0 as isize)) };
        if !created {
            return Err(format!(
                "创建 ACL 受限的注册表还原私有目录失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        if let Err(error) = verify_private_temp_acl(&path) {
            let _ = fs::remove_dir(&path);
            return Err(error);
        }
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(windows)]
impl Drop for PrivateRegistryTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(windows)]
fn verify_private_temp_acl(path: &Path) -> Result<(), String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::HLOCAL;
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    };
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
    use windows::Win32::System::Memory::LocalFree;

    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut dacl = std::ptr::null_mut();
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR::from_raw(wide_path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            &mut descriptor,
        )
    };
    if status.0 != 0 {
        return Err(format!("读取注册表还原目录 ACL 失败：Win32 {}。", status.0));
    }
    let mut sddl = PWSTR::null();
    let converted = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            1,
            DACL_SECURITY_INFORMATION.0,
            &mut sddl,
            None,
        )
    }
    .as_bool();
    if !converted {
        let _ = unsafe { LocalFree(HLOCAL(descriptor.0 as isize)) };
        return Err(format!(
            "验证注册表还原目录 ACL 失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let text = unsafe {
        let mut length = 0usize;
        while *sddl.0.add(length) != 0 {
            length += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(sddl.0, length))
    };
    let _ = unsafe { LocalFree(HLOCAL(sddl.0 as isize)) };
    let _ = unsafe { LocalFree(HLOCAL(descriptor.0 as isize)) };
    if !is_expected_private_dacl(&text) {
        return Err("注册表还原私有目录 ACL 与安全策略不符，拒绝继续。".to_owned());
    }
    Ok(())
}

fn is_expected_private_dacl(sddl: &str) -> bool {
    let Some(dacl) = sddl.split_once("D:P").map(|(_, rest)| rest) else {
        return false;
    };
    let dacl = dacl.split_once("S:").map_or(dacl, |(value, _)| value);
    let mut aces = Vec::new();
    let mut remaining = dacl;
    while let Some(start) = remaining.find('(') {
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find(')') else {
            return false;
        };
        aces.push(&after_start[..end]);
        remaining = &after_start[end + 1..];
    }
    if aces.len() != 3 {
        return false;
    }
    let has_ace = |sid: &str, rights: &[&str]| {
        aces.iter().any(|ace| {
            let parts = ace.split(';').collect::<Vec<_>>();
            parts.len() == 6
                && parts[0] == "A"
                && parts[1].contains("OI")
                && parts[1].contains("CI")
                && rights.contains(&parts[2])
                && parts[5] == sid
        })
    };
    has_ace("BA", &["FA", "0x1f01ff"])
        && has_ace("SY", &["FA", "0x1f01ff"])
        && has_ace("OW", &["0x1200a9"])
}

#[cfg(windows)]
fn run_reg(arguments: &[OsString], timeout: Duration) -> Result<String, String> {
    let executable = system_directory()?.join("reg.exe");
    let (stdout, stderr) = run_bounded_command(
        &executable,
        arguments,
        timeout,
        None,
        MAX_REG_COMMAND_OUTPUT_BYTES,
    )?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    );
    Ok(combined)
}

#[cfg(windows)]
fn run_reg_cancellable(
    arguments: &[OsString],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    let executable = system_directory()?.join("reg.exe");
    let (stdout, stderr) = run_bounded_command(
        &executable,
        arguments,
        timeout,
        cancel,
        MAX_REG_COMMAND_OUTPUT_BYTES,
    )?;
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    ))
}

#[cfg(windows)]
fn run_bounded_command(
    executable: &Path,
    arguments: &[OsString],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    output_limit: u64,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    use std::os::windows::process::CommandExt;

    let mut child = Command::new(executable)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|error| format!("启动系统工具失败：{error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取系统工具输出。".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取系统工具错误输出。".to_owned())?;
    let stdout_reader = thread::spawn(move || read_bounded_stream(stdout, output_limit));
    let stderr_reader = thread::spawn(move || read_bounded_stream(stderr, output_limit));
    let started = Instant::now();
    let status = loop {
        if cancel.is_some_and(|cancel| cancel.load(std::sync::atomic::Ordering::Acquire)) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err("操作已取消，系统工具进程已终止。".to_owned());
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err("系统工具执行超时，已终止当前操作。".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!("读取系统工具进程状态失败：{error}"));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| "读取系统工具输出线程失败。".to_owned())?
        .map_err(|error| format!("读取系统工具输出失败：{error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "读取系统工具错误输出线程失败。".to_owned())?
        .map_err(|error| format!("读取系统工具错误输出失败：{error}"))?;
    if stdout.len() as u64 > output_limit || stderr.len() as u64 > output_limit {
        return Err(format!("系统工具输出超过 {output_limit} 字节上限。"));
    }
    if !status.success() {
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        );
        return Err(if combined.trim().is_empty() {
            format!("系统工具退出码为 {}。", status.code().unwrap_or(-1))
        } else {
            combined.trim().to_owned()
        });
    }
    Ok((stdout, stderr))
}

#[cfg(windows)]
fn read_bounded_stream(
    mut reader: impl std::io::Read,
    output_limit: u64,
) -> std::io::Result<Vec<u8>> {
    let limit = usize::try_from(output_limit)
        .unwrap_or(usize::MAX)
        .saturating_add(1);
    let mut output = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = limit.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..count.min(remaining)]);
    }
    Ok(output)
}

fn classify_backup_name(name: &str) -> (RegistryBackupSource, bool) {
    let (source, targeted) = app_core::kudu_registry_backup::classify_registry_backup_name(name);
    (source, targeted)
}

#[cfg(windows)]
fn read_first_registry_key(path: &Path) -> Result<Vec<String>, String> {
    use std::io::Read;
    let mut file = fs::File::open(path).map_err(|error| format!("打开注册表备份失败：{error}"))?;
    let mut bytes = vec![0; 64 * 1024];
    let count = file
        .read(&mut bytes)
        .map_err(|error| format!("读取注册表备份开头失败：{error}"))?;
    bytes.truncate(count);
    if bytes.len() < 4 || bytes[..2] != [0xff, 0xfe] {
        return Ok(Vec::new());
    }
    let even_length = bytes.len() - (bytes.len() % 2);
    let text = String::from_utf16_lossy(
        &bytes[2..even_length]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>(),
    );
    Ok(text
        .lines()
        .find_map(|line| {
            line.strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
                .filter(|key| !key.is_empty())
                .map(str::to_owned)
        })
        .into_iter()
        .collect())
}

#[cfg(windows)]
fn resolve_backup_file(name: &str) -> Result<PathBuf, String> {
    if !is_valid_registry_backup_name(name) {
        return Err("无效的注册表备份名称。".to_owned());
    }
    let directory = backup_directory()?;
    let path = directory.join(name);
    let metadata =
        fs::symlink_metadata(&path).map_err(|error| format!("读取注册表备份文件失败：{error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("注册表备份不是普通文件。".to_owned());
    }
    let canonical_directory =
        fs::canonicalize(&directory).map_err(|error| format!("解析 Kudu 备份目录失败：{error}"))?;
    let canonical_file =
        fs::canonicalize(&path).map_err(|error| format!("解析注册表备份路径失败：{error}"))?;
    if canonical_file.parent() != Some(canonical_directory.as_path()) {
        return Err("注册表备份文件位于备份目录之外。".to_owned());
    }
    Ok(canonical_file)
}

#[cfg(windows)]
fn open_explorer(path: &Path, select_file: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let root = windows_directory()?;
    let explorer = root.join("explorer.exe");
    let mut command = std::process::Command::new(&explorer);
    if select_file {
        command.arg(format!("/select,{}", path.display()));
    } else {
        command.arg(path);
    }
    command
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|error| format!("打开文件资源管理器失败：{error}"))?;
    Ok(())
}

fn system_time_to_iso8601(time: SystemTime) -> Option<String> {
    let duration = time.duration_since(UNIX_EPOCH).ok()?;
    let total_seconds = duration.as_secs();
    let days = (total_seconds / 86_400) as i64;
    let seconds = total_seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60,
        duration.subsec_millis()
    ))
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::{
        civil_from_days, is_expected_private_dacl, normalize_windows_path_for_seal,
        system_time_to_iso8601,
    };
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn formats_registry_backup_timestamp_as_utc_iso8601() {
        assert_eq!(
            system_time_to_iso8601(UNIX_EPOCH + Duration::from_millis(1_735_689_600_123)),
            Some("2025-01-01T00:00:00.123Z".to_owned())
        );
    }

    #[test]
    fn converts_leap_day_and_century_boundaries() {
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(11_015), (2000, 2, 28));
    }

    #[test]
    fn seal_path_normalization_matches_ordinary_windows_and_unc_paths() {
        assert_eq!(
            normalize_windows_path_for_seal(r"\\?\C:\Kudu Backups"),
            r"C:\Kudu Backups"
        );
        assert_eq!(
            normalize_windows_path_for_seal(r"\\?\UNC\server\share\Kudu Backups"),
            r"\\server\share\Kudu Backups"
        );
        assert_eq!(
            normalize_windows_path_for_seal(r"C:/Kudu Backups"),
            r"C:\Kudu Backups"
        );
    }

    #[test]
    fn private_acl_allows_only_admins_system_and_read_only_owner_rights() {
        assert!(is_expected_private_dacl(
            "O:SYG:SYD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;OW)"
        ));
        assert!(!is_expected_private_dacl(
            "O:SYG:SYD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FA;;;OW)"
        ));
        assert!(!is_expected_private_dacl(
            "O:SYG:SYD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;OW)(A;OICI;FA;;;WD)"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn validates_task_backup_paths_and_task_xml_without_starting_system_tools() {
        use super::{decode_and_validate_task_xml, validate_task_backup_path};

        assert_eq!(
            validate_task_backup_path("\\Vendor\\系统维护\\Weekly Task").unwrap(),
            "\\Vendor\\系统维护\\Weekly Task"
        );
        assert!(validate_task_backup_path("\\Vendor\\..\\Task").is_err());
        assert!(validate_task_backup_path("\\Vendor\\Task & run").is_err());
        assert_eq!(
            decode_and_validate_task_xml(
                b"<?xml version=\"1.0\"?><Task version=\"1.2\"><Settings/></Task>"
            )
            .unwrap(),
            "<?xml version=\"1.0\"?><Task version=\"1.2\"><Settings/></Task>"
        );
        assert!(decode_and_validate_task_xml(b"<Task><Settings/>").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn backup_listing_marks_only_exactly_sealed_targeted_exports_restorable() {
        use super::{describe_backup, RegistryBackupBlock};
        use std::time::UNIX_EPOCH;

        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-registry-list-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        std::fs::create_dir(&directory).expect("create isolated listing directory");
        let path = directory.join("registry-backup-targeted-2025-01-01T00-00-00-000Z.reg");
        let bytes = super::encode_registry_export(
            "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\Example]\r\n\"Enabled\"=dword:00000001\r\n\r\n",
        );
        std::fs::write(&path, &bytes).expect("write registry export fixture");
        let digest = crate::sha256::sha256_bytes(&bytes).expect("hash registry export fixture");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();

        let sealed = describe_backup(
            &path,
            name.clone(),
            bytes.len() as u64,
            Ok(std::time::SystemTime::now()),
            Some(&digest),
        );
        let tampered = describe_backup(
            &path,
            name,
            bytes.len() as u64,
            Ok(std::time::SystemTime::now()),
            Some(&"0".repeat(64)),
        );

        std::fs::remove_dir_all(directory).expect("remove isolated listing directory");
        assert!(sealed.restorable);
        assert_eq!(sealed.blocked, None);
        assert!(!tampered.restorable);
        assert_eq!(tampered.blocked, Some(RegistryBackupBlock::Unverified));
    }

    #[cfg(windows)]
    #[test]
    fn elevated_private_registry_temp_directory_uses_verified_acl_and_is_cleaned_up() {
        if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
            return;
        }
        let directory = super::PrivateRegistryTempDir::create().expect("create private temp dir");
        let marker = directory.path().join("marker.tmp");
        super::write_new_file(&marker, b"private").expect("write private marker");
        assert_eq!(
            std::fs::read(&marker).expect("read private marker"),
            b"private"
        );
        let path = directory.path().to_path_buf();
        drop(directory);
        assert!(!path.exists());
    }
}
