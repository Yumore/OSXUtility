use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_recovery::KuduRecoveryProvider;
use app_core::kudu_registry_backup::{
    collect_registry_backup_targets, KuduRegistryBackupProvider, RegistryBackupBlock,
    RegistryBackupSource,
};
use app_core::kudu_registry_cleaner::{
    apply_ignored_registry_tweaks, is_protected_registry_delete_key, normalize_registry_hive,
    KuduRegistryCleanerProvider, KuduRegistryCleanerSafetyProvider, RegistryEntry,
    RegistryEntryType, RegistryFixAction, RegistryFixFailure, RegistryFixOperation,
    RegistryFixResult, RegistryRisk,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static NEXT_ENTRY_ID: AtomicU64 = AtomicU64::new(1);
static REGISTRY_IGNORED_UPDATE_LOCK: Mutex<()> = Mutex::new(());

const MAX_SCAN_SESSIONS: usize = 3;

/// Binds Registry Cleaner mutations to Kudu's sealed backup store and recovery
/// journal. A successful `create_backup` is required before any cleanup starts.
pub struct WindowsKuduRegistryCleanerSafety {
    backups: Arc<dyn KuduRegistryBackupProvider>,
    recovery: Arc<dyn KuduRecoveryProvider>,
}

impl WindowsKuduRegistryCleanerSafety {
    pub fn new(
        backups: Arc<dyn KuduRegistryBackupProvider>,
        recovery: Arc<dyn KuduRecoveryProvider>,
    ) -> Self {
        Self { backups, recovery }
    }
}

impl KuduRegistryCleanerSafetyProvider for WindowsKuduRegistryCleanerSafety {
    fn create_backup(
        &self,
        entries: &[RegistryEntry],
        full: bool,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        if cancel.load(Ordering::Acquire) {
            return Err("注册表备份已取消；未执行清理操作。".to_owned());
        }
        let targets = collect_registry_backup_targets(entries);
        if targets.keys.is_empty() && targets.tasks.is_empty() {
            return Err("清理候选项没有可备份的目标；未执行任何修改。".to_owned());
        }

        // The backup API verifies every file and integrity seal while
        // publishing it. Capture names first, then require a newly listed
        // Registry artifact for any registry target.
        let previous_names = if targets.keys.is_empty() {
            HashSet::new()
        } else {
            self.backups
                .list_backups()?
                .into_iter()
                .map(|backup| backup.name.to_ascii_lowercase())
                .collect::<HashSet<_>>()
        };

        self.backups.create_cleaner_backup(entries, full, cancel)?;
        if cancel.load(Ordering::Acquire) {
            return Err("注册表备份已取消；未执行清理操作。".to_owned());
        }

        if !targets.keys.is_empty() {
            let verified = self.backups.list_backups()?.into_iter().any(|backup| {
                !previous_names.contains(&backup.name.to_ascii_lowercase())
                    && backup.source == RegistryBackupSource::Registry
                    // Full exports are deliberately not offered for direct
                    // restore by the UI, so the shared listing marks them
                    // `FullExport` even when the writer has sealed and
                    // verified every artifact. `create_cleaner_backup` only
                    // returns success after that integrity check.
                    && (backup.restorable
                        || backup.blocked == Some(RegistryBackupBlock::FullExport))
                    && backup.key_count > 0
            });
            if !verified {
                return Err(
                    "未发现本次生成且已密封核验的可还原注册表备份；未执行任何修改。".to_owned(),
                );
            }
        }

        if cancel.load(Ordering::Acquire) {
            return Err("注册表备份已取消；未执行清理操作。".to_owned());
        }
        Ok(())
    }

    fn record_dword_change(
        &self,
        key: &str,
        name: &str,
        label: &str,
        before: Option<u32>,
        after: Option<u32>,
        apply: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        self.recovery
            .record_dword_change("registry", label, key, name, before, after, apply)
    }
}

pub struct WindowsKuduRegistryCleaner {
    safety: Arc<dyn KuduRegistryCleanerSafetyProvider>,
    sessions: Mutex<Vec<HashMap<String, RegistryEntry>>>,
    scan_cancel: Mutex<Option<Arc<AtomicBool>>>,
    fix_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

impl WindowsKuduRegistryCleaner {
    pub fn new(safety: Arc<dyn KuduRegistryCleanerSafetyProvider>) -> Self {
        Self {
            safety,
            sessions: Mutex::new(Vec::new()),
            scan_cancel: Mutex::new(None),
            fix_cancel: Mutex::new(None),
        }
    }

    /// Construct a cleaner wired to the shared Kudu backup and recovery stores.
    pub fn with_stores(
        backups: Arc<dyn KuduRegistryBackupProvider>,
        recovery: Arc<dyn KuduRecoveryProvider>,
    ) -> Self {
        Self::new(Arc::new(WindowsKuduRegistryCleanerSafety::new(
            backups, recovery,
        )))
    }

    fn begin_operation(slot: &Mutex<Option<Arc<AtomicBool>>>) -> Result<Arc<AtomicBool>, String> {
        let mut current = slot
            .lock()
            .map_err(|_| "Kudu 注册表扫描状态锁已损坏。".to_owned())?;
        if let Some(previous) = current.take() {
            previous.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *current = Some(Arc::clone(&cancel));
        Ok(cancel)
    }

    fn finish_operation(slot: &Mutex<Option<Arc<AtomicBool>>>, current: &Arc<AtomicBool>) {
        if let Ok(mut active) = slot.lock() {
            if active
                .as_ref()
                .is_some_and(|candidate| Arc::ptr_eq(candidate, current))
            {
                *active = None;
            }
        }
    }
}

impl KuduRegistryCleanerProvider for WindowsKuduRegistryCleaner {
    fn is_available(&self) -> bool {
        cfg!(windows)
    }

    fn scan(&self) -> Result<Vec<RegistryEntry>, String> {
        #[cfg(windows)]
        {
            let cancel = Self::begin_operation(&self.scan_cancel)?;
            let result = (|| {
                let settings = super::kudu_config::WindowsKuduSettingsStore.read_config()?;
                let ignored = settings
                    .as_ref()
                    .and_then(|config| config.get("settings"))
                    .and_then(|settings| settings.get("registryIgnoredTweaks"))
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let mut entries = scan_registry(&cancel)?;
                apply_ignored_registry_tweaks(&mut entries, &ignored);
                let session = entries
                    .iter()
                    .map(|entry| (entry.id.clone(), entry.clone()))
                    .collect::<HashMap<_, _>>();
                let mut sessions = self
                    .sessions
                    .lock()
                    .map_err(|_| "Kudu 注册表扫描会话锁已损坏。".to_owned())?;
                sessions.push(session);
                if sessions.len() > MAX_SCAN_SESSIONS {
                    let remove_count = sessions.len() - MAX_SCAN_SESSIONS;
                    sessions.drain(0..remove_count);
                }
                Ok(entries)
            })();
            Self::finish_operation(&self.scan_cancel, &cancel);
            result
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 注册表清理仅支持 Windows。".to_owned())
        }
    }

    fn cancel_scan(&self) {
        if let Ok(active) = self.scan_cancel.lock() {
            if let Some(cancel) = active.as_ref() {
                cancel.store(true, Ordering::Release);
            }
        }
    }

    fn fix(
        &self,
        entry_ids: &[String],
        progress: &mut dyn FnMut(usize, usize, &str),
    ) -> Result<RegistryFixResult, String> {
        #[cfg(windows)]
        {
            let cancel = Self::begin_operation(&self.fix_cancel)?;
            let result = self.fix_selected(entry_ids, progress, &cancel);
            Self::finish_operation(&self.fix_cancel, &cancel);
            result
        }
        #[cfg(not(windows))]
        {
            let _ = (entry_ids, progress);
            Err("Kudu 注册表清理仅支持 Windows。".to_owned())
        }
    }

    fn cancel_fix(&self) {
        if let Ok(active) = self.fix_cancel.lock() {
            if let Some(cancel) = active.as_ref() {
                cancel.store(true, Ordering::Release);
            }
        }
    }

    fn set_tweaks_ignored(&self, signatures: &[String], ignored: bool) -> Result<(), String> {
        #[cfg(windows)]
        {
            if signatures.len() > 200
                || signatures
                    .iter()
                    .any(|signature| signature.len() > 1024 || signature.contains('\0'))
            {
                return Err("注册表忽略项数量或签名长度超出限制。".to_owned());
            }
            let _guard = REGISTRY_IGNORED_UPDATE_LOCK
                .lock()
                .map_err(|_| "Kudu 注册表忽略项更新锁已损坏。".to_owned())?;
            let store = super::kudu_config::WindowsKuduSettingsStore;
            let settings = store
                .read_config()?
                .and_then(|config| config.get("settings").cloned())
                .unwrap_or(Value::Null);
            let mut values = settings
                .get("registryIgnoredTweaks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let signatures = signatures.iter().collect::<HashSet<_>>();
            if ignored {
                for signature in signatures {
                    if !values.iter().any(|value| value == signature) {
                        values.push((*signature).clone());
                    }
                }
            } else {
                values.retain(|value| !signatures.contains(value));
            }
            if values.len() > 200 {
                values.drain(0..values.len() - 200);
            }
            store.update_setting(
                "settings.registryIgnoredTweaks",
                Value::Array(values.into_iter().map(Value::String).collect()),
            )?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = (signatures, ignored);
            Err("Kudu 注册表设置仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
impl WindowsKuduRegistryCleaner {
    fn fix_selected(
        &self,
        entry_ids: &[String],
        progress: &mut dyn FnMut(usize, usize, &str),
        cancel: &AtomicBool,
    ) -> Result<RegistryFixResult, String> {
        let entries = {
            let sessions = self
                .sessions
                .lock()
                .map_err(|_| "Kudu 注册表扫描会话锁已损坏。".to_owned())?;
            resolve_selected_entries(&sessions, entry_ids)
        };
        let result = RegistryFixResult::default();
        if entries.is_empty() {
            progress(0, 0, "没有可修复的已选候选项");
            return Ok(result);
        }
        let full_backup = registry_backup_mode_is_full();

        let total = entries.len();
        let result =
            run_after_registry_backup(self.safety.as_ref(), &entries, full_backup, cancel, || {
                let mut result = RegistryFixResult::default();
                for (index, entry) in entries.iter().enumerate() {
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    progress(
                        index + 1,
                        total,
                        &format!(
                            "正在处理：{}",
                            entry.issue.chars().take(80).collect::<String>()
                        ),
                    );
                    if let Err(error) = apply_registry_fix(entry, cancel, self.safety.as_ref()) {
                        result.failed += 1;
                        result.failures.push(RegistryFixFailure {
                            issue: entry.issue.clone(),
                            reason: safe_failure_reason(&error),
                        });
                    } else {
                        result.fixed += 1;
                    }
                }
                progress(total, total, "完成");
                Ok(result)
            })
            .inspect_err(|_| {
                progress(0, total, "注册表备份失败或已取消，未执行任何修改");
            })?;
        Ok(result)
    }
}

fn run_after_registry_backup<T>(
    safety: &dyn KuduRegistryCleanerSafetyProvider,
    entries: &[RegistryEntry],
    full_backup: bool,
    cancel: &AtomicBool,
    apply: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Operation cancelled".to_owned());
    }
    if !entries.is_empty() {
        // The adapter owns file creation and sealing through the shared Kudu
        // backup store. Mutations fail closed because proceeding without a
        // rollback backup would violate the approved safety contract.
        if let Err(error) = safety.create_backup(entries, full_backup, cancel) {
            if cancel.load(Ordering::Acquire) {
                return Err("Operation cancelled".to_owned());
            }
            return Err(format!(
                "注册表备份失败，未执行任何修改：{}",
                safe_failure_reason(&error)
            ));
        }
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Operation cancelled".to_owned());
    }
    apply()
}

fn resolve_selected_entries(
    sessions: &[HashMap<String, RegistryEntry>],
    entry_ids: &[String],
) -> Vec<RegistryEntry> {
    let mut seen = HashSet::new();
    entry_ids
        .iter()
        .filter(|id| seen.insert((*id).clone()))
        .filter_map(|id| {
            sessions
                .iter()
                .rev()
                .find_map(|session| session.get(id))
                .filter(|entry| entry.selected)
        })
        .cloned()
        .collect()
}

#[cfg(windows)]
fn registry_backup_mode_is_full() -> bool {
    super::kudu_config::WindowsKuduSettingsStore
        .read_config()
        .ok()
        .flatten()
        .and_then(|config| config.get("settings").cloned())
        .and_then(|settings| settings.get("backupMode").cloned())
        .and_then(|value| value.as_str().map(str::to_owned))
        .is_some_and(|mode| mode == "full")
}

#[cfg(windows)]
fn scan_registry(cancel: &AtomicBool) -> Result<Vec<RegistryEntry>, String> {
    let mut entries = Vec::new();
    scan_broken_app_paths(&mut entries, cancel);
    scan_shared_dlls(&mut entries, cancel);
    scan_startup_values(&mut entries, cancel);
    scan_file_associations(&mut entries, cancel);
    scan_fonts(&mut entries, cancel);
    scan_mui_cache(&mut entries, cancel);
    scan_firewall_rule_paths(&mut entries, cancel);
    scan_context_menu_handlers(&mut entries, cancel);
    scan_installer_folders(&mut entries, cancel);
    scan_com_clsid(&mut entries, cancel);
    scan_typelibs(&mut entries, cancel);
    scan_app_compat(&mut entries, cancel);
    scan_orphaned_services(&mut entries, cancel);
    scan_uninstall_entries(&mut entries, cancel);
    scan_mime_handlers(&mut entries, cancel);
    scan_autoplay_handlers(&mut entries, cancel);
    scan_registered_clients(&mut entries, cancel);
    scan_bhos(&mut entries, cancel);
    scan_event_log_sources(&mut entries, cancel);
    scan_interface_proxies(&mut entries, cancel);
    scan_user_choices(&mut entries, cancel);
    scan_security_tweaks(&mut entries, cancel);
    scan_performance_tweaks(&mut entries, cancel);
    scan_network_tweaks(&mut entries, cancel);
    scan_services(&mut entries, cancel);
    scan_scheduled_tasks(&mut entries, cancel)?;
    if cancel.load(Ordering::Acquire) {
        return Ok(Vec::new());
    }
    Ok(entries)
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn push_entry(
    entries: &mut Vec<RegistryEntry>,
    entry_type: RegistryEntryType,
    key_path: impl Into<String>,
    value_name: impl Into<String>,
    issue: impl Into<String>,
    risk: RegistryRisk,
    selected: bool,
    fix: RegistryFixOperation,
) {
    entries.push(RegistryEntry {
        id: next_registry_entry_id(),
        entry_type,
        key_path: key_path.into(),
        value_name: value_name.into(),
        issue: issue.into(),
        risk,
        selected,
        fix: Some(RegistryFixAction {
            op: fix,
            key: None,
            value: None,
            reg_type: None,
            data: None,
        }),
    });
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn push_fix_entry(
    entries: &mut Vec<RegistryEntry>,
    entry_type: RegistryEntryType,
    key_path: impl Into<String>,
    value_name: impl Into<String>,
    issue: impl Into<String>,
    risk: RegistryRisk,
    selected: bool,
    fix: RegistryFixAction,
) {
    entries.push(RegistryEntry {
        id: next_registry_entry_id(),
        entry_type,
        key_path: key_path.into(),
        value_name: value_name.into(),
        issue: issue.into(),
        risk,
        selected,
        fix: Some(fix),
    });
}

fn next_registry_entry_id() -> String {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or_default();
    let sequence = NEXT_ENTRY_ID.fetch_add(1, Ordering::Relaxed);
    format!("{:032x}", time ^ u128::from(sequence))
}

#[cfg(windows)]
fn system_executable(relative: &str) -> Result<PathBuf, String> {
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "无法定位 Windows 系统目录。".to_owned())?;
    let path = windows.join("System32").join(relative);
    if !path.is_file() {
        return Err(format!("找不到系统程序 {}。", path.display()));
    }
    Ok(path)
}

#[cfg(windows)]
fn run_registry_command(
    executable: &Path,
    arguments: &[String],
    timeout: std::time::Duration,
    output_limit: usize,
    cancel: &AtomicBool,
) -> Result<String, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;

    let mut child = Command::new(executable)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|error| format!("启动 {} 失败：{error}", executable.display()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "读取注册表命令输出失败。".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "读取注册表命令错误输出失败。".to_owned())?;
    let stdout_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take((output_limit + 1) as u64)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let stderr_thread = thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr
            .take(64 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });

    let started = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_thread.join();
            let _ = stderr_thread.join();
            return Err("Operation cancelled".to_owned());
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_thread.join();
            let _ = stderr_thread.join();
            return Err("Registry command timed out".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(std::time::Duration::from_millis(20)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("读取注册表命令状态失败：{error}"));
            }
        }
    };
    let stdout = stdout_thread
        .join()
        .map_err(|_| "读取注册表命令输出线程异常退出。".to_owned())?
        .map_err(|error| format!("读取注册表命令输出失败：{error}"))?;
    let stderr = stderr_thread
        .join()
        .map_err(|_| "读取注册表命令错误输出线程异常退出。".to_owned())?
        .map_err(|error| format!("读取注册表命令错误输出失败：{error}"))?;
    if stdout.len() > output_limit {
        return Err("Registry command output exceeded its safety limit".to_owned());
    }
    let stdout = decode_windows_command_output(&stdout);
    if status.success() {
        Ok(normalize_registry_output(&stdout))
    } else {
        let stderr = decode_windows_command_output(&stderr);
        let error = if stderr.trim().is_empty() {
            stdout
        } else {
            stderr
        };
        Err(error
            .lines()
            .next()
            .unwrap_or("Registry command failed")
            .to_owned())
    }
}

#[cfg(windows)]
fn decode_windows_command_output(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16_lossy(&units);
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16_lossy(&units);
    }
    let code_page = unsafe { windows::Win32::Globalization::GetOEMCP() };
    super::hosts_update::decode_windows_code_page(bytes, code_page)
        .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(windows)]
fn run_reg(arguments: &[&str], timeout: u64, cancel: &AtomicBool) -> Result<String, String> {
    let executable = system_executable("reg.exe")?;
    let arguments = arguments
        .iter()
        .map(|argument| (*argument).to_owned())
        .collect::<Vec<_>>();
    run_registry_command(
        &executable,
        &arguments,
        std::time::Duration::from_secs(timeout),
        32 * 1024 * 1024,
        cancel,
    )
}

fn normalize_registry_output(output: &str) -> String {
    output
        .lines()
        .map(|line| {
            if line.starts_with("HKEY_") {
                normalize_registry_hive(line)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn registry_blocks(output: &str) -> impl Iterator<Item = &str> {
    output
        .split("\n\n")
        .filter(|block| !block.trim().is_empty())
}

fn block_key(block: &str) -> Option<&str> {
    block.lines().find_map(|line| {
        let line = line.trim();
        (line.starts_with("HKLM\\")
            || line.starts_with("HKCU\\")
            || line.starts_with("HKCR\\")
            || line.starts_with("HKU\\")
            || line.starts_with("HKCC\\"))
        .then_some(line)
    })
}

fn registry_value_line(line: &str) -> Option<(&str, &str, &str)> {
    let line = line.trim_start();
    for kind in [
        "REG_EXPAND_SZ",
        "REG_MULTI_SZ",
        "REG_DWORD",
        "REG_QWORD",
        "REG_BINARY",
        "REG_NONE",
        "REG_SZ",
    ] {
        let mut search = 0;
        while let Some(relative) = line[search..].find(kind) {
            let start = search + relative;
            let end = start + kind.len();
            let left_ok = start > 0 && line.as_bytes()[start - 1].is_ascii_whitespace();
            let right_ok = end == line.len() || line.as_bytes()[end].is_ascii_whitespace();
            if left_ok && right_ok {
                let name = line[..start].trim();
                let data = line[end..].trim();
                if !name.is_empty() {
                    return Some((name, kind, data));
                }
            }
            search = end;
            if search >= line.len() {
                break;
            }
        }
    }
    None
}

fn registry_value<'a>(block: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    block.lines().find_map(|line| {
        let (value_name, kind, data) = registry_value_line(line)?;
        value_name
            .eq_ignore_ascii_case(name)
            .then_some((kind, data))
    })
}

fn registry_value_lines(output: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    output.lines().filter_map(registry_value_line)
}

#[cfg(test)]
fn csv_fields(line: &str) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    let mut chars = line.chars().peekable();
    while chars.peek().is_some() {
        let mut field = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            loop {
                match chars.next() {
                    Some('"') if chars.peek() == Some(&'"') => {
                        chars.next();
                        field.push('"');
                    }
                    Some('"') => break,
                    Some(ch) => field.push(ch),
                    None => return None,
                }
            }
            if chars.peek() == Some(&',') {
                chars.next();
            } else if chars.peek().is_some() {
                return None;
            }
        } else {
            while let Some(ch) = chars.peek().copied() {
                if ch == ',' {
                    chars.next();
                    break;
                }
                field.push(ch);
                chars.next();
            }
        }
        fields.push(field);
    }
    Some(fields)
}

fn is_not_found_error(error: &str) -> bool {
    let lower = error.to_lowercase();
    lower.contains("unable to find")
        || lower.contains("cannot find")
        || lower.contains("does not exist")
        || lower.contains("not found")
}

fn expand_environment(raw: &str) -> String {
    let mut value = raw.to_owned();
    for (name, fallback) in [
        ("SystemRoot", r"C:\Windows"),
        ("ProgramFiles", r"C:\Program Files"),
        ("ProgramFiles(x86)", r"C:\Program Files (x86)"),
        ("ProgramData", r"C:\ProgramData"),
        ("CommonProgramFiles", r"C:\Program Files\Common Files"),
        ("USERPROFILE", ""),
        ("LOCALAPPDATA", ""),
        ("APPDATA", ""),
    ] {
        let replacement = std::env::var(name).unwrap_or_else(|_| fallback.to_owned());
        value = replace_environment_variable(&value, name, &replacement);
    }
    value
}

fn replace_environment_variable(input: &str, name: &str, replacement: &str) -> String {
    let needle = format!("%{name}%");
    let mut output = String::with_capacity(input.len());
    let mut remaining = input;
    while let Some(index) = remaining
        .to_ascii_lowercase()
        .find(&needle.to_ascii_lowercase())
    {
        output.push_str(&remaining[..index]);
        output.push_str(replacement);
        remaining = &remaining[index + needle.len()..];
    }
    output.push_str(remaining);
    output
}

fn extract_executable_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        return rest.split_once('"').map(|(path, _)| path.trim().to_owned());
    }
    if !trimmed.contains(' ') {
        return Some(trimmed.to_owned());
    }
    let mut splits = trimmed
        .char_indices()
        .filter_map(|(index, ch)| (ch == ' ').then_some(index))
        .collect::<Vec<_>>();
    splits.push(trimmed.len());
    for split in &splits {
        let candidate = trimmed[..*split].trim();
        if !candidate.is_empty() && Path::new(candidate).is_file() {
            return Some(candidate.to_owned());
        }
    }
    for split in splits.iter().rev() {
        let candidate = trimmed[..*split].trim();
        let lower = candidate.to_lowercase();
        if [
            ".exe", ".dll", ".sys", ".cmd", ".bat", ".com", ".msc", ".cpl", ".scr",
        ]
        .iter()
        .any(|extension| lower.ends_with(extension))
        {
            return Some(candidate.to_owned());
        }
    }
    splits.first().map(|split| trimmed[..*split].to_owned())
}

fn valid_windows_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\'
}

fn normalized_executable(raw: &str) -> Option<String> {
    extract_executable_path(raw).map(|path| expand_environment(&path).replace('"', ""))
}

fn safe_failure_reason(error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("access is denied") || lower.contains("access denied") {
        "Access denied — run as administrator".to_owned()
    } else if is_not_found_error(error) {
        "Key or value no longer exists".to_owned()
    } else if lower.contains("network") {
        "Network error".to_owned()
    } else {
        error
            .lines()
            .next()
            .unwrap_or("Unknown error")
            .chars()
            .take(120)
            .collect()
    }
}

fn parse_registry_dword_value(value: Option<(String, String)>) -> Result<Option<u32>, String> {
    match value {
        None => Ok(None),
        Some((kind, data)) if kind.eq_ignore_ascii_case("REG_DWORD") => {
            let digits = data
                .strip_prefix("0x")
                .or_else(|| data.strip_prefix("0X"))
                .ok_or_else(|| "Registry REG_DWORD value is malformed".to_owned())?;
            u32::from_str_radix(digits, 16)
                .map(Some)
                .map_err(|_| "Registry REG_DWORD value is malformed".to_owned())
        }
        Some(_) => Err("Registry value exists but is not REG_DWORD".to_owned()),
    }
}

fn task_path_parts(path: &str) -> Option<(String, String)> {
    let normalized = path.replace('/', "\\");
    if normalized.len() > 1024
        || !normalized
            .chars()
            .all(|ch| ch == '\\' || ch.is_alphanumeric() || " -._(){},".contains(ch))
        || normalized
            .split('\\')
            .any(|segment| segment == "." || segment == "..")
    {
        return None;
    }
    if let Some(index) = normalized.rfind('\\') {
        if index + 1 == normalized.len() {
            return None;
        }
        Some((
            normalized[..=index].to_owned(),
            normalized[index + 1..].to_owned(),
        ))
    } else {
        Some(("\\".to_owned(), normalized))
    }
}

#[cfg(windows)]
fn query_key(
    key: &str,
    extra: &[&str],
    timeout: u64,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let mut args = vec!["query", key];
    args.extend_from_slice(extra);
    run_reg(&args, timeout, cancel)
}

#[cfg(windows)]
fn path_exists(path: &str) -> bool {
    Path::new(path).exists()
}

#[cfg(windows)]
fn query_value_data(
    key: &str,
    value: &str,
    cancel: &AtomicBool,
) -> Result<Option<(String, String)>, String> {
    match query_key(key, &["/v", value], 5, cancel) {
        Ok(output) => Ok(registry_blocks(&output)
            .find_map(|block| registry_value(block, value))
            .map(|(kind, data)| (kind.to_owned(), data.to_owned()))),
        Err(error) if is_not_found_error(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(windows)]
fn scan_broken_app_paths(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let root = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths";
    let Ok(output) = query_key(root, &["/s"], 15, cancel) else {
        return;
    };
    for block in registry_blocks(&output) {
        let Some(key) = block_key(block) else {
            continue;
        };
        if key.eq_ignore_ascii_case(root) {
            continue;
        }
        let Some(("REG_SZ", data)) = registry_value(block, "(Default)") else {
            continue;
        };
        let path = data.trim().trim_matches('"');
        if !path.is_empty() && !path_exists(path) {
            push_entry(
                entries,
                RegistryEntryType::Invalid,
                key,
                "(Default)",
                format!("App path points to missing file: {path}"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteKey,
            );
        }
    }
}

#[cfg(windows)]
fn scan_shared_dlls(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let key = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\SharedDLLs";
    let Ok(output) = query_key(key, &["/s"], 15, cancel) else {
        return;
    };
    for (name, kind, _) in registry_value_lines(&output) {
        if kind.eq_ignore_ascii_case("REG_DWORD") && name.len() > 3 && !path_exists(name) {
            push_entry(
                entries,
                RegistryEntryType::Broken,
                key,
                name,
                format!("Shared DLL reference missing: {name}"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteValue,
            );
        }
    }
}

#[cfg(windows)]
fn scan_startup_values(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    for key in [
        "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
    ] {
        let Ok(output) = query_key(key, &[], 10, cancel) else {
            continue;
        };
        for (name, kind, data) in registry_value_lines(&output) {
            if !kind.eq_ignore_ascii_case("REG_SZ") {
                continue;
            }
            let Some(path) = normalized_executable(data) else {
                continue;
            };
            if path.contains('\\') && !path_exists(&path) {
                push_entry(
                    entries,
                    RegistryEntryType::Broken,
                    key,
                    name,
                    format!("Startup entry points to missing file: {path}"),
                    RegistryRisk::Medium,
                    true,
                    RegistryFixOperation::DeleteValue,
                );
            }
        }
    }
}

#[cfg(windows)]
fn scan_file_associations(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let root = "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts";
    let Ok(output) = query_key(root, &["/s"], 15, cancel) else {
        return;
    };
    for block in registry_blocks(&output) {
        let Some(key) = block_key(block).filter(|key| key.ends_with("\\OpenWithList")) else {
            continue;
        };
        for (value_name, kind, app_name) in registry_value_lines(block) {
            if !kind.eq_ignore_ascii_case("REG_SZ")
                || value_name.eq_ignore_ascii_case("MRUList")
                || !app_name.to_ascii_lowercase().ends_with(".exe")
                || app_name.contains('\\')
                || app_name.contains('/')
            {
                continue;
            }
            let app_path_key = format!(
                "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{app_name}"
            );
            if query_key(&app_path_key, &[], 5, cancel).is_err() {
                push_entry(
                    entries,
                    RegistryEntryType::Obsolete,
                    key,
                    value_name,
                    format!("File association references unregistered app: {app_name}"),
                    RegistryRisk::Low,
                    false,
                    RegistryFixOperation::DeleteValue,
                );
            }
        }
    }
}

#[cfg(windows)]
fn scan_fonts(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let key = "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts";
    let Ok(output) = query_key(key, &["/s"], 15, cancel) else {
        return;
    };
    let font_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_owned());
    for (name, kind, data) in registry_value_lines(&output) {
        if !kind.eq_ignore_ascii_case("REG_SZ") {
            continue;
        }
        let path = if data.contains('\\') || data.contains('/') {
            data.trim().trim_matches('"').to_owned()
        } else {
            Path::new(&font_dir)
                .join("Fonts")
                .join(data.trim().trim_matches('"'))
                .to_string_lossy()
                .into_owned()
        };
        if !path.is_empty() && !path_exists(&path) {
            push_entry(
                entries,
                RegistryEntryType::Invalid,
                key,
                name,
                format!("Font file missing: {path}"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteValue,
            );
        }
    }
}

#[cfg(windows)]
fn scan_mui_cache(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let key =
        "HKCU\\SOFTWARE\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\Shell\\MuiCache";
    let Ok(output) = query_key(key, &["/s"], 15, cancel) else {
        return;
    };
    for (name, _, _) in registry_value_lines(&output) {
        let lower = name.to_ascii_lowercase();
        if let Some(marker) = lower.find(".exe.") {
            let path = &name[..marker + 4];
            if path.contains('\\') && !path_exists(path) {
                push_entry(
                    entries,
                    RegistryEntryType::Obsolete,
                    key,
                    name,
                    format!("MUI cache references uninstalled program: {path}"),
                    RegistryRisk::Low,
                    true,
                    RegistryFixOperation::DeleteValue,
                );
            }
        }
    }
}

#[cfg(windows)]
fn scan_firewall_rule_paths(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let key = "HKLM\\SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy\\FirewallRules";
    let Ok(output) = query_key(key, &["/s"], 15, cancel) else {
        return;
    };
    for (name, kind, data) in registry_value_lines(&output) {
        if !kind.eq_ignore_ascii_case("REG_SZ") {
            continue;
        }
        let Some((_, path)) = data.split_once("App=") else {
            continue;
        };
        let path = path.split('|').next().unwrap_or(path).trim();
        if !path.is_empty() && !path.starts_with('%') && path.contains('\\') && !path_exists(path) {
            push_entry(
                entries,
                RegistryEntryType::Obsolete,
                key,
                name,
                format!("Firewall rule for missing program: {path}"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteValue,
            );
        }
    }
}

#[cfg(windows)]
fn scan_context_menu_handlers(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    for key in [
        "HKCR\\*\\shellex\\ContextMenuHandlers",
        "HKCR\\Directory\\shellex\\ContextMenuHandlers",
        "HKCR\\Folder\\shellex\\ContextMenuHandlers",
    ] {
        let Ok(output) = query_key(key, &["/s"], 10, cancel) else {
            continue;
        };
        for block in registry_blocks(&output) {
            let Some(handler_key) = block_key(block).filter(|name| !name.eq_ignore_ascii_case(key))
            else {
                continue;
            };
            let Some(("REG_SZ", clsid)) = registry_value(block, "(Default)") else {
                continue;
            };
            let clsid = clsid.trim();
            if !is_clsid(clsid) {
                continue;
            }
            if !clsid_exists(clsid, cancel) {
                push_entry(
                    entries,
                    RegistryEntryType::Orphaned,
                    handler_key,
                    clsid,
                    format!("Context menu handler references missing COM object: {clsid}"),
                    RegistryRisk::Low,
                    true,
                    RegistryFixOperation::DeleteKey,
                );
            } else if let Some(missing) = find_missing_clsid_dll(clsid, cancel) {
                let issue = if missing == "no-inproc" {
                    format!("Context menu handler has broken COM registration: {clsid}")
                } else {
                    format!("Context menu handler DLL missing: {missing}")
                };
                push_entry(
                    entries,
                    RegistryEntryType::Broken,
                    handler_key,
                    clsid,
                    issue,
                    RegistryRisk::Medium,
                    true,
                    RegistryFixOperation::DeleteKey,
                );
            }
        }
    }
}

#[cfg(windows)]
fn scan_installer_folders(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let key = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer\\Folders";
    let Ok(output) = query_key(key, &["/s"], 15, cancel) else {
        return;
    };
    for (name, kind, _) in registry_value_lines(&output) {
        if kind.eq_ignore_ascii_case("REG_SZ") && name.len() > 3 && !path_exists(name) {
            push_entry(
                entries,
                RegistryEntryType::Orphaned,
                key,
                name,
                format!("Windows Installer references missing folder: {name}"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteValue,
            );
        }
    }
}

#[cfg(windows)]
fn is_clsid(value: &str) -> bool {
    value.len() == 38
        && value.starts_with('{')
        && value.ends_with('}')
        && value[1..37]
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

#[cfg(windows)]
fn clsid_exists(clsid: &str, cancel: &AtomicBool) -> bool {
    [
        format!("HKCR\\CLSID\\{clsid}"),
        format!("HKCR\\WOW6432Node\\CLSID\\{clsid}"),
    ]
    .iter()
    .any(|key| query_key(key, &[], 5, cancel).is_ok())
}

#[cfg(windows)]
fn find_missing_clsid_dll(clsid: &str, cancel: &AtomicBool) -> Option<String> {
    let mut found_server = false;
    let mut first_missing = None;
    for base in [
        format!("HKCR\\CLSID\\{clsid}"),
        format!("HKCR\\WOW6432Node\\CLSID\\{clsid}"),
    ] {
        let inproc = format!("{base}\\InprocServer32");
        if let Ok(output) = query_key(&inproc, &[], 5, cancel) {
            found_server = true;
            if let Some(("REG_SZ", raw)) =
                registry_blocks(&output).find_map(|block| registry_value(block, "(Default)"))
            {
                let path = raw.trim().trim_matches('"');
                if path.contains('\\') && !path.starts_with('%') {
                    if path_exists(path) {
                        return None;
                    }
                    if first_missing.is_none() {
                        first_missing = Some(path.to_owned());
                    }
                }
            } else {
                return None;
            }
        }
        if query_key(&format!("{base}\\LocalServer32"), &[], 5, cancel).is_ok() {
            return None;
        }
    }
    first_missing.or_else(|| (!found_server).then(|| "no-inproc".to_owned()))
}

#[cfg(windows)]
fn scan_com_clsid(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let Ok(output) = query_key(
        "HKCR\\CLSID",
        &["/s", "/f", "InprocServer32", "/k"],
        20,
        cancel,
    ) else {
        return;
    };
    let mut count = 0;
    for block in registry_blocks(&output) {
        if count >= 50 {
            break;
        }
        let Some(key) = block_key(block).filter(|key| {
            key.to_ascii_lowercase().contains("\\clsid\\")
                && key.to_ascii_lowercase().ends_with("\\inprocserver32")
        }) else {
            continue;
        };
        let parent = key.rsplit_once('\\').and_then(|(parent, _leaf)| {
            parent
                .rsplit_once('\\')
                .map(|(base, clsid)| format!("{base}\\{clsid}"))
        });
        let Some(parent) = parent else { continue };
        let Some(("REG_SZ", raw)) = registry_value(block, "(Default)") else {
            continue;
        };
        let path = raw.trim().trim_matches('"');
        if path.contains('\\') && !path.starts_with('%') && !path_exists(path) {
            let mut fix = delete_key_fix(Some(parent));
            fix.key = fix.key.take();
            push_fix_entry(
                entries,
                RegistryEntryType::Broken,
                key,
                "(Default)",
                format!("COM object DLL missing: {path}"),
                RegistryRisk::Medium,
                false,
                fix,
            );
            count += 1;
        }
    }
}

#[cfg(windows)]
fn scan_typelibs(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let Ok(output) = query_key("HKCR\\TypeLib", &["/s", "/f", "win32", "/k"], 15, cancel) else {
        return;
    };
    let mut count = 0;
    for block in registry_blocks(&output) {
        if count >= 30 {
            break;
        }
        let Some(key) = block_key(block).filter(|key| key.starts_with("HKCR\\TypeLib\\")) else {
            continue;
        };
        let rest = key.strip_prefix("HKCR\\TypeLib\\").unwrap_or_default();
        let Some((guid, suffix)) = rest.split_once('\\') else {
            continue;
        };
        if !is_clsid(guid) || suffix.is_empty() {
            continue;
        }
        let Some(("REG_SZ", raw)) = registry_value(block, "(Default)") else {
            continue;
        };
        let path = raw.trim().trim_matches('"');
        if path.contains('\\') && !path.starts_with('%') && !path_exists(path) {
            push_entry(
                entries,
                RegistryEntryType::Orphaned,
                key,
                "(Default)",
                format!("Type library file missing: {path}"),
                RegistryRisk::Low,
                false,
                RegistryFixOperation::DeleteKey,
            );
            count += 1;
        }
    }
}

#[cfg(windows)]
fn delete_key_fix(key: Option<String>) -> RegistryFixAction {
    RegistryFixAction {
        op: RegistryFixOperation::DeleteKey,
        key,
        value: None,
        reg_type: None,
        data: None,
    }
}

#[cfg(windows)]
fn scan_app_compat(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    for key in [
        "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers",
        "HKCU\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers",
    ] {
        let Ok(output) = query_key(key, &["/s"], 10, cancel) else {
            continue;
        };
        for (path, kind, _) in registry_value_lines(&output) {
            if kind.eq_ignore_ascii_case("REG_SZ") && path.contains('\\') && !path_exists(path) {
                push_entry(
                    entries,
                    RegistryEntryType::Obsolete,
                    key,
                    path,
                    format!("Compatibility shim for uninstalled app: {path}"),
                    RegistryRisk::Low,
                    true,
                    RegistryFixOperation::DeleteValue,
                );
            }
        }
    }
}

#[cfg(windows)]
fn scan_orphaned_services(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let root = "HKLM\\SYSTEM\\CurrentControlSet\\Services";
    let Ok(output) = query_key(root, &["/s", "/f", "ImagePath", "/v"], 20, cancel) else {
        return;
    };
    let mut count = 0;
    for block in registry_blocks(&output) {
        if count >= 40 {
            break;
        }
        let Some(key) = block_key(block).filter(|key| key.starts_with(&format!("{root}\\"))) else {
            continue;
        };
        let name = key.strip_prefix(&format!("{root}\\")).unwrap_or_default();
        if name.contains('\\') {
            continue;
        }
        let Some((kind, raw)) = registry_value(block, "ImagePath") else {
            continue;
        };
        if !kind.eq_ignore_ascii_case("REG_SZ") && !kind.eq_ignore_ascii_case("REG_EXPAND_SZ") {
            continue;
        }
        let Some(path) = normalized_executable(raw) else {
            continue;
        };
        let lower = path.to_lowercase();
        if lower.starts_with("\\systemroot\\")
            || lower.starts_with("c:\\windows\\")
            || lower.contains("\\microsoft\\")
            || lower.contains("\\windows\\")
            || path.starts_with("\\??\\")
            || !valid_windows_drive_path(&path)
        {
            continue;
        }
        if !path_exists(&path) {
            push_entry(
                entries,
                RegistryEntryType::Orphaned,
                key,
                "ImagePath",
                format!("Service \"{name}\" points to missing executable: {path}"),
                RegistryRisk::Medium,
                true,
                RegistryFixOperation::DeleteKey,
            );
            count += 1;
        }
    }
}

#[cfg(windows)]
fn scan_uninstall_entries(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    for root in [
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ] {
        let Ok(output) = query_key(root, &["/s"], 15, cancel) else {
            continue;
        };
        for block in registry_blocks(&output) {
            let Some(key) = block_key(block).filter(|key| !key.eq_ignore_ascii_case(root)) else {
                continue;
            };
            let Some((_, display_name)) = registry_value(block, "DisplayName") else {
                continue;
            };
            let display_name = display_name.trim();
            if display_name.starts_with("Microsoft")
                || display_name.starts_with("Windows")
                || display_name.contains("Update for")
                || display_name.contains("Security Update")
                || display_name.contains("Hotfix")
                || display_name.contains("KB")
            {
                continue;
            }

            let install_location = registry_value(block, "InstallLocation")
                .map(|(_, data)| data.trim().trim_matches('"').to_owned());
            let uninstall =
                registry_value(block, "UninstallString").map(|(_, data)| data.trim().to_owned());
            let mut uninstall_broken = false;
            if let Some(raw) = uninstall.as_deref() {
                let exe = normalized_executable(raw).unwrap_or_default();
                if exe.to_lowercase().contains("msiexec") {
                    // Windows Installer remains able to handle its product codes.
                } else if exe.to_lowercase().contains("rundll32") {
                    let stripped = raw.replace('"', "");
                    if let Some(dll) = find_rundll32_dll(&stripped) {
                        let dll = expand_environment(dll);
                        uninstall_broken =
                            dll.contains('\\') && !dll.starts_with('%') && !path_exists(&dll);
                    }
                } else if exe.contains('\\') && !exe.starts_with('%') && !path_exists(&exe) {
                    uninstall_broken = true;
                }
            }
            let mut install_exists = install_location.as_deref().is_some_and(|raw| {
                let path = expand_environment(raw);
                path.len() > 3
                    && path.contains('\\')
                    && !path.starts_with('%')
                    && path_exists(&path)
            });
            if !install_exists {
                if let Some((_, raw)) = registry_value(block, "DisplayIcon") {
                    let icon = expand_environment(
                        raw.trim()
                            .trim_matches('"')
                            .split(',')
                            .next()
                            .unwrap_or_default()
                            .trim(),
                    );
                    install_exists =
                        icon.contains('\\') && !icon.starts_with('%') && path_exists(&icon);
                }
            }
            let orphaned = (uninstall_broken && !install_exists)
                || (uninstall.is_none() && !install_exists && install_location.is_some());
            if orphaned {
                push_entry(
                    entries,
                    RegistryEntryType::Orphaned,
                    key,
                    "DisplayName",
                    format!("Uninstall entry for removed program: {display_name}"),
                    RegistryRisk::Low,
                    true,
                    RegistryFixOperation::DeleteKey,
                );
            }
        }
    }
}

fn find_rundll32_dll(raw: &str) -> Option<&str> {
    let lower = raw.to_ascii_lowercase();
    let start = lower.find("rundll32")?;
    let after_exe = raw[start..].find(char::is_whitespace)? + start;
    let args = raw[after_exe..].trim_start();
    let end = args.to_ascii_lowercase().find(".dll")? + 4;
    Some(args[..end].trim().trim_matches('"'))
}

#[cfg(windows)]
fn scan_mime_handlers(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let root = "HKCR\\MIME\\Database\\Content Type";
    let Ok(output) = query_key(root, &["/s"], 15, cancel) else {
        return;
    };
    for block in registry_blocks(&output) {
        let Some(key) = block_key(block).filter(|key| key.starts_with(&format!("{root}\\"))) else {
            continue;
        };
        let Some((_, clsid)) = registry_value(block, "CLSID") else {
            continue;
        };
        let clsid = clsid.trim();
        if is_clsid(clsid) && !clsid_exists(clsid, cancel) {
            let mime_type = key.strip_prefix(&format!("{root}\\")).unwrap_or_default();
            push_entry(
                entries,
                RegistryEntryType::Orphaned,
                key,
                "CLSID",
                format!("MIME type \"{mime_type}\" references missing handler: {clsid}"),
                RegistryRisk::Low,
                false,
                RegistryFixOperation::DeleteValue,
            );
        }
    }
}

#[cfg(windows)]
fn scan_autoplay_handlers(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let root =
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\AutoplayHandlers\\Handlers";
    let Ok(output) = query_key(root, &["/s"], 15, cancel) else {
        return;
    };
    for block in registry_blocks(&output) {
        let Some(key) = block_key(block).filter(|key| !key.eq_ignore_ascii_case(root)) else {
            continue;
        };
        let Some((_, raw)) = registry_value(block, "Action") else {
            continue;
        };
        let path = expand_environment(raw.trim().trim_matches('"'));
        if path.contains('\\') && !path.starts_with('%') && !path_exists(&path) {
            push_entry(
                entries,
                RegistryEntryType::Orphaned,
                key,
                "Action",
                format!("AutoPlay handler points to missing file: {path}"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteKey,
            );
        }
    }
}

#[cfg(windows)]
fn scan_registered_clients(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let labels = [
        ("StartMenuInternet", "web browser"),
        ("Mail", "email client"),
        ("Media", "media player"),
        ("News", "news reader"),
        ("Calendar", "calendar app"),
    ];
    for root in [
        "HKLM\\SOFTWARE\\Clients",
        "HKLM\\SOFTWARE\\WOW6432Node\\Clients",
        "HKCU\\SOFTWARE\\Clients",
    ] {
        for (subkey, label) in labels {
            let parent = format!("{root}\\{subkey}");
            let Ok(output) = query_key(&parent, &[], 10, cancel) else {
                continue;
            };
            for line in output.lines() {
                let key = line.trim();
                let Some(client_name) = key.strip_prefix(&format!("{parent}\\")) else {
                    continue;
                };
                if client_name.contains('\\')
                    || client_name.to_lowercase().contains("microsoft")
                    || client_name.to_lowercase().contains("windows")
                    || client_name.eq_ignore_ascii_case("outlook")
                {
                    continue;
                }
                let command_key = format!("{key}\\shell\\open\\command");
                let Ok(command_output) = query_key(&command_key, &[], 5, cancel) else {
                    continue;
                };
                let Some((_, raw)) = registry_blocks(&command_output)
                    .find_map(|block| registry_value(block, "(Default)"))
                else {
                    continue;
                };
                let Some(path) = normalized_executable(raw) else {
                    continue;
                };
                if path.contains('\\') && !path.starts_with('%') && !path_exists(&path) {
                    push_entry(
                        entries,
                        RegistryEntryType::Orphaned,
                        key,
                        "shell\\open\\command",
                        format!(
                            "Registered {label} \"{client_name}\" points to missing executable: {path}"
                        ),
                        RegistryRisk::Low,
                        true,
                        RegistryFixOperation::DeleteKey,
                    );
                }
            }
        }
    }
}

#[cfg(windows)]
fn scan_bhos(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    for root in [
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Browser Helper Objects",
        "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Browser Helper Objects",
    ] {
        let Ok(output) = query_key(root, &[], 10, cancel) else {
            continue;
        };
        for line in output.lines() {
            let key = line.trim();
            let Some(clsid) = key.rsplit('\\').next().filter(|value| is_clsid(value)) else {
                continue;
            };
            if !clsid_exists(clsid, cancel) {
                push_entry(
                    entries,
                    RegistryEntryType::Orphaned,
                    key,
                    clsid,
                    format!("Browser Helper Object references missing COM object: {clsid}"),
                    RegistryRisk::Low,
                    false,
                    RegistryFixOperation::DeleteKey,
                );
            } else if let Some(missing) = find_missing_clsid_dll(clsid, cancel) {
                let issue = if missing == "no-inproc" {
                    format!("Browser Helper Object has broken COM registration: {clsid}")
                } else {
                    format!("Browser Helper Object DLL missing: {missing}")
                };
                push_entry(
                    entries,
                    RegistryEntryType::Orphaned,
                    key,
                    clsid,
                    issue,
                    RegistryRisk::Low,
                    false,
                    RegistryFixOperation::DeleteKey,
                );
            }
        }
    }
}

#[cfg(windows)]
fn scan_event_log_sources(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let root = "HKLM\\SYSTEM\\CurrentControlSet\\Services\\EventLog\\Application";
    let Ok(output) = query_key(root, &[], 10, cancel) else {
        return;
    };
    for line in output.lines() {
        let key = line.trim();
        let Some(name) = key.strip_prefix(&format!("{root}\\")) else {
            continue;
        };
        if name.to_lowercase().starts_with("microsoft")
            || name.to_lowercase().starts_with("windows")
            || name.to_lowercase().starts_with(".net")
            || [
                "application",
                "application error",
                "application hang",
                "eventlog",
                "vssetup",
            ]
            .iter()
            .any(|system| name.eq_ignore_ascii_case(system))
        {
            continue;
        }
        let Ok(values) = query_key(key, &["/v", "EventMessageFile"], 5, cancel) else {
            continue;
        };
        let Some((kind, raw)) =
            registry_blocks(&values).find_map(|block| registry_value(block, "EventMessageFile"))
        else {
            continue;
        };
        if !kind.eq_ignore_ascii_case("REG_SZ") && !kind.eq_ignore_ascii_case("REG_EXPAND_SZ") {
            continue;
        }
        let root_dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_owned());
        let paths = raw
            .split([';', ','])
            .map(|part| expand_environment(part.trim()))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        if paths.iter().any(|path| path.starts_with('%')) {
            continue;
        }
        let checkable = paths
            .iter()
            .filter(|path| path.contains('\\'))
            .collect::<Vec<_>>();
        if !checkable.is_empty() && checkable.iter().all(|path| !path_exists(path)) {
            let has_primary = query_value_data(key, "PrimaryModule", cancel)
                .ok()
                .flatten()
                .is_some();
            if !has_primary {
                let _ = root_dir; // %SystemRoot% was expanded by `expand_environment`.
                push_entry(
                    entries,
                    RegistryEntryType::Orphaned,
                    key,
                    "EventMessageFile",
                    format!("Event log source \"{name}\" — all message files missing"),
                    RegistryRisk::Low,
                    false,
                    RegistryFixOperation::DeleteKey,
                );
            }
        }
    }
}

#[cfg(windows)]
fn scan_interface_proxies(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let Ok(output) = query_key(
        "HKCR\\Interface",
        &["/s", "/f", "ProxyStubClsid32"],
        20,
        cancel,
    ) else {
        return;
    };
    let mut count = 0;
    for block in registry_blocks(&output) {
        if count >= 30 {
            break;
        }
        let Some(key) = block_key(block).filter(|key| key.starts_with("HKCR\\Interface\\")) else {
            continue;
        };
        let rest = key.strip_prefix("HKCR\\Interface\\").unwrap_or_default();
        let Some((guid, tail)) = rest.split_once('\\') else {
            continue;
        };
        if !is_clsid(guid) || !tail.eq_ignore_ascii_case("ProxyStubClsid32") {
            continue;
        }
        let Some((_, proxy)) = registry_value(block, "(Default)") else {
            continue;
        };
        let proxy = proxy.trim();
        if !is_clsid(proxy)
            || [
                "{00000320-0000-0000-C000-000000000046}",
                "{0000033A-0000-0000-C000-000000000046}",
            ]
            .iter()
            .any(|known| proxy.eq_ignore_ascii_case(known))
        {
            continue;
        }
        let missing = if !clsid_exists(proxy, cancel) {
            Some(format!(
                "COM interface references missing proxy stub: {proxy}"
            ))
        } else {
            find_missing_clsid_dll(proxy, cancel).map(|dll| {
                if dll == "no-inproc" {
                    format!("COM interface proxy stub has broken registration: {proxy}")
                } else {
                    format!("COM interface proxy stub DLL missing: {dll}")
                }
            })
        };
        if let Some(issue) = missing {
            let parent = format!("HKCR\\Interface\\{guid}");
            push_fix_entry(
                entries,
                RegistryEntryType::Orphaned,
                key,
                proxy,
                issue,
                RegistryRisk::Medium,
                false,
                delete_key_fix(Some(parent)),
            );
            count += 1;
        }
    }
}

#[cfg(windows)]
fn scan_user_choices(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let root = "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts";
    let Ok(output) = query_key(root, &["/s", "/f", "UserChoice"], 15, cancel) else {
        return;
    };
    for block in registry_blocks(&output) {
        let Some(key) = block_key(block).filter(|key| key.ends_with("\\UserChoice")) else {
            continue;
        };
        let Some((_, prog_id)) = registry_value(block, "ProgId") else {
            continue;
        };
        let prog_id = prog_id.trim();
        if prog_id.is_empty()
            || [
                "AppX",
                "Microsoft.",
                "Windows.",
                "IE.",
                "MSEdge",
                "Acrobat",
                "WMP",
            ]
            .iter()
            .any(|prefix| prog_id.starts_with(prefix))
            || prog_id == "Applications"
        {
            continue;
        }
        if query_key(&format!("HKCR\\{prog_id}"), &[], 3, cancel).is_err() {
            let extension = key
                .strip_prefix(&format!("{root}\\"))
                .and_then(|tail| tail.strip_suffix("\\UserChoice"))
                .unwrap_or("unknown");
            push_entry(
                entries,
                RegistryEntryType::Orphaned,
                key,
                "ProgId",
                format!("Default app for \"{extension}\" references removed program: {prog_id}"),
                RegistryRisk::Low,
                false,
                RegistryFixOperation::DeleteKey,
            );
        }
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn push_set_value(
    entries: &mut Vec<RegistryEntry>,
    entry_type: RegistryEntryType,
    key: &str,
    value: &str,
    issue: impl Into<String>,
    risk: RegistryRisk,
    selected: bool,
    reg_type: &str,
    data: &str,
) {
    push_fix_entry(
        entries,
        entry_type,
        key,
        value,
        issue,
        risk,
        selected,
        RegistryFixAction {
            op: RegistryFixOperation::SetValue,
            key: None,
            value: None,
            reg_type: Some(reg_type.to_owned()),
            data: Some(data.to_owned()),
        },
    );
}

#[cfg(windows)]
fn dword_value(output: &str, name: &str) -> Option<u32> {
    let (kind, raw) = registry_blocks(output).find_map(|block| registry_value(block, name))?;
    if !kind.eq_ignore_ascii_case("REG_DWORD") {
        return None;
    }
    let digits = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X"))?;
    u32::from_str_radix(digits, 16).ok()
}

#[cfg(windows)]
fn scan_security_tweaks(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let uac_key = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System";
    if let Ok(output) = query_key(uac_key, &["/v", "EnableLUA"], 5, cancel) {
        if dword_value(&output, "EnableLUA") == Some(0) {
            push_set_value(
                entries,
                RegistryEntryType::Vulnerability,
                uac_key,
                "EnableLUA",
                "User Account Control (UAC) is disabled — malware can run with admin privileges silently",
                RegistryRisk::High,
                true,
                "REG_DWORD",
                "1",
            );
        }
    }
    let defender_realtime =
        "HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows Defender\\Real-Time Protection";
    if let Ok(output) = query_key(
        defender_realtime,
        &["/v", "DisableRealtimeMonitoring"],
        5,
        cancel,
    ) {
        if dword_value(&output, "DisableRealtimeMonitoring") == Some(1) {
            push_entry(
                entries,
                RegistryEntryType::Vulnerability,
                defender_realtime,
                "DisableRealtimeMonitoring",
                "Windows Defender real-time protection is disabled via policy",
                RegistryRisk::High,
                true,
                RegistryFixOperation::DeleteValue,
            );
            if let Some(entry) = entries.last_mut() {
                entry.fix.as_mut().unwrap().reg_type = Some("REG_DWORD".to_owned());
            }
        }
    }
    let defender = "HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows Defender";
    if let Ok(output) = query_key(defender, &["/v", "DisableAntiSpyware"], 5, cancel) {
        if dword_value(&output, "DisableAntiSpyware") == Some(1) {
            push_entry(
                entries,
                RegistryEntryType::Vulnerability,
                defender,
                "DisableAntiSpyware",
                "Windows Defender antivirus is completely disabled via policy",
                RegistryRisk::High,
                true,
                RegistryFixOperation::DeleteValue,
            );
            if let Some(entry) = entries.last_mut() {
                entry.fix.as_mut().unwrap().reg_type = Some("REG_DWORD".to_owned());
            }
        }
    }
    let autorun_key = "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\Explorer";
    let autorun = query_key(autorun_key, &["/v", "NoDriveTypeAutoRun"], 5, cancel)
        .ok()
        .and_then(|output| dword_value(&output, "NoDriveTypeAutoRun"));
    if autorun.unwrap_or_default() < 0xff {
        let issue = if autorun.is_some() {
            "AutoRun is not fully disabled — removable drives can auto-execute malware"
        } else {
            "AutoRun is not disabled — removable drives can auto-execute malware"
        };
        push_set_value(
            entries,
            RegistryEntryType::Vulnerability,
            autorun_key,
            "NoDriveTypeAutoRun",
            issue,
            RegistryRisk::Medium,
            true,
            "REG_DWORD",
            "255",
        );
    }
    let smb_key = "HKLM\\SYSTEM\\CurrentControlSet\\Services\\LanmanServer\\Parameters";
    if let Ok(output) = query_key(smb_key, &["/v", "SMB1"], 5, cancel) {
        if dword_value(&output, "SMB1").is_some_and(|value| value != 0) {
            push_set_value(
                entries,
                RegistryEntryType::Vulnerability,
                smb_key,
                "SMB1",
                "SMBv1 protocol is enabled — vulnerable to WannaCry and EternalBlue exploits",
                RegistryRisk::High,
                true,
                "REG_DWORD",
                "0",
            );
        }
    }
    let rdp_key = "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Terminal Server";
    if query_key(rdp_key, &["/v", "fDenyTSConnections"], 5, cancel)
        .ok()
        .and_then(|output| dword_value(&output, "fDenyTSConnections"))
        == Some(0)
    {
        let nla_key =
            "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Terminal Server\\WinStations\\RDP-Tcp";
        let nla = query_key(nla_key, &["/v", "UserAuthentication"], 5, cancel)
            .ok()
            .and_then(|output| dword_value(&output, "UserAuthentication"));
        if nla.unwrap_or_default() == 0 {
            push_set_value(
                entries,
                RegistryEntryType::Vulnerability,
                nla_key,
                "UserAuthentication",
                "Remote Desktop is enabled without Network Level Authentication (NLA)",
                RegistryRisk::High,
                true,
                "REG_DWORD",
                "1",
            );
        }
    }
    let policy_key = "HKLM\\SOFTWARE\\Microsoft\\PowerShell\\1\\ShellIds\\Microsoft.PowerShell";
    if let Ok(output) = query_key(policy_key, &["/v", "ExecutionPolicy"], 5, cancel) {
        if let Some(("REG_SZ", policy)) =
            registry_blocks(&output).find_map(|block| registry_value(block, "ExecutionPolicy"))
        {
            let policy_lower = policy.trim().to_lowercase();
            if policy_lower == "unrestricted" || policy_lower == "bypass" {
                push_set_value(
                    entries,
                    RegistryEntryType::Vulnerability,
                    policy_key,
                    "ExecutionPolicy",
                    format!(
                        "PowerShell execution policy is \"{}\" — scripts from any source can run",
                        policy.trim()
                    ),
                    RegistryRisk::Medium,
                    true,
                    "REG_SZ",
                    "RemoteSigned",
                );
            }
        }
    }
    for (name, label) in [
        ("DomainProfile", "Domain"),
        ("StandardProfile", "Private"),
        ("PublicProfile", "Public"),
    ] {
        let key = format!(
            "HKLM\\SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy\\{name}"
        );
        if query_key(&key, &["/v", "EnableFirewall"], 5, cancel)
            .ok()
            .and_then(|output| dword_value(&output, "EnableFirewall"))
            == Some(0)
        {
            push_set_value(
                entries,
                RegistryEntryType::Vulnerability,
                &key,
                "EnableFirewall",
                format!("Windows Firewall is disabled for {label} network profile"),
                RegistryRisk::High,
                true,
                "REG_DWORD",
                "1",
            );
        }
    }
    let remote_registry = "HKLM\\SYSTEM\\CurrentControlSet\\Services\\RemoteRegistry";
    if let Ok(output) = query_key(remote_registry, &["/v", "Start"], 5, cancel) {
        if dword_value(&output, "Start").is_some_and(|value| value == 2 || value == 3) {
            let value = dword_value(&output, "Start").unwrap_or_default();
            push_set_value(
                entries,
                RegistryEntryType::Vulnerability,
                remote_registry,
                "Start",
                format!(
                    "Remote Registry service is {} — allows remote registry access",
                    if value == 2 {
                        "set to auto-start"
                    } else {
                        "enabled"
                    }
                ),
                RegistryRisk::Medium,
                true,
                "REG_DWORD",
                "4",
            );
        }
    }
}

#[cfg(windows)]
fn scan_performance_tweaks(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let key = "HKLM\\SYSTEM\\CurrentControlSet\\Services\\SysMain";
    let Ok(output) = query_key(key, &["/v", "Start"], 5, cancel) else {
        return;
    };
    if !dword_value(&output, "Start").is_some_and(|value| value == 2 || value == 3) {
        return;
    }
    let is_ssd = !cancel.load(Ordering::Acquire)
        && super::kudu_disk_inventory::collect_storage_inventory()
            .ok()
            .is_some_and(|inventory| inventory_reports_drive_as_ssd(&inventory, 'C'));
    let issue = if is_ssd {
        "SysMain (Superfetch) is enabled — unnecessary on your SSD, safe to disable"
    } else {
        "SysMain (Superfetch) is enabled — improves performance on HDDs, only disable if you have an SSD"
    };
    push_set_value(
        entries,
        RegistryEntryType::Performance,
        key,
        "Start",
        issue,
        RegistryRisk::Low,
        is_ssd,
        "REG_DWORD",
        "4",
    );
}

fn inventory_reports_drive_as_ssd(inventory: &Value, drive_letter: char) -> bool {
    let wanted_letter = drive_letter.to_ascii_uppercase().to_string();
    let Some(volumes) = inventory.get("volumes").and_then(Value::as_array) else {
        return false;
    };
    let mut matching_volumes = volumes.iter().filter(|volume| {
        volume
            .get("Letter")
            .and_then(Value::as_str)
            .is_some_and(|letter| letter.eq_ignore_ascii_case(&wanted_letter))
    });
    let Some(volume) = matching_volumes.next() else {
        return false;
    };
    if matching_volumes.next().is_some() {
        return false;
    }
    let Some(disk_number) = volume
        .get("DiskNumber")
        .and_then(Value::as_u64)
        .and_then(|number| u32::try_from(number).ok())
    else {
        return false;
    };
    let Some(disks) = inventory.get("disks").and_then(Value::as_array) else {
        return false;
    };
    let mut matching_disks = disks.iter().filter(|disk| {
        disk.get("Number")
            .and_then(Value::as_u64)
            .and_then(|number| u32::try_from(number).ok())
            == Some(disk_number)
    });
    let Some(disk) = matching_disks.next() else {
        return false;
    };
    if matching_disks.next().is_some() {
        return false;
    }
    disk.get("MediaType")
        .and_then(Value::as_u64)
        .is_some_and(|media_type| media_type == 4)
}

#[cfg(windows)]
fn scan_network_tweaks(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let llmnr_key = "HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows NT\\DNSClient";
    let llmnr = query_key(llmnr_key, &["/v", "EnableMulticast"], 5, cancel)
        .ok()
        .and_then(|output| dword_value(&output, "EnableMulticast"));
    if llmnr != Some(0) {
        push_set_value(
            entries,
            RegistryEntryType::Network,
            llmnr_key,
            "EnableMulticast",
            if llmnr.is_some() {
                "LLMNR is enabled — vulnerable to name resolution poisoning attacks on local networks"
            } else {
                "LLMNR is enabled by default — vulnerable to name resolution poisoning attacks"
            },
            RegistryRisk::Medium,
            true,
            "REG_DWORD",
            "0",
        );
    }
    let wpad_key = "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\\Wpad";
    let wpad = query_key(wpad_key, &["/v", "WpadOverride"], 5, cancel)
        .ok()
        .and_then(|output| dword_value(&output, "WpadOverride"));
    if wpad != Some(1) {
        push_set_value(
            entries,
            RegistryEntryType::Network,
            wpad_key,
            "WpadOverride",
            "WPAD auto-proxy discovery is enabled — can be exploited for man-in-the-middle attacks",
            RegistryRisk::Medium,
            true,
            "REG_DWORD",
            "1",
        );
    }
}

#[cfg(windows)]
fn scan_services(entries: &mut Vec<RegistryEntry>, cancel: &AtomicBool) {
    let key = "HKLM\\SYSTEM\\CurrentControlSet\\Services\\Fax";
    if let Ok(output) = query_key(key, &["/v", "Start"], 5, cancel) {
        if let Some(start) =
            dword_value(&output, "Start").filter(|value| *value == 2 || *value == 3)
        {
            push_set_value(
                entries,
                RegistryEntryType::Service,
                key,
                "Start",
                format!(
                    "Fax service is {} — unnecessary on most machines",
                    if start == 2 {
                        "set to auto-start"
                    } else {
                        "enabled"
                    }
                ),
                RegistryRisk::Low,
                true,
                "REG_DWORD",
                "4",
            );
        }
    }
}

#[cfg(windows)]
fn scan_scheduled_tasks(
    entries: &mut Vec<RegistryEntry>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let tasks = super::kudu_task_scheduler::enumerate_local_exec_actions(cancel)?;
    let mut seen = HashSet::new();
    for task in &tasks {
        if !seen.insert(task.task_path.to_ascii_lowercase()) {
            continue;
        }
        let missing_path = task.actions.iter().find_map(|action| {
            extract_executable_path(&action.executable_path).filter(|path| {
                path.contains('\\')
                    && !path.to_lowercase().starts_with("c:\\windows\\")
                    && !path.starts_with('%')
                    && !path_exists(path)
            })
        });
        if let Some(path) = missing_path {
            push_entry(
                entries,
                RegistryEntryType::Task,
                &task.task_path,
                "Task To Run",
                format!("Scheduled task points to missing executable: {path}"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteTask,
            );
        }
    }
    let third_party = [
        ("Adobe Acrobat Update", "Adobe Acrobat Update"),
        ("Adobe Flash Player", "Adobe Flash Player"),
        ("JavaUpdateSched", "JavaUpdateSched"),
        ("GoogleUpdate", "GoogleUpdate"),
        ("CCleaner", "CCleaner"),
    ];
    for (needle, pattern) in third_party {
        for task in &tasks {
            let matches_pattern = task.task_path.contains(needle)
                || task.actions.iter().any(|action| {
                    action.executable_path.contains(needle) || action.arguments.contains(needle)
                });
            if !matches_pattern {
                continue;
            }
            if task.actions.iter().any(|action| {
                extract_executable_path(&action.executable_path)
                    .is_some_and(|path| path_exists(&path))
            }) {
                continue;
            }
            push_entry(
                entries,
                RegistryEntryType::Task,
                &task.task_path,
                "Scheduled Task",
                format!("Third-party update task \"{pattern}\" — may be for uninstalled software"),
                RegistryRisk::Low,
                true,
                RegistryFixOperation::DeleteTask,
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
fn apply_registry_fix(
    entry: &RegistryEntry,
    cancel: &AtomicBool,
    safety: &dyn KuduRegistryCleanerSafetyProvider,
) -> Result<(), String> {
    let fix = entry
        .fix
        .as_ref()
        .ok_or_else(|| "Entry data not found — try scanning again before fixing".to_owned())?;
    let key = fix.key.as_deref().unwrap_or(&entry.key_path);
    let value = fix.value.as_deref().unwrap_or(&entry.value_name);
    match fix.op {
        RegistryFixOperation::DeleteValue => {
            let mut apply = || run_reg(&["delete", key, "/v", value, "/f"], 10, cancel).map(|_| ());
            if fix
                .reg_type
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("REG_DWORD"))
            {
                let before = read_dword_value(key, value, cancel)?;
                if let Some(before) = before {
                    safety.record_dword_change(
                        key,
                        value,
                        &entry.issue,
                        Some(before),
                        None,
                        &mut apply,
                    )
                } else {
                    apply()
                }
            } else {
                apply()
            }
        }
        RegistryFixOperation::DeleteKey => {
            if is_protected_registry_delete_key(key) {
                return Err(format!("Refusing to delete protected registry key: {key}"));
            }
            run_reg(&["delete", key, "/f"], 10, cancel).map(|_| ())
        }
        RegistryFixOperation::SetValue => {
            let kind = fix
                .reg_type
                .as_deref()
                .ok_or_else(|| "Registry value type is missing".to_owned())?;
            let data = fix
                .data
                .as_deref()
                .ok_or_else(|| "Registry value data is missing".to_owned())?;
            if !matches!(kind, "REG_DWORD" | "REG_SZ") || data.len() > 4096 || data.contains('\0') {
                return Err("Unsupported registry value type or data".to_owned());
            }
            let mut apply = || {
                run_reg(
                    &["add", key, "/v", value, "/t", kind, "/d", data, "/f"],
                    10,
                    cancel,
                )
                .map(|_| ())
            };
            if kind == "REG_DWORD" {
                let before = read_dword_value(key, value, cancel)?;
                let after = data
                    .parse::<u32>()
                    .map_err(|_| "Invalid REG_DWORD data".to_owned())?;
                safety.record_dword_change(
                    key,
                    value,
                    &entry.issue,
                    before,
                    Some(after),
                    &mut apply,
                )
            } else {
                apply()
            }
        }
        RegistryFixOperation::DisableTask | RegistryFixOperation::DeleteTask => {
            let (task_path, task_name) =
                task_path_parts(&entry.key_path).ok_or_else(|| "Invalid task path".to_owned())?;
            if fix.op == RegistryFixOperation::DisableTask {
                super::kudu_task_scheduler::disable_task(&task_path, &task_name, cancel)
            } else {
                super::kudu_task_scheduler::delete_task(&task_path, &task_name, cancel)
            }
        }
    }
}

#[cfg(windows)]
fn read_dword_value(key: &str, value: &str, cancel: &AtomicBool) -> Result<Option<u32>, String> {
    parse_registry_dword_value(query_value_data(key, value, cancel)?)
}

#[cfg(test)]
mod tests {
    use super::{
        csv_fields, extract_executable_path, normalize_registry_output, parse_registry_dword_value,
        registry_value, resolve_selected_entries, run_after_registry_backup,
    };
    use app_core::kudu_registry_cleaner::{
        KuduRegistryCleanerSafetyProvider, RegistryEntry, RegistryEntryType, RegistryRisk,
    };
    use std::collections::HashMap;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    struct RejectingBackup;

    impl KuduRegistryCleanerSafetyProvider for RejectingBackup {
        fn create_backup(
            &self,
            _entries: &[RegistryEntry],
            _full: bool,
            _cancel: &AtomicBool,
        ) -> Result<(), String> {
            Err("backup unavailable".to_owned())
        }

        fn record_dword_change(
            &self,
            _key: &str,
            _name: &str,
            _label: &str,
            _before: Option<u32>,
            _after: Option<u32>,
            apply: &mut dyn FnMut() -> Result<(), String>,
        ) -> Result<(), String> {
            apply()
        }
    }

    struct CancellingBackup(Arc<AtomicBool>);

    impl KuduRegistryCleanerSafetyProvider for CancellingBackup {
        fn create_backup(
            &self,
            _entries: &[RegistryEntry],
            _full: bool,
            cancel: &AtomicBool,
        ) -> Result<(), String> {
            self.0.store(true, std::sync::atomic::Ordering::Release);
            assert!(std::ptr::eq(cancel, self.0.as_ref()));
            Ok(())
        }

        fn record_dword_change(
            &self,
            _key: &str,
            _name: &str,
            _label: &str,
            _before: Option<u32>,
            _after: Option<u32>,
            apply: &mut dyn FnMut() -> Result<(), String>,
        ) -> Result<(), String> {
            apply()
        }
    }

    #[test]
    fn parses_windows_task_csv_fields() {
        assert_eq!(
            csv_fields(r#""PC","\Vendor\Task","x","y","z","a","b","c","C:\Program Files\A.exe""#),
            Some(vec![
                "PC".to_owned(),
                "\\Vendor\\Task".to_owned(),
                "x".to_owned(),
                "y".to_owned(),
                "z".to_owned(),
                "a".to_owned(),
                "b".to_owned(),
                "c".to_owned(),
                "C:\\Program Files\\A.exe".to_owned(),
            ])
        );
        assert_eq!(
            csv_fields("a,b,"),
            Some(vec!["a".to_owned(), "b".to_owned()])
        );
        assert!(csv_fields("\"unterminated").is_none());
    }

    #[test]
    fn parses_registry_values_whose_names_contain_spaces() {
        let output = "HKLM\\Software\\Fonts\n    Arial (TrueType)    REG_SZ    arial.ttf\n";
        assert_eq!(
            registry_value(output, "Arial (TrueType)"),
            Some(("REG_SZ", "arial.ttf"))
        );
    }

    #[test]
    fn only_normalizes_registry_headers_and_not_value_data() {
        assert_eq!(
            normalize_registry_output(
                "HKEY_LOCAL_MACHINE\\Software\\X\n    Value REG_SZ HKEY_CURRENT_USER\\Other"
            ),
            "HKLM\\Software\\X\n    Value REG_SZ HKEY_CURRENT_USER\\Other"
        );
    }

    #[test]
    fn dword_reader_distinguishes_missing_values_from_wrong_types() {
        assert_eq!(parse_registry_dword_value(None), Ok(None));
        assert_eq!(
            parse_registry_dword_value(Some(("REG_DWORD".to_owned(), "0x0000002a".to_owned(),))),
            Ok(Some(42))
        );
        assert!(parse_registry_dword_value(Some(("REG_SZ".to_owned(), "42".to_owned()))).is_err());
        assert!(
            parse_registry_dword_value(Some(("REG_DWORD".to_owned(), "invalid".to_owned(),)))
                .is_err()
        );
    }

    #[test]
    fn fix_resolution_deduplicates_ids_and_ignores_unselected_or_expired_rows() {
        let selected = RegistryEntry {
            id: "selected".to_owned(),
            entry_type: RegistryEntryType::Obsolete,
            key_path: "HKCU\\Software\\Example".to_owned(),
            value_name: "Value".to_owned(),
            issue: "selected finding".to_owned(),
            risk: RegistryRisk::Low,
            selected: true,
            fix: None,
        };
        let unselected = RegistryEntry {
            id: "unselected".to_owned(),
            selected: false,
            ..selected.clone()
        };
        let session = [selected.clone(), unselected]
            .into_iter()
            .map(|entry| (entry.id.clone(), entry))
            .collect::<HashMap<_, _>>();
        let resolved = resolve_selected_entries(
            &[session],
            &[
                "selected".to_owned(),
                "selected".to_owned(),
                "unselected".to_owned(),
                "expired".to_owned(),
            ],
        );
        assert_eq!(resolved, vec![selected]);
    }

    #[test]
    fn backup_failure_prevents_registry_mutation_callback() {
        let entry = RegistryEntry {
            id: "selected".to_owned(),
            entry_type: RegistryEntryType::Obsolete,
            key_path: "HKCU\\Software\\Example".to_owned(),
            value_name: "Value".to_owned(),
            issue: "finding".to_owned(),
            risk: RegistryRisk::Low,
            selected: true,
            fix: None,
        };
        let mutated = AtomicBool::new(false);
        let outcome = run_after_registry_backup(
            &RejectingBackup,
            &[entry],
            false,
            &AtomicBool::new(false),
            || {
                mutated.store(true, std::sync::atomic::Ordering::Release);
                Ok(())
            },
        );
        assert!(outcome.unwrap_err().contains("未执行任何修改"));
        assert!(!mutated.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn cancellation_during_backup_prevents_registry_mutation_callback() {
        let entry = RegistryEntry {
            id: "selected".to_owned(),
            entry_type: RegistryEntryType::Obsolete,
            key_path: "HKCU\\Software\\Example".to_owned(),
            value_name: "Value".to_owned(),
            issue: "finding".to_owned(),
            risk: RegistryRisk::Low,
            selected: true,
            fix: None,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let safety = CancellingBackup(Arc::clone(&cancel));
        let mutated = AtomicBool::new(false);
        let outcome = run_after_registry_backup(&safety, &[entry], false, &cancel, || {
            mutated.store(true, std::sync::atomic::Ordering::Release);
            Ok(())
        });
        assert_eq!(outcome.unwrap_err(), "Operation cancelled");
        assert!(!mutated.load(std::sync::atomic::Ordering::Acquire));
    }

    #[test]
    fn parses_quoted_commands_without_including_arguments() {
        assert_eq!(
            extract_executable_path(r#""C:\Program Files\App\tool.exe" -silent"#),
            Some("C:\\Program Files\\App\\tool.exe".to_owned())
        );
        assert_eq!(
            extract_executable_path("C:\\Tool\\tool.exe -silent"),
            Some("C:\\Tool\\tool.exe".to_owned())
        );
    }
}
