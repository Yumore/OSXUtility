use app_core::cancellation::CancellationToken;
use app_core::kudu_context_menu::{
    KuduContextMenuAction, KuduContextMenuApplyError, KuduContextMenuApplyProgress,
    KuduContextMenuApplyRequest, KuduContextMenuApplyResult, KuduContextMenuEntry,
    KuduContextMenuEntryUpdate, KuduContextMenuHive, KuduContextMenuKind, KuduContextMenuProvider,
    KuduContextMenuScanProgress, KuduContextMenuScanResult, KuduContextMenuScope,
    KuduContextMenuSource, KuduContextMenuStatus,
};
#[cfg(windows)]
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::collections::BTreeMap;
use std::collections::HashMap;
#[cfg(windows)]
use std::fs;
#[cfg(windows)]
use std::io::Write;
#[cfg(windows)]
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_REG_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;
#[cfg(windows)]
const MAX_DISABLED_STATE_BYTES: u64 = 4 * 1024 * 1024;
const BACKUP_KEEP_RUNS: usize = 3;
#[cfg(windows)]
const DISABLED_STATE_VERSION: u8 = 1;
#[cfg(windows)]
static DISABLED_STATE_LOCK: Mutex<()> = Mutex::new(());

#[cfg(windows)]
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
struct DisabledStateEntry {
    key_path: String,
    original_name: String,
    disabled_at: String,
    kind: String,
}

#[cfg(windows)]
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
struct DisabledStateFile {
    version: u8,
    entries: BTreeMap<String, DisabledStateEntry>,
}

#[cfg(windows)]
impl Default for DisabledStateFile {
    fn default() -> Self {
        Self {
            version: DISABLED_STATE_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

#[derive(Default)]
pub struct WindowsKuduContextMenuProvider {
    scan_session: Mutex<HashMap<String, KuduContextMenuEntry>>,
    apply_lock: Mutex<()>,
}

impl KuduContextMenuProvider for WindowsKuduContextMenuProvider {
    fn scan(
        &self,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduContextMenuScanProgress),
    ) -> Result<KuduContextMenuScanResult, String> {
        #[cfg(windows)]
        {
            let result = scan_windows_context_menu(cancellation, progress)?;
            let session = result
                .entries
                .iter()
                .cloned()
                .map(|entry| (entry.id.clone(), entry))
                .collect();
            *self
                .scan_session
                .lock()
                .map_err(|_| "右键菜单扫描会话锁已损坏。".to_owned())? = session;
            Ok(result)
        }
        #[cfg(not(windows))]
        {
            let _ = (cancellation, progress);
            Err("右键菜单管理仅支持 Windows。".to_owned())
        }
    }

    fn apply(
        &self,
        request: &KuduContextMenuApplyRequest,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduContextMenuApplyProgress),
    ) -> Result<KuduContextMenuApplyResult, String> {
        #[cfg(windows)]
        {
            apply_windows_context_menu(self, request, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (request, cancellation, progress);
            Err("右键菜单管理仅支持 Windows。".to_owned())
        }
    }

    fn is_elevated(&self) -> bool {
        #[cfg(windows)]
        {
            crate::win11_debloat_start_menu::is_elevated()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn relaunch_as_admin(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            relaunch_context_menu_as_admin()
        }
        #[cfg(not(windows))]
        {
            Err("管理员重启仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn relaunch_context_menu_as_admin() -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    if crate::win11_debloat_start_menu::is_elevated() {
        return Ok(());
    }
    let executable =
        std::env::current_exe().map_err(|error| format!("读取当前程序路径失败：{error}"))?;
    let path = executable
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let verb = "runas"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(format!(
            "以管理员身份重新启动失败（ShellExecuteW 返回 {}）。",
            result.0
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn apply_windows_context_menu(
    provider: &WindowsKuduContextMenuProvider,
    request: &KuduContextMenuApplyRequest,
    cancellation: &CancellationToken,
    progress: &dyn Fn(KuduContextMenuApplyProgress),
) -> Result<KuduContextMenuApplyResult, String> {
    if request.actions.is_empty() {
        return Err("请至少选择一个右键菜单项。".to_owned());
    }
    if request
        .actions
        .iter()
        .any(|action| action.action == KuduContextMenuAction::Delete)
        && !request.delete_confirmed
    {
        return Err("删除右键菜单项需要先确认不可逆操作。".to_owned());
    }
    let _apply_guard = provider
        .apply_lock
        .lock()
        .map_err(|_| "右键菜单操作锁已损坏。".to_owned())?;
    let session = provider
        .scan_session
        .lock()
        .map_err(|_| "右键菜单扫描会话锁已损坏。".to_owned())?
        .clone();
    let mut seen = std::collections::HashSet::new();
    for action in &request.actions {
        if !seen.insert(action.entry_id.to_lowercase()) {
            return Err("右键菜单操作列表包含重复项目。".to_owned());
        }
        let entry = session
            .get(&action.entry_id)
            .ok_or_else(|| "所选项目已不在本次扫描结果中，请重新扫描。".to_owned())?;
        if entry.protected && action.action != KuduContextMenuAction::Enable {
            return Err("受保护的右键菜单项不能禁用或删除。".to_owned());
        }
    }
    let mut result = KuduContextMenuApplyResult::default();
    if cancellation.is_cancelled() {
        result.cancelled = true;
        return Ok(result);
    }

    // Kudu's frozen IPC exports the shell-extension hives before each apply batch.
    // Backup export failures are best-effort there and do not abort the requested action.
    progress(KuduContextMenuApplyProgress {
        current: 0,
        total: request.actions.len(),
        current_label: "正在备份注册表…".to_owned(),
    });
    backup_context_menu_hives(cancellation);
    let _disabled_state_guard = DISABLED_STATE_LOCK
        .lock()
        .map_err(|_| "右键菜单禁用状态锁已损坏。".to_owned())?;
    let mut disabled_state = read_disabled_state().unwrap_or_default();
    let total = request.actions.len();
    for (index, action) in request.actions.iter().enumerate() {
        if cancellation.is_cancelled() {
            result.cancelled = true;
            break;
        }
        let entry = session
            .get(&action.entry_id)
            .expect("validated scan session entry remains present");
        progress(KuduContextMenuApplyProgress {
            current: index + 1,
            total,
            current_label: format!("{} {}", action.action.as_str(), entry.display_name),
        });
        if entry.requires_admin && !provider.is_elevated() {
            result.failed += 1;
            result.errors.push(KuduContextMenuApplyError {
                entry_id: entry.id.clone(),
                display_name: entry.display_name.clone(),
                reason: "需要管理员权限，请以管理员身份重新启动后重试。".to_owned(),
            });
            continue;
        }
        match apply_one(entry, action.action, cancellation) {
            Ok(()) => {
                result.succeeded += 1;
                update_disabled_state(&mut disabled_state, entry, action.action);
                result.updates.push(KuduContextMenuEntryUpdate {
                    entry_id: entry.id.clone(),
                    status: if action.action == KuduContextMenuAction::Disable {
                        KuduContextMenuStatus::Disabled
                    } else {
                        KuduContextMenuStatus::Enabled
                    },
                    deleted: action.action == KuduContextMenuAction::Delete,
                });
            }
            Err(reason) => {
                result.failed += 1;
                result.errors.push(KuduContextMenuApplyError {
                    entry_id: entry.id.clone(),
                    display_name: entry.display_name.clone(),
                    reason,
                });
            }
        }
    }
    let _ = write_disabled_state(&disabled_state);
    if let Ok(mut current) = provider.scan_session.lock() {
        for update in &result.updates {
            if update.deleted {
                current.remove(&update.entry_id);
            } else if let Some(entry) = current.get_mut(&update.entry_id) {
                entry.status = update.status;
            }
        }
    }
    Ok(result)
}

#[cfg(windows)]
fn apply_one(
    entry: &KuduContextMenuEntry,
    action: KuduContextMenuAction,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    if entry.protected && action != KuduContextMenuAction::Enable {
        return Err("此项目受保护，不能执行该操作。".to_owned());
    }
    match entry.kind {
        KuduContextMenuKind::Verb => match action {
            KuduContextMenuAction::Disable => run_reg_success(
                &[
                    "add",
                    &entry.key_path,
                    "/v",
                    "LegacyDisable",
                    "/t",
                    "REG_SZ",
                    "/d",
                    "",
                    "/f",
                ],
                cancellation,
                std::time::Duration::from_secs(8),
            ),
            KuduContextMenuAction::Enable => {
                // The frozen IPC treats deleting the value as idempotent.
                let _ = run_reg_success(
                    &["delete", &entry.key_path, "/v", "LegacyDisable", "/f"],
                    cancellation,
                    std::time::Duration::from_secs(8),
                );
                Ok(())
            }
            KuduContextMenuAction::Delete => run_reg_success(
                &["delete", &entry.key_path, "/f"],
                cancellation,
                std::time::Duration::from_secs(8),
            ),
        },
        KuduContextMenuKind::Handler => {
            let parent = parent_key(&entry.key_path);
            let enabled_path = entry.key_path.clone();
            let disabled_path = format!("{parent}\\-{}", entry.name);
            match action {
                KuduContextMenuAction::Disable
                    if entry.status == KuduContextMenuStatus::Disabled =>
                {
                    Ok(())
                }
                KuduContextMenuAction::Enable if entry.status == KuduContextMenuStatus::Enabled => {
                    Ok(())
                }
                KuduContextMenuAction::Disable => {
                    run_reg_success(
                        &["copy", &enabled_path, &disabled_path, "/s", "/f"],
                        cancellation,
                        std::time::Duration::from_secs(8),
                    )?;
                    run_reg_success(
                        &["delete", &enabled_path, "/f"],
                        cancellation,
                        std::time::Duration::from_secs(8),
                    )
                }
                KuduContextMenuAction::Enable => {
                    run_reg_success(
                        &["copy", &disabled_path, &enabled_path, "/s", "/f"],
                        cancellation,
                        std::time::Duration::from_secs(8),
                    )?;
                    run_reg_success(
                        &["delete", &disabled_path, "/f"],
                        cancellation,
                        std::time::Duration::from_secs(8),
                    )
                }
                KuduContextMenuAction::Delete => {
                    let target = if entry.status == KuduContextMenuStatus::Disabled {
                        disabled_path
                    } else {
                        enabled_path
                    };
                    run_reg_success(
                        &["delete", &target, "/f"],
                        cancellation,
                        std::time::Duration::from_secs(8),
                    )
                }
            }
        }
    }
}

#[cfg(windows)]
fn disabled_state_path() -> Result<PathBuf, String> {
    Ok(crate::kudu_config::kudu_user_data_directory()?.join("context-menu-disabled.json"))
}

#[cfg(windows)]
fn read_disabled_state() -> Result<DisabledStateFile, String> {
    let path = disabled_state_path()?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DisabledStateFile::default());
        }
        Err(error) => return Err(format!("读取右键菜单禁用状态失败：{error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("右键菜单禁用状态必须是普通文件。".to_owned());
    }
    if metadata.len() > MAX_DISABLED_STATE_BYTES {
        return Err("右键菜单禁用状态文件超过安全长度。".to_owned());
    }
    let bytes = fs::read(&path).map_err(|error| format!("读取右键菜单禁用状态失败：{error}"))?;
    if bytes.len() as u64 > MAX_DISABLED_STATE_BYTES {
        return Err("右键菜单禁用状态文件超过安全长度。".to_owned());
    }
    let state = serde_json::from_slice::<DisabledStateFile>(&bytes)
        .map_err(|error| format!("解析右键菜单禁用状态失败：{error}"))?;
    if state.version != DISABLED_STATE_VERSION
        || state.entries.len() > 20_000
        || state.entries.iter().any(|(id, entry)| {
            id.len() != 16
                || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
                || entry.key_path.len() > 32_768
                || entry.original_name.is_empty()
                || entry.original_name.len() > 4_096
                || entry.disabled_at.len() > 128
                || !matches!(entry.kind.as_str(), "verb" | "handler")
        })
    {
        return Err("右键菜单禁用状态格式或字段不受支持。".to_owned());
    }
    Ok(state)
}

#[cfg(windows)]
fn update_disabled_state(
    state: &mut DisabledStateFile,
    entry: &KuduContextMenuEntry,
    action: KuduContextMenuAction,
) {
    let kind = match entry.kind {
        KuduContextMenuKind::Verb => "verb",
        KuduContextMenuKind::Handler => "handler",
    };
    state.entries.retain(|_, saved| {
        !(saved.kind == kind
            && saved.key_path.eq_ignore_ascii_case(&entry.key_path)
            && saved.original_name.eq_ignore_ascii_case(&entry.name))
    });
    if action == KuduContextMenuAction::Disable {
        state.entries.insert(
            legacy_disabled_state_key(&entry.key_path, &entry.name),
            DisabledStateEntry {
                key_path: entry.key_path.clone(),
                original_name: entry.name.clone(),
                disabled_at: disabled_at_timestamp(),
                kind: kind.to_owned(),
            },
        );
    }
}

#[cfg(windows)]
fn legacy_disabled_state_key(key_path: &str, name: &str) -> String {
    use sha1::{Digest, Sha1};
    let digest = Sha1::digest(format!("{key_path}|{name}").as_bytes());
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(windows)]
fn disabled_at_timestamp() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let seconds = millis.div_euclid(1_000);
    let day = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    let (year, month, date) = civil_from_days(day);
    format!(
        "{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}.{:03}Z",
        second_of_day / 3_600,
        second_of_day / 60 % 60,
        second_of_day % 60,
        millis.rem_euclid(1_000)
    )
}

#[cfg(windows)]
fn write_disabled_state(state: &DisabledStateFile) -> Result<(), String> {
    let path = disabled_state_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "右键菜单禁用状态路径缺少父目录。".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("创建 Kudu 用户数据目录失败：{error}"))?;
    let parent_metadata = fs::symlink_metadata(parent)
        .map_err(|error| format!("检查 Kudu 用户数据目录失败：{error}"))?;
    if parent_metadata.file_type().is_symlink() || !parent_metadata.is_dir() {
        return Err("Kudu 用户数据目录必须是普通目录。".to_owned());
    }
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("右键菜单禁用状态目标必须是普通文件。".to_owned());
        }
    }
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|error| format!("编码右键菜单禁用状态失败：{error}"))?;
    if bytes.len() as u64 > MAX_DISABLED_STATE_BYTES {
        return Err("右键菜单禁用状态文件超过安全长度。".to_owned());
    }
    let (temporary, mut file) = create_disabled_state_temporary(&path)?;
    let write_result = (|| {
        file.write_all(&bytes)
            .map_err(|error| format!("写入右键菜单禁用状态失败：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("刷新右键菜单禁用状态失败：{error}"))?;
        drop(file);
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let source = temporary
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let destination = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(destination.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if !moved.as_bool() {
            return Err(format!(
                "原子保存右键菜单禁用状态失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    write_result
}

#[cfg(windows)]
fn create_disabled_state_temporary(path: &Path) -> Result<(PathBuf, fs::File), String> {
    for attempt in 0..32 {
        let temporary = path.with_file_name(format!(
            ".context-menu-disabled.{}.{}.tmp",
            std::process::id(),
            attempt
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!("创建右键菜单禁用状态临时文件失败：{error}"));
            }
        }
    }
    Err("无法创建唯一的右键菜单禁用状态临时文件。".to_owned())
}

#[cfg(windows)]
fn run_reg_success(
    arguments: &[&str],
    cancellation: &CancellationToken,
    timeout: std::time::Duration,
) -> Result<(), String> {
    let owned = arguments
        .iter()
        .map(|value| (*value).to_owned())
        .collect::<Vec<_>>();
    let output = run_reg_command(&owned, cancellation, timeout)?;
    if output.succeeded {
        Ok(())
    } else {
        Err(clean_reg_error(&output))
    }
}

#[cfg(windows)]
fn clean_reg_error(output: &RegOutput) -> String {
    let message = [output.stderr.trim(), output.stdout.trim()]
        .into_iter()
        .find(|value| !value.is_empty())
        .unwrap_or("reg.exe 操作失败。");
    if let Some((_, message)) = message.split_once("ERROR:") {
        return message.lines().next().unwrap_or(message).trim().to_owned();
    }
    if message.to_lowercase().contains("access is denied") {
        return "拒绝访问，请以管理员身份运行。".to_owned();
    }
    message.chars().take(200).collect()
}

#[cfg(windows)]
fn backup_context_menu_hives(cancellation: &CancellationToken) {
    let Ok(directory) = context_menu_backup_directory() else {
        return;
    };
    if std::fs::create_dir_all(&directory).is_err() {
        return;
    }
    let timestamp = backup_timestamp();
    const TARGETS: [(&str, &str); 11] = [
        (r"HKCR\*\shellex", "AllFileTypes"),
        (r"HKCR\Directory\shellex", "Directory"),
        (r"HKCR\Directory\Background\shellex", "DirectoryBackground"),
        (r"HKCR\Folder\shellex", "Folder"),
        (r"HKCR\Drive\shellex", "Drive"),
        (r"HKCR\AllFilesystemObjects\shellex", "AllFilesystemObjects"),
        (r"HKCR\*\shell", "AllFileTypes-shell"),
        (r"HKCR\Directory\shell", "Directory-shell"),
        (
            r"HKCR\Directory\Background\shell",
            "DirectoryBackground-shell",
        ),
        (r"HKCR\Folder\shell", "Folder-shell"),
        (r"HKCU\Software\Classes", "HKCU-Classes"),
    ];
    for (source, label) in TARGETS {
        if cancellation.is_cancelled() {
            break;
        }
        let destination = directory.join(format!(
            "registry-backup-context-menu-{label}-{timestamp}.reg"
        ));
        let destination = destination.to_string_lossy().into_owned();
        let _ = run_reg_command(
            &["export".into(), source.into(), destination, "/y".into()],
            cancellation,
            std::time::Duration::from_secs(30),
        );
    }
    prune_old_context_menu_backups(&directory);
}

#[cfg(windows)]
fn context_menu_backup_directory() -> Result<std::path::PathBuf, String> {
    use std::path::PathBuf;
    let config = crate::kudu_config::kudu_user_data_directory()?.join("config.json");
    if let Ok(metadata) = std::fs::symlink_metadata(&config) {
        if metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() <= 1_048_576 {
            if let Ok(bytes) = std::fs::read(&config) {
                if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    if let Some(path) = value
                        .get("settings")
                        .and_then(|settings| settings.get("backupPath"))
                        .and_then(serde_json::Value::as_str)
                        .filter(|value| !value.is_empty())
                    {
                        let configured = PathBuf::from(path);
                        if configured.is_absolute() {
                            return Ok(configured);
                        }
                    }
                }
            }
        }
    }
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "无法读取当前用户目录，不能定位 Kudu 备份。".to_owned())?;
    Ok(profile.join("Documents").join("Kudu Backups"))
}

#[cfg(windows)]
fn backup_timestamp() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let seconds = millis.div_euclid(1_000);
    let day = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    let (year, month, date) = civil_from_days(day);
    format!(
        "{year:04}-{month:02}-{date:02}T{:02}-{:02}-{:02}-{:03}Z",
        second_of_day / 3_600,
        second_of_day / 60 % 60,
        second_of_day % 60,
        millis.rem_euclid(1_000)
    )
}

#[cfg(windows)]
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let date = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month, date)
}

#[cfg(windows)]
fn prune_old_context_menu_backups(directory: &std::path::Path) {
    use std::collections::BTreeMap;
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut groups = BTreeMap::<String, Vec<std::path::PathBuf>>::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(timestamp) = context_menu_backup_run_timestamp(name) else {
            continue;
        };
        groups.entry(timestamp).or_default().push(path);
    }
    let mut runs = groups.into_iter().collect::<Vec<_>>();
    runs.sort_by(|left, right| right.0.cmp(&left.0));
    for (_, files) in runs.into_iter().skip(BACKUP_KEEP_RUNS) {
        for path in files {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
fn context_menu_backup_run_timestamp(name: &str) -> Option<String> {
    const LABELS: [&str; 11] = [
        "AllFileTypes",
        "Directory",
        "DirectoryBackground",
        "Folder",
        "Drive",
        "AllFilesystemObjects",
        "AllFileTypes-shell",
        "Directory-shell",
        "DirectoryBackground-shell",
        "Folder-shell",
        "HKCU-Classes",
    ];
    let body = name.strip_prefix("registry-backup-context-menu-")?;
    let body = body.strip_suffix(".reg")?;
    LABELS.iter().find_map(|label| {
        body.strip_prefix(&format!("{label}-"))
            .filter(|timestamp| valid_backup_timestamp(timestamp))
            .map(str::to_owned)
    })
}

#[cfg(windows)]
fn valid_backup_timestamp(value: &str) -> bool {
    value.len() == 24
        && value.as_bytes().iter().enumerate().all(|(index, value)| {
            if [4, 7, 10, 13, 16, 19, 23].contains(&index) {
                *value
                    == if index == 23 {
                        b'Z'
                    } else if index == 10 {
                        b'T'
                    } else {
                        b'-'
                    }
            } else {
                value.is_ascii_digit()
            }
        })
}

#[cfg(windows)]
#[derive(Default)]
struct ParsedKey {
    key_path: String,
    values: HashMap<String, String>,
}

#[cfg(windows)]
fn scan_windows_context_menu(
    cancellation: &CancellationToken,
    progress: &dyn Fn(KuduContextMenuScanProgress),
) -> Result<KuduContextMenuScanResult, String> {
    use std::time::Instant;
    let _disabled_state_guard = DISABLED_STATE_LOCK
        .lock()
        .map_err(|_| "右键菜单禁用状态锁已损坏。".to_owned())?;
    let mut disabled_state = read_disabled_state().unwrap_or_default();
    let started = Instant::now();
    let roots = scan_roots();
    let total = roots.len();
    let mut entries = Vec::new();
    let mut cancelled = false;
    let mut clsid_cache = HashMap::<String, ClsidInfo>::new();
    for (index, root) in roots.iter().enumerate() {
        if cancellation.is_cancelled() {
            cancelled = true;
            break;
        }
        progress(KuduContextMenuScanProgress {
            current: index + 1,
            total,
            current_label: format!("{} {}", root.hive.as_str(), root.scope.as_str()),
        });
        let mut root_entries = scan_shell_verbs(root, cancellation);
        root_entries.extend(scan_shell_handlers(root, &mut clsid_cache, cancellation));
        entries.extend(root_entries);
    }
    if cancellation.is_cancelled() {
        cancelled = true;
    }
    // Match the legacy sort: known sources first, then display name.
    entries.sort_by(|left, right| {
        if left.source == right.source {
            left.display_name
                .to_lowercase()
                .cmp(&right.display_name.to_lowercase())
        } else if left.source == KuduContextMenuSource::Unknown {
            std::cmp::Ordering::Greater
        } else if right.source == KuduContextMenuSource::Unknown {
            std::cmp::Ordering::Less
        } else {
            left.source.as_str().cmp(right.source.as_str())
        }
    });
    disabled_state.entries.retain(|_, saved| {
        saved.kind != "verb"
            || !entries.iter().any(|entry| {
                entry.kind == KuduContextMenuKind::Verb
                    && entry.status == KuduContextMenuStatus::Enabled
                    && entry.key_path.eq_ignore_ascii_case(&saved.key_path)
                    && entry.name.eq_ignore_ascii_case(&saved.original_name)
            })
    });
    let _ = write_disabled_state(&disabled_state);
    let scanned = entries.len();
    let scan_duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    Ok(KuduContextMenuScanResult {
        entries,
        scan_duration_ms,
        scanned,
        cancelled,
    })
}

#[cfg(windows)]
struct ScanRoot {
    hive: KuduContextMenuHive,
    scope: KuduContextMenuScope,
    shell_path: String,
    shell_extensions_path: String,
}

#[cfg(windows)]
fn scan_roots() -> Vec<ScanRoot> {
    use KuduContextMenuHive::{ClassesRoot as Hkcr, CurrentUser as Hkcu};
    use KuduContextMenuScope::{
        AllFiles, AllFilesystemObjects, Directory, DirectoryBackground, Drive, Folder,
    };
    [
        (Hkcr, AllFiles, r"HKCR\*"),
        (Hkcr, Directory, r"HKCR\Directory"),
        (Hkcr, DirectoryBackground, r"HKCR\Directory\Background"),
        (Hkcr, Folder, r"HKCR\Folder"),
        (Hkcr, Drive, r"HKCR\Drive"),
        (Hkcr, AllFilesystemObjects, r"HKCR\AllFilesystemObjects"),
        (Hkcu, AllFiles, r"HKCU\Software\Classes\*"),
        (Hkcu, Directory, r"HKCU\Software\Classes\Directory"),
        (
            Hkcu,
            DirectoryBackground,
            r"HKCU\Software\Classes\Directory\Background",
        ),
        (Hkcu, Folder, r"HKCU\Software\Classes\Folder"),
        (Hkcu, Drive, r"HKCU\Software\Classes\Drive"),
        (
            Hkcu,
            AllFilesystemObjects,
            r"HKCU\Software\Classes\AllFilesystemObjects",
        ),
    ]
    .into_iter()
    .map(|(hive, scope, base)| ScanRoot {
        hive,
        scope,
        shell_path: format!("{base}\\shell"),
        shell_extensions_path: format!("{base}\\shellex\\ContextMenuHandlers"),
    })
    .collect()
}

#[cfg(windows)]
fn scan_shell_verbs(
    root: &ScanRoot,
    cancellation: &CancellationToken,
) -> Vec<KuduContextMenuEntry> {
    let blocks = query_root(&root.shell_path, cancellation);
    let root_path = normalize_key_path(&root.shell_path);
    let mut verbs = HashMap::<String, ParsedKey>::new();
    let mut commands = HashMap::<String, ParsedKey>::new();
    for block in blocks {
        let Some(relative) =
            strip_prefix_case_insensitive(&block.key_path, &(root_path.clone() + "\\"))
        else {
            continue;
        };
        let parts = relative.split('\\').collect::<Vec<_>>();
        match parts.as_slice() {
            [_name] => {
                verbs.insert(block.key_path.clone(), block);
            }
            [_, child] if child.eq_ignore_ascii_case("command") => {
                commands.insert(parent_key(&block.key_path).to_owned(), block);
            }
            _ => {}
        }
    }
    let mut entries = Vec::new();
    for (key_path, block) in verbs {
        let Some(name) = key_path.rsplit('\\').next().filter(|name| !name.is_empty()) else {
            continue;
        };
        let command = commands
            .get(&key_path)
            .or_else(|| {
                commands
                    .iter()
                    .find(|(path, _)| path.eq_ignore_ascii_case(&key_path))
                    .map(|(_, value)| value)
            })
            .and_then(|key| key.values.get("(Default)"))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let mui_verb = block
            .values
            .get("MUIVerb")
            .map(String::as_str)
            .unwrap_or_default();
        let default_label = block
            .values
            .get("(Default)")
            .map(String::as_str)
            .unwrap_or_default();
        let display_name = strip_mui_resource(mui_verb)
            .or_else(|| (!default_label.trim().is_empty()).then(|| default_label.trim().to_owned()))
            .unwrap_or_else(|| name.to_owned());
        let status = if block
            .values
            .keys()
            .any(|key| key.eq_ignore_ascii_case("LegacyDisable"))
        {
            KuduContextMenuStatus::Disabled
        } else {
            KuduContextMenuStatus::Enabled
        };
        entries.push(KuduContextMenuEntry {
            id: stable_context_menu_id(&key_path, name),
            kind: KuduContextMenuKind::Verb,
            key_path: key_path.clone(),
            name: name.to_owned(),
            display_name,
            scope: root.scope,
            hive: root.hive,
            clsid: None,
            dll_path: None,
            command: command.clone(),
            source: infer_source(command.as_deref(), name),
            status,
            protected: is_protected_verb(name),
            requires_admin: root.hive == KuduContextMenuHive::ClassesRoot,
        });
    }
    entries
}

#[cfg(windows)]
fn scan_shell_handlers(
    root: &ScanRoot,
    clsid_cache: &mut HashMap<String, ClsidInfo>,
    cancellation: &CancellationToken,
) -> Vec<KuduContextMenuEntry> {
    let blocks = query_root(&root.shell_extensions_path, cancellation);
    let root_path = normalize_key_path(&root.shell_extensions_path);
    let prefix = root_path + "\\";
    let mut entries = Vec::new();
    for block in blocks {
        let Some(on_disk_name) = strip_prefix_case_insensitive(&block.key_path, &prefix) else {
            continue;
        };
        if on_disk_name.contains('\\') || on_disk_name.is_empty() {
            continue;
        }
        let disabled = on_disk_name.starts_with('-');
        let logical_name = if disabled {
            &on_disk_name[1..]
        } else {
            on_disk_name
        };
        let clsid = if is_clsid(on_disk_name) {
            extract_clsid(on_disk_name)
        } else {
            block
                .values
                .get("(Default)")
                .and_then(|value| extract_clsid(value))
        };
        let key_path = format!("{}\\{logical_name}", parent_key(&block.key_path));
        let id = stable_context_menu_id(&block.key_path, on_disk_name);
        let info = clsid
            .as_deref()
            .map(|value| resolve_clsid(value, clsid_cache, cancellation))
            .unwrap_or_default();
        let source = infer_source(info.dll_path.as_deref(), logical_name);
        let display_name = info
            .friendly_name
            .as_deref()
            .and_then(strip_mui_resource)
            .unwrap_or_else(|| logical_name.to_owned());
        entries.push(KuduContextMenuEntry {
            id,
            kind: KuduContextMenuKind::Handler,
            key_path,
            name: logical_name.to_owned(),
            display_name,
            scope: root.scope,
            hive: root.hive,
            clsid: clsid.clone(),
            dll_path: info.dll_path,
            command: None,
            source,
            status: if disabled {
                KuduContextMenuStatus::Disabled
            } else {
                KuduContextMenuStatus::Enabled
            },
            protected: clsid.as_deref().is_some_and(is_protected_clsid),
            requires_admin: root.hive == KuduContextMenuHive::ClassesRoot,
        });
    }
    entries
}

#[cfg(windows)]
#[derive(Clone, Default)]
struct ClsidInfo {
    friendly_name: Option<String>,
    dll_path: Option<String>,
}

#[cfg(windows)]
fn resolve_clsid(
    clsid: &str,
    cache: &mut HashMap<String, ClsidInfo>,
    cancellation: &CancellationToken,
) -> ClsidInfo {
    let canonical = canonical_clsid(clsid);
    if let Some(info) = cache.get(&canonical) {
        return info.clone();
    }
    let mut info = ClsidInfo::default();
    let clsid_root = format!(r"HKCR\CLSID\{canonical}");
    let friendly = run_reg_query(
        &["query", &clsid_root, "/ve"],
        cancellation,
        std::time::Duration::from_secs(4),
    )
    .ok()
    .and_then(|output| output.stdout.lines().find_map(parse_default_registry_value));
    let inproc = format!(r"{clsid_root}\InprocServer32");
    let dll = run_reg_query(
        &["query", &inproc, "/ve"],
        cancellation,
        std::time::Duration::from_secs(4),
    )
    .ok()
    .and_then(|output| output.stdout.lines().find_map(parse_default_registry_value))
    .map(|value| value.trim().trim_matches('"').to_owned())
    .filter(|value| !value.is_empty());
    info.friendly_name = friendly;
    info.dll_path = dll;
    cache.insert(canonical, info.clone());
    info
}

#[cfg(windows)]
fn query_root(path: &str, cancellation: &CancellationToken) -> Vec<ParsedKey> {
    run_reg_query(
        &["query", path, "/s"],
        cancellation,
        std::time::Duration::from_secs(15),
    )
    .ok()
    .map(|output| parse_reg_query_blocks(&output.stdout))
    .unwrap_or_default()
}

fn normalize_key_path(raw: &str) -> String {
    if let Some((hive, rest)) = raw.split_once('\\') {
        let canonical = if hive.eq_ignore_ascii_case("HKEY_CLASSES_ROOT") {
            "HKCR"
        } else if hive.eq_ignore_ascii_case("HKEY_CURRENT_USER") {
            "HKCU"
        } else {
            hive
        };
        format!("{canonical}\\{rest}")
    } else {
        raw.to_owned()
    }
}

#[cfg(windows)]
fn parse_reg_query_blocks(stdout: &str) -> Vec<ParsedKey> {
    let mut result = Vec::new();
    let mut current: Option<ParsedKey> = None;
    for line in stdout.replace('\r', "").lines() {
        if line.trim().is_empty() {
            if let Some(key) = current.take() {
                result.push(key);
            }
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if let Some(key) = current.take() {
                result.push(key);
            }
            let header = line.trim();
            if header.to_ascii_uppercase().starts_with("HKEY_") {
                current = Some(ParsedKey {
                    key_path: normalize_key_path(header),
                    values: HashMap::new(),
                });
            }
            continue;
        }
        let Some(key) = current.as_mut() else {
            continue;
        };
        if let Some((name, value)) = parse_registry_value_line(line) {
            key.values.insert(name, value);
        }
    }
    if let Some(key) = current {
        result.push(key);
    }
    result
}

#[cfg(windows)]
fn parse_registry_value_line(line: &str) -> Option<(String, String)> {
    let value_line = line.strip_prefix("    ")?;
    let (name, rest) = value_line.split_once("    ")?;
    let rest = rest.trim_start();
    let (_, data) = rest.split_once("    ")?;
    let value_name = name.trim().to_owned();
    if value_name.is_empty() {
        return None;
    }
    Some((value_name, data.trim().to_owned()))
}

#[cfg(windows)]
fn parse_default_registry_value(line: &str) -> Option<String> {
    let (name, value) = parse_registry_value_line(line)?;
    name.eq_ignore_ascii_case("(Default)").then_some(value)
}

#[cfg(windows)]
fn strip_prefix_case_insensitive<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    value
        .get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &value[prefix.len()..])
}

#[cfg(windows)]
fn parent_key(path: &str) -> &str {
    path.rsplit_once('\\').map_or(path, |(parent, _)| parent)
}

#[cfg(windows)]
fn stable_context_menu_id(key_path: &str, name: &str) -> String {
    // Stable 64-bit FNV-1a ID, used only as a scan-session handle. The upstream SHA-1
    // suffix is not persisted by this migration because entries are re-scanned per session.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in format!("{key_path}|{name}").bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(windows)]
fn strip_mui_resource(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && !value.starts_with('@')).then(|| value.to_owned())
}

#[cfg(windows)]
fn is_protected_verb(name: &str) -> bool {
    const SAFE: &[&str] = &[
        "open",
        "edit",
        "print",
        "printto",
        "runas",
        "opennewwindow",
        "opennewprocess",
        "find",
        "explore",
        "cmd",
        "properties",
        "cut",
        "copy",
        "paste",
        "link",
        "rename",
        "delete",
        "sendto",
        "pintohome",
        "pintotaskbar",
        "unpinfromtaskbar",
        "pintostartscreen",
        "unpinfromstartscreen",
    ];
    SAFE.contains(&name.trim().to_lowercase().as_str())
}

#[cfg(windows)]
fn is_protected_clsid(clsid: &str) -> bool {
    const SAFE: &[&str] = &[
        "{09A47860-11B0-4DA5-AFA5-26D86198A780}",
        "{CB3D0F55-BC2C-4C1A-85ED-23ED75B5106B}",
        "{BB64F8A7-BEE7-4E1A-AB8D-7D8273F7FDB6}",
        "{09799AFB-AD67-11D1-ABCD-00C04FC30936}",
        "{7BA4C740-9E81-11CF-99D3-00AA004AE837}",
        "{A470F8CF-A1E8-4f65-8335-227475AA5C46}",
        "{F81E9010-6EA4-11CE-A7FF-00AA003CA9F6}",
        "{888DCA60-FC0A-11CF-8F0F-00C04FD7D062}",
        "{F39A0DC0-9CC8-11D0-A599-00C04FD64433}",
        "{e82a2d71-5b2f-43a0-97b8-81be15854de8}",
        "{40dd6e20-7c17-11ce-a804-00aa003ca9f6}",
        "{ECCDF543-45CC-11CE-B9BF-0080C87CDBA6}",
        "{00021500-0000-0000-C000-000000000046}",
        "{B41DB860-8EE4-11D2-9906-E49FADC173CA}",
    ];
    let canonical = canonical_clsid(clsid);
    SAFE.iter().any(|value| canonical_clsid(value) == canonical)
}

#[cfg(windows)]
fn canonical_clsid(value: &str) -> String {
    let value = value.trim();
    let value = if value.starts_with('{') {
        value.to_owned()
    } else {
        format!("{{{value}")
    };
    let value = if value.ends_with('}') {
        value
    } else {
        format!("{value}}}")
    };
    value.to_lowercase()
}

#[cfg(windows)]
fn extract_clsid(value: &str) -> Option<String> {
    let start = value.find('{')?;
    let end = value[start..].find('}')? + start;
    let guid = &value[start..=end];
    (guid.len() >= 32
        && guid[1..guid.len() - 1]
            .chars()
            .all(|value| value.is_ascii_hexdigit() || value == '-'))
    .then(|| guid.to_owned())
}

#[cfg(windows)]
fn is_clsid(value: &str) -> bool {
    let value = value
        .strip_prefix('{')
        .and_then(|value| value.strip_suffix('}'));
    value.is_some_and(|guid| {
        guid.len() == 36
            && guid
                .chars()
                .enumerate()
                .all(|(index, character)| match index {
                    8 | 13 | 18 | 23 => character == '-',
                    _ => character.is_ascii_hexdigit(),
                })
    })
}

#[cfg(windows)]
fn infer_source(target: Option<&str>, key_name: &str) -> KuduContextMenuSource {
    let haystack = format!("{}|{key_name}", target.unwrap_or_default()).to_lowercase();
    if haystack.contains("onedrive") {
        KuduContextMenuSource::OneDrive
    } else if haystack.contains("7-zip") || haystack.contains("7zip") {
        KuduContextMenuSource::SevenZip
    } else if haystack.contains("winrar") || haystack.contains("rarext") {
        KuduContextMenuSource::WinRar
    } else if haystack.contains("notepad++") || haystack.contains("nppshell") {
        KuduContextMenuSource::NotepadPlusPlus
    } else if haystack.contains(r"\code\")
        || haystack.contains("code.exe")
        || haystack.contains("code-insiders")
        || haystack.contains("vs code")
    {
        KuduContextMenuSource::VsCode
    } else if haystack.contains("defender")
        || haystack.contains("antimalware")
        || haystack.contains("msmpeng")
    {
        KuduContextMenuSource::Defender
    } else if haystack.contains(r"\git\")
        || haystack.contains("git-bash")
        || haystack.contains("tortoisegit")
    {
        KuduContextMenuSource::Git
    } else if haystack.contains("dropbox") {
        KuduContextMenuSource::Dropbox
    } else if haystack.contains("googledrive") || haystack.contains("googlephotos") {
        KuduContextMenuSource::GoogleDrive
    } else if haystack.contains("powertoys") {
        KuduContextMenuSource::PowerToys
    } else if haystack.contains(r"\system32\")
        || haystack.contains(r"\syswow64\")
        || haystack.contains("microsoft")
        || haystack.contains("windows")
    {
        KuduContextMenuSource::Microsoft
    } else {
        KuduContextMenuSource::Unknown
    }
}

#[cfg(windows)]
struct RegOutput {
    succeeded: bool,
    stdout: String,
    stderr: String,
}

#[cfg(windows)]
fn run_reg_query(
    arguments: &[&str],
    cancellation: &CancellationToken,
    timeout: std::time::Duration,
) -> Result<RegOutput, String> {
    let owned = arguments
        .iter()
        .map(|value| (*value).to_owned())
        .collect::<Vec<_>>();
    run_reg_command(&owned, cancellation, timeout)
}

#[cfg(windows)]
fn run_reg_command(
    arguments: &[String],
    cancellation: &CancellationToken,
    timeout: std::time::Duration,
) -> Result<RegOutput, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;

    if cancellation.is_cancelled() {
        return Err("Operation cancelled".to_owned());
    }
    let system_root = std::env::var("SystemRoot")
        .map_err(|_| "读取 SystemRoot 失败，无法启动 reg.exe。".to_owned())?;
    let command_exe = std::path::Path::new(&system_root)
        .join("System32")
        .join("cmd.exe");
    if !command_exe.is_file() {
        return Err("找不到系统目录中的 cmd.exe。".to_owned());
    }
    let mut command_line = String::from("chcp 65001 >nul && reg.exe");
    let mut environment = Vec::<(String, String)>::new();
    for (index, argument) in arguments.iter().enumerate() {
        let name = format!("__KCM{index}");
        let mut value = argument.replace('"', "\"\"");
        if let Some(trailing) = value
            .chars()
            .rev()
            .take_while(|character| *character == '\\')
            .collect::<String>()
            .chars()
            .next()
        {
            let count = value
                .chars()
                .rev()
                .take_while(|character| *character == trailing)
                .count();
            value.extend(std::iter::repeat(trailing).take(count));
        }
        command_line.push_str(&format!(" \"%{name}%\""));
        environment.push((name, value));
    }
    let mut child = Command::new(command_exe)
        .args(["/d", "/v:off", "/s", "/c", &command_line])
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|error| format!("启动 reg.exe 失败：{error}"))?;
    let stdout = child.stdout.take().expect("stdout was piped");
    let stderr = child.stderr.take().expect("stderr was piped");
    let stdout_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_REG_OUTPUT_BYTES + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let stderr_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr.take(65_537).read_to_end(&mut bytes).map(|_| bytes)
    });
    let started = Instant::now();
    let status = loop {
        if cancellation.is_cancelled() || started.elapsed() >= timeout {
            terminate_reg_process_tree(&mut child);
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(if cancellation.is_cancelled() {
                "Operation cancelled".to_owned()
            } else {
                "reg.exe 操作超时，已终止当前命令。".to_owned()
            });
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(std::time::Duration::from_millis(40)),
            Err(error) => {
                terminate_reg_process_tree(&mut child);
                return Err(format!("读取 reg.exe 状态失败：{error}"));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| "读取 reg.exe 输出线程异常退出。".to_owned())?
        .map_err(|error| format!("读取 reg.exe 输出失败：{error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "读取 reg.exe 错误输出线程异常退出。".to_owned())?
        .map_err(|error| format!("读取 reg.exe 错误输出失败：{error}"))?;
    if stdout.len() as u64 > MAX_REG_OUTPUT_BYTES {
        return Err("reg.exe 输出超过安全长度。".to_owned());
    }
    Ok(RegOutput {
        succeeded: status.success(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

#[cfg(windows)]
fn terminate_reg_process_tree(child: &mut std::process::Child) {
    use std::process::Command;
    let system_root = std::env::var("SystemRoot")
        .ok()
        .map(std::path::PathBuf::from);
    if let Some(root) = system_root {
        let taskkill = root.join("System32").join("taskkill.exe");
        if taskkill.is_file() {
            let pid = child.id().to_string();
            let _ = crate::run_hidden_output(
                Command::new(&taskkill).args(["/T", "/F", "/PID", pid.as_str()]),
                &taskkill,
            );
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(windows, test))]
fn extract_clsid_for_test(value: &str) -> Option<String> {
    extract_clsid(value)
}

#[cfg(test)]
mod tests {
    use super::normalize_key_path;

    #[test]
    fn registry_query_paths_are_normalized_without_changing_user_names() {
        assert_eq!(
            normalize_key_path(r"HKEY_CLASSES_ROOT\Directory\shell\Wi&zTree"),
            r"HKCR\Directory\shell\Wi&zTree"
        );
        assert_eq!(
            normalize_key_path(r"HKEY_CURRENT_USER\Software\Classes\*"),
            r"HKCU\Software\Classes\*"
        );
    }

    #[cfg(windows)]
    #[test]
    fn disabled_state_keeps_legacy_keys_and_removes_reenabled_entries() {
        use super::{
            legacy_disabled_state_key, update_disabled_state, DisabledStateFile,
            KuduContextMenuAction, KuduContextMenuEntry, KuduContextMenuHive, KuduContextMenuKind,
            KuduContextMenuScope, KuduContextMenuSource,
        };
        use app_core::kudu_context_menu::KuduContextMenuStatus;

        assert_eq!(legacy_disabled_state_key("abc", "xyz"), "ff4bb68ace9b4929");
        let legacy_json = r#"{
            "version": 1,
            "entries": {
                "0123456789abcdef": {
                    "keyPath": "HKCR\\Directory\\shell\\Tool",
                    "originalName": "Tool",
                    "disabledAt": "2026-10-23T01:02:03.004Z",
                    "kind": "verb"
                }
            }
        }"#;
        let mut state = serde_json::from_str::<DisabledStateFile>(legacy_json)
            .expect("legacy disabled-state file remains readable");
        let entry = KuduContextMenuEntry {
            id: "session-only".to_owned(),
            kind: KuduContextMenuKind::Verb,
            key_path: r"HKCR\Directory\shell\Tool".to_owned(),
            name: "Tool".to_owned(),
            display_name: "Tool".to_owned(),
            scope: KuduContextMenuScope::Directory,
            hive: KuduContextMenuHive::ClassesRoot,
            clsid: None,
            dll_path: None,
            command: None,
            source: KuduContextMenuSource::Unknown,
            status: KuduContextMenuStatus::Disabled,
            protected: false,
            requires_admin: false,
        };

        update_disabled_state(&mut state, &entry, KuduContextMenuAction::Enable);
        assert!(state.entries.is_empty());
        update_disabled_state(&mut state, &entry, KuduContextMenuAction::Disable);
        assert!(state
            .entries
            .contains_key(&legacy_disabled_state_key(&entry.key_path, &entry.name)));
        let round_trip = serde_json::from_slice::<DisabledStateFile>(
            &serde_json::to_vec(&state).expect("serialize disabled state"),
        )
        .expect("deserialize disabled state");
        assert_eq!(round_trip, state);
    }

    #[cfg(windows)]
    #[test]
    fn registry_query_parser_keeps_key_names_values_and_default_commands() {
        use super::{parse_default_registry_value, parse_reg_query_blocks};
        let output = "HKEY_CLASSES_ROOT\\*\\shell\\Tool\r\n    MUIVerb    REG_SZ    Tool menu\r\n\r\nHKEY_CLASSES_ROOT\\*\\shell\\Tool\\command\r\n    (Default)    REG_SZ    \"C:\\Program Files\\Tool\\tool.exe\" \"%1\"\r\n";
        let blocks = parse_reg_query_blocks(output);
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[0].values.get("MUIVerb").map(String::as_str),
            Some("Tool menu")
        );
        assert_eq!(
            parse_default_registry_value("    (Default)    REG_SZ    \"C:\\tool.exe\""),
            Some("\"C:\\tool.exe\"".to_owned())
        );
    }

    #[cfg(windows)]
    #[test]
    fn backup_pruning_groups_only_context_menu_runs() {
        use super::{context_menu_backup_run_timestamp, valid_backup_timestamp};
        assert!(valid_backup_timestamp("2026-10-23T01-02-03-004Z"));
        assert_eq!(
            context_menu_backup_run_timestamp(
                "registry-backup-context-menu-Directory-shell-2026-10-23T01-02-03-004Z.reg"
            ),
            Some("2026-10-23T01-02-03-004Z".to_owned())
        );
        assert_eq!(
            context_menu_backup_run_timestamp("registry-backup-other-2026-10-23T01-02-03-004Z.reg"),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn known_windows_clsid_is_detected_and_guid_extraction_rejects_non_guid_text() {
        use super::{extract_clsid_for_test, is_protected_clsid};
        assert!(is_protected_clsid("09a47860-11b0-4da5-afa5-26d86198a780"));
        assert_eq!(
            extract_clsid_for_test("{09799AFB-AD67-11D1-ABCD-00C04FC30936}"),
            Some("{09799AFB-AD67-11D1-ABCD-00C04FC30936}".to_owned())
        );
        assert_eq!(extract_clsid_for_test("not a clsid"), None);
    }
}
