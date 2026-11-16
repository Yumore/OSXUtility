use app_core::c_cleaner_uninstall::{
    classify_uninstall_entry, SoftwareUninstallEntry, UninstallRiskKind,
    RISKY_UNINSTALL_CONFIRMATION,
};
use app_core::error::AppError;
use app_core::scheduled_cleanup_preset::LegacyScheduledUninstallApplication;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ScheduledStandardUninstallSummary {
    pub succeeded: usize,
    pub failed: usize,
    pub skipped: usize,
    pub residue: usize,
    pub cancelled: bool,
    pub details: Vec<String>,
    pub completed_entries: Vec<SoftwareUninstallEntry>,
    pub leftover_scan_entries: Vec<SoftwareUninstallEntry>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsScheduledStandardUninstaller;

impl WindowsScheduledStandardUninstaller {
    pub fn run(
        &self,
        applications: &[LegacyScheduledUninstallApplication],
        prefer_silent: bool,
        timeout_seconds: Option<u64>,
    ) -> Result<ScheduledStandardUninstallSummary, AppError> {
        #[cfg(windows)]
        {
            let mut summary = ScheduledStandardUninstallSummary::default();
            let timeout_seconds = timeout_seconds.unwrap_or(1200).clamp(30, 14_400);
            for application in applications {
                match uninstall_one(
                    application,
                    prefer_silent,
                    timeout_seconds,
                    false,
                    None,
                    None,
                ) {
                    Ok(UninstallOutcome::Succeeded(message)) => {
                        summary.succeeded += 1;
                        summary.details.push(message);
                    }
                    Ok(UninstallOutcome::Skipped(message)) => {
                        summary.skipped += 1;
                        summary.details.push(message);
                    }
                    Ok(UninstallOutcome::Residue(message)) => {
                        summary.failed += 1;
                        summary.details.push(message);
                    }
                    Ok(UninstallOutcome::Cancelled(message)) => {
                        summary.cancelled = true;
                        summary.details.push(message);
                        break;
                    }
                    Err(error) => {
                        summary.failed += 1;
                        summary
                            .details
                            .push(format!("{}：失败：{}", application.name, error));
                    }
                }
            }
            Ok(summary)
        }
        #[cfg(not(windows))]
        {
            let _ = (applications, prefer_silent, timeout_seconds);
            Err(AppError::new("定时标准应用卸载仅支持 Windows。"))
        }
    }

    pub fn run_interactive(
        &self,
        applications: &[SoftwareUninstallEntry],
        prefer_silent: bool,
        timeout_seconds: u64,
        risk_confirmation: &str,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<ScheduledStandardUninstallSummary, AppError> {
        validate_risk_confirmation(applications, risk_confirmation)?;
        #[cfg(windows)]
        {
            let mut summary = ScheduledStandardUninstallSummary::default();
            let timeout_seconds = timeout_seconds.clamp(30, 14_400);
            for application in applications {
                if cancellation.is_cancelled() {
                    summary.cancelled = true;
                    summary
                        .details
                        .push("标准卸载已取消；尚未开始的项目已跳过。".to_owned());
                    break;
                }
                if application.uninstall_command.trim().is_empty()
                    && application.quiet_uninstall_command.trim().is_empty()
                {
                    summary.skipped += 1;
                    summary
                        .details
                        .push(format!("{}：没有卸载命令，已跳过。", application.name));
                    summary.leftover_scan_entries.push(application.clone());
                    continue;
                }
                let request = LegacyScheduledUninstallApplication {
                    name: application.name.clone(),
                    registry_path: application.registry_path.clone(),
                };
                match uninstall_one(
                    &request,
                    prefer_silent,
                    timeout_seconds,
                    is_risky_confirmation_for_entry(application, risk_confirmation),
                    Some(application),
                    Some(cancellation),
                ) {
                    Ok(UninstallOutcome::Succeeded(message)) => {
                        summary.succeeded += 1;
                        summary.details.push(message);
                        summary.completed_entries.push(application.clone());
                        summary.leftover_scan_entries.push(application.clone());
                    }
                    Ok(UninstallOutcome::Skipped(message)) => {
                        summary.skipped += 1;
                        summary.details.push(message);
                    }
                    Ok(UninstallOutcome::Residue(message)) => {
                        summary.residue += 1;
                        summary.details.push(message);
                        summary.completed_entries.push(application.clone());
                        summary.leftover_scan_entries.push(application.clone());
                    }
                    Ok(UninstallOutcome::Cancelled(message)) => {
                        summary.cancelled = true;
                        summary.details.push(message);
                        summary.leftover_scan_entries.push(application.clone());
                        break;
                    }
                    Err(error) => {
                        summary.failed += 1;
                        summary
                            .details
                            .push(format!("{}：失败：{}", application.name, error));
                        summary.leftover_scan_entries.push(application.clone());
                    }
                }
            }
            Ok(summary)
        }
        #[cfg(not(windows))]
        {
            let _ = (applications, prefer_silent, timeout_seconds, cancellation);
            Err(AppError::new("C Cleaner Plus 标准卸载仅支持 Windows。"))
        }
    }
}

fn validate_risk_confirmation(
    applications: &[SoftwareUninstallEntry],
    risk_confirmation: &str,
) -> Result<(), AppError> {
    if applications
        .iter()
        .any(|application| application.risk_kind != UninstallRiskKind::None)
        && risk_confirmation != RISKY_UNINSTALL_CONFIRMATION
    {
        return Err(AppError::new(
            "卸载选择包含系统、关键或依赖组件；风险确认短语不匹配。",
        ));
    }
    Ok(())
}

fn is_risky_confirmation_for_entry(
    application: &SoftwareUninstallEntry,
    risk_confirmation: &str,
) -> bool {
    application.risk_kind != UninstallRiskKind::None
        && risk_confirmation == RISKY_UNINSTALL_CONFIRMATION
}

fn revalidated_uninstall_risk_error(
    expected_risk: UninstallRiskKind,
    current_risk: UninstallRiskKind,
    risk_confirmed: bool,
) -> Option<&'static str> {
    if current_risk == UninstallRiskKind::Critical {
        Some("当前识别为关键系统、磁盘或加密组件，已禁止卸载。")
    } else if current_risk != UninstallRiskKind::None && expected_risk == UninstallRiskKind::None {
        Some("当前风险高于扫描时记录，已跳过，请重新扫描并确认风险。")
    } else if expected_risk != UninstallRiskKind::None && !risk_confirmed {
        Some("缺少高风险卸载确认，已跳过。")
    } else {
        None
    }
}

#[derive(Debug, Eq, PartialEq)]
enum UninstallOutcome {
    Succeeded(String),
    Skipped(String),
    Residue(String),
    Cancelled(String),
}

#[cfg(windows)]
#[derive(Debug)]
struct CurrentUninstallEntry {
    name: String,
    version: String,
    publisher: String,
    install_location: String,
    uninstall_command: String,
    quiet_uninstall_command: String,
}

#[cfg(windows)]
fn uninstall_one(
    application: &LegacyScheduledUninstallApplication,
    prefer_silent: bool,
    timeout_seconds: u64,
    risk_confirmed: bool,
    expected: Option<&SoftwareUninstallEntry>,
    cancellation: Option<&app_core::cancellation::CancellationToken>,
) -> Result<UninstallOutcome, AppError> {
    use std::process::Command;

    let Some(entry) = read_uninstall_entry(&application.registry_path)? else {
        return Ok(UninstallOutcome::Skipped(format!(
            "{}：当前已不在卸载列表中，跳过。",
            application.name
        )));
    };
    if !application.name.eq_ignore_ascii_case(&entry.name) {
        return Ok(UninstallOutcome::Skipped(format!(
            "{}：卸载项名称已变为“{}”，跳过以避免误卸载。",
            application.name, entry.name
        )));
    }
    if let Some(expected) = expected {
        if !entry.version.eq_ignore_ascii_case(&expected.version)
            || !entry.publisher.eq_ignore_ascii_case(&expected.publisher)
            || !entry
                .install_location
                .eq_ignore_ascii_case(&expected.install_location)
            || entry.uninstall_command != expected.uninstall_command
            || entry.quiet_uninstall_command != expected.quiet_uninstall_command
        {
            return Ok(UninstallOutcome::Skipped(format!(
                "{}：卸载命令或发布者在扫描后发生变化，请重新扫描确认。",
                entry.name
            )));
        }
        let current_system_root =
            std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        let current_risk = classify_uninstall_entry(
            &entry.name,
            &entry.publisher,
            &entry.install_location,
            &application.registry_path,
            &current_system_root,
        )
        .1;
        if let Some(reason) =
            revalidated_uninstall_risk_error(expected.risk_kind, current_risk, risk_confirmed)
        {
            return Ok(UninstallOutcome::Skipped(format!(
                "{}：{reason}",
                entry.name,
            )));
        }
    }
    if !risk_confirmed
        && is_protected_uninstall_entry(
            &entry.name,
            &entry.publisher,
            &entry.install_location,
            &application.registry_path,
        )
    {
        return Ok(UninstallOutcome::Skipped(format!(
            "{}：属于受保护的 Windows、驱动或磁盘加密组件，跳过。",
            entry.name
        )));
    }
    let command_text = choose_uninstall_command(
        &entry.uninstall_command,
        &entry.quiet_uninstall_command,
        prefer_silent,
    )
    .ok_or_else(|| AppError::new("卸载注册表项没有可用卸载命令。"))?;
    let (executable, arguments) = parse_windows_command_line(&command_text)?;
    if is_blocked_command_host(&executable) {
        return Err(AppError::new(
            "卸载命令使用脚本或系统命令解释器，Rust 定时卸载拒绝执行。",
        ));
    }
    let executable = resolve_uninstaller_executable(&executable)?;
    let mut child = Command::new(&executable)
        .args(&arguments)
        .spawn()
        .map_err(|error| AppError::new(format!("启动卸载程序失败：{error}")))?;
    let start = std::time::Instant::now();
    let status = loop {
        if cancellation.is_some_and(|token| token.is_cancelled()) {
            terminate_uninstaller_process_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Ok(UninstallOutcome::Cancelled(format!(
                "{}：收到取消请求，已终止当前卸载进程树。",
                entry.name
            )));
        }
        if let Some(status) = child
            .try_wait()
            .map_err(|error| AppError::new(format!("检查卸载程序状态失败：{error}")))?
        {
            break status;
        }
        if start.elapsed() >= std::time::Duration::from_secs(timeout_seconds) {
            terminate_uninstaller_process_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::new(format!(
                "卸载程序运行超过 {timeout_seconds} 秒，已请求终止进程树。"
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    };
    let code = status.code().unwrap_or(-1);
    if !matches!(code, 0 | 3010 | 1641) {
        return Err(AppError::new(format!("卸载程序返回异常退出码 {code}。")));
    }
    let remains = read_uninstall_entry(&application.registry_path)?.is_some()
        || (!entry.install_location.trim().is_empty()
            && std::path::Path::new(&entry.install_location).exists());
    if remains {
        if expected.is_some() {
            return Ok(UninstallOutcome::Residue(format!(
                "{}：卸载程序正常退出，但卸载注册表项或安装目录仍存在；请运行残留扫描复核。",
                entry.name
            )));
        }
        return Err(AppError::new(
            "卸载程序退出成功，但安装目录或注册表记录仍存在，无法确认卸载完成。",
        ));
    }
    let reboot = if matches!(code, 3010 | 1641) {
        "系统需要重启以完成卸载。"
    } else {
        ""
    };
    Ok(UninstallOutcome::Succeeded(format!(
        "{}：{} 已卸载，注册表记录与安装目录检查未发现残留。 {}",
        entry.name,
        if prefer_silent { "静默" } else { "标准" },
        reboot
    )))
}

#[cfg(windows)]
fn resolve_uninstaller_executable(executable: &str) -> Result<std::path::PathBuf, AppError> {
    let path = std::path::PathBuf::from(executable);
    if path.is_absolute() {
        return Ok(path);
    }
    let basename = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(executable);
    if !basename.eq_ignore_ascii_case("msiexec.exe") {
        return Err(AppError::new(
            "卸载命令未提供绝对程序路径，已拒绝通过 PATH 搜索执行。",
        ));
    }
    let system_root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    Ok(system_root.join("System32").join("msiexec.exe"))
}

#[cfg(windows)]
fn read_uninstall_entry(registry_path: &str) -> Result<Option<CurrentUninstallEntry>, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let Some((hive_name, key_path)) = validate_uninstall_registry_path(registry_path) else {
        return Err(AppError::new("旧版卸载目标不在受支持的卸载注册表根目录。"));
    };
    let hive: HKEY = match hive_name {
        "HKLM" => HKEY_LOCAL_MACHINE,
        "HKCU" => HKEY_CURRENT_USER,
        _ => return Err(AppError::new("卸载注册表配置中的 Hive 无效。")),
    };
    let wide = to_wide(&key_path);
    let mut handle = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR::from_raw(wide.as_ptr()),
            0,
            KEY_READ,
            &mut handle,
        )
    };
    if status.0 != 0 {
        if status.0 == 2 || status.0 == 3 {
            return Ok(None);
        }
        return Err(AppError::new(format!(
            "读取卸载注册表项失败（Windows 错误 {}）。",
            status.0
        )));
    }
    let key = RegistryKey(handle);
    let name = read_registry_string(key.0, "DisplayName")?.unwrap_or_default();
    if name.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(CurrentUninstallEntry {
        name,
        version: read_registry_string(key.0, "DisplayVersion")?.unwrap_or_default(),
        publisher: read_registry_string(key.0, "Publisher")?.unwrap_or_default(),
        install_location: read_registry_string(key.0, "InstallLocation")?.unwrap_or_default(),
        uninstall_command: read_registry_string(key.0, "UninstallString")?.unwrap_or_default(),
        quiet_uninstall_command: read_registry_string(key.0, "QuietUninstallString")?
            .unwrap_or_default(),
    }))
}

#[cfg(windows)]
struct RegistryKey(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(windows)]
fn read_registry_string(
    key: windows::Win32::System::Registry::HKEY,
    value_name: &str,
) -> Result<Option<String>, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegQueryValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let value_name = to_wide(value_name);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut byte_count = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取卸载注册表值长度失败（Windows 错误 {}）。",
            status.0
        )));
    }
    if !matches!(value_type.0, value if value == REG_SZ.0 || value == REG_EXPAND_SZ.0)
        || byte_count == 0
        || byte_count > 1024 * 1024
    {
        return Ok(None);
    }
    let mut bytes = vec![0u8; byte_count as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取卸载注册表值失败（Windows 错误 {}）。",
            status.0
        )));
    }
    bytes.truncate(byte_count as usize);
    let units = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .take_while(|unit| *unit != 0)
        .collect::<Vec<_>>();
    let value = String::from_utf16_lossy(&units).trim().to_owned();
    if value_type.0 == REG_EXPAND_SZ.0 {
        expand_windows_environment_variables(&value)
            .map(Some)
            .ok_or_else(|| AppError::new("展开卸载程序环境变量失败。"))
    } else {
        Ok(Some(value))
    }
}

#[cfg(windows)]
fn expand_windows_environment_variables(value: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;

    let source = std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let source = PCWSTR::from_raw(source.as_ptr());
    let length = unsafe { ExpandEnvironmentStringsW(source, None) } as usize;
    if length == 0 || length > 32_768 {
        return None;
    }
    let mut expanded = vec![0u16; length];
    let written = unsafe { ExpandEnvironmentStringsW(source, Some(&mut expanded)) } as usize;
    if written == 0 || written > expanded.len() {
        return None;
    }
    expanded.truncate(written.saturating_sub(1));
    Some(String::from_utf16_lossy(&expanded))
}

pub(crate) fn validate_uninstall_registry_path(value: &str) -> Option<(&'static str, String)> {
    let (hive, path) = value.split_once('\\')?;
    let hive = if hive.eq_ignore_ascii_case("HKLM") {
        "HKLM"
    } else if hive.eq_ignore_ascii_case("HKCU") {
        "HKCU"
    } else {
        return None;
    };
    let allowed_roots = if hive == "HKLM" {
        [
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\",
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\",
        ]
    } else {
        [
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\",
            "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\",
        ]
    };
    let matched_root = allowed_roots.iter().find(|root| {
        path.get(..root.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(root))
    })?;
    let child = path.get(matched_root.len()..)?;
    if child.is_empty()
        || child.contains(['\\', '/', ':'])
        || child == "."
        || child == ".."
        || child.chars().any(char::is_control)
        || child.len() > 256
    {
        return None;
    }
    Some((hive, path.to_owned()))
}

fn choose_uninstall_command(
    standard_command: &str,
    quiet_command: &str,
    prefer_silent: bool,
) -> Option<String> {
    if prefer_silent && !quiet_command.trim().is_empty() {
        return Some(quiet_command.trim().to_owned());
    }
    let command = standard_command.trim();
    if command.is_empty() {
        return None;
    }
    if !prefer_silent {
        return Some(command.to_owned());
    }
    let mut parts = split_windows_command_line_for_test(command)?;
    if parts.is_empty() {
        return None;
    }
    let executable = parts.remove(0);
    let mut arguments = parts;
    let name = std::path::Path::new(&executable)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(&executable)
        .to_ascii_lowercase();
    let all_arguments = arguments.join(" ").to_ascii_lowercase();
    let all_command = format!("{executable} {all_arguments}").to_ascii_lowercase();
    if all_command.contains("msiexec") {
        for argument in &mut arguments {
            let lower_argument = argument.to_ascii_lowercase();
            if lower_argument == "/i" || lower_argument == "/package" {
                *argument = "/x".to_owned();
                break;
            } else if lower_argument.starts_with("/i{") {
                *argument = format!("/x{}", &argument[2..]);
                break;
            } else if lower_argument.starts_with("/package{") {
                *argument = format!("/x{}", &argument[8..]);
                break;
            }
        }
        if !arguments.iter().any(|argument| {
            matches!(
                argument.to_ascii_lowercase().as_str(),
                "/q" | "/qn" | "/qr" | "/qb" | "/quiet"
            )
        }) {
            arguments.extend(["/qn".to_owned(), "/norestart".to_owned()]);
        }
    } else if name.starts_with("unins") {
        if !all_arguments.contains("/verysilent") {
            arguments.extend([
                "/VERYSILENT".to_owned(),
                "/SUPPRESSMSGBOXES".to_owned(),
                "/NORESTART".to_owned(),
            ]);
        }
    } else if name.contains("nsis") || name.contains("uninstall") || name.contains("uninst") {
        if !all_arguments
            .split_whitespace()
            .any(|arg| arg.eq_ignore_ascii_case("/s"))
        {
            arguments.push("/S".to_owned());
        }
    } else if name.contains("setup.exe")
        || all_command.contains("installshield")
        || all_command.contains("isscript")
    {
        if !all_arguments
            .split_whitespace()
            .any(|arg| arg.eq_ignore_ascii_case("/s"))
        {
            arguments.push("/s".to_owned());
        }
    } else if name.contains("update.exe") && all_arguments.contains("--uninstall") {
        if !all_arguments.contains("--silent") && !all_arguments.contains("/silent") {
            arguments.push("--silent".to_owned());
        }
    } else if (name.contains("bundle")
        || all_command.contains("burn")
        || all_command.contains("wix"))
        && !all_arguments.contains("/quiet")
    {
        arguments.extend(["/quiet".to_owned(), "/norestart".to_owned()]);
    }
    Some(serialize_windows_command_line(&executable, &arguments))
}

fn is_blocked_command_host(executable: &str) -> bool {
    let name = std::path::Path::new(executable)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(executable)
        .to_ascii_lowercase();
    [
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "wscript.exe",
        "cscript.exe",
        "mshta.exe",
        "rundll32.exe",
        "regsvr32.exe",
    ]
    .contains(&name.as_str())
}

fn is_protected_uninstall_entry(
    name: &str,
    publisher: &str,
    location: &str,
    registry: &str,
) -> bool {
    let blob = format!("{name} {publisher} {location} {registry}").to_ascii_lowercase();
    const BLOCKED: &[&str] = &[
        "bitlocker",
        "manage-bde",
        "fvevol",
        "fvenotify",
        "fveapi",
        "trusted platform module",
        "trustedplatformmodule",
        "tpm",
        "device encryption",
        "disk encryption",
    ];
    const SYSTEM: &[&str] = &[
        "microsoft windows",
        "windows update",
        "update for microsoft windows",
        "security update",
        "hotfix",
        "service pack",
        "windows driver package",
        "驱动程序",
        "驱动包",
        "chipset",
        "firmware",
        "bios",
        "uefi",
        "management engine",
        "serial io",
        "rapid storage",
        "bluetooth driver",
        "wireless lan driver",
        "audio driver",
        "display driver",
        "graphics driver",
    ];
    if BLOCKED.iter().any(|keyword| blob.contains(keyword))
        || SYSTEM.iter().any(|keyword| blob.contains(keyword))
    {
        return true;
    }
    let normalized_location = location.replace('/', "\\").to_ascii_lowercase();
    let windows_root = std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".to_owned())
        .replace('/', "\\")
        .to_ascii_lowercase();
    normalized_location.starts_with(&windows_root)
        || name
            .to_ascii_lowercase()
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|part| {
                part.len() >= 4
                    && part.starts_with("kb")
                    && part[2..].chars().all(|ch| ch.is_ascii_digit())
            })
}

#[cfg(windows)]
fn parse_windows_command_line(command: &str) -> Result<(String, Vec<String>), AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Memory::LocalFree;
    use windows::Win32::UI::Shell::CommandLineToArgvW;

    let expanded_command = expand_windows_environment_variables(command)
        .ok_or_else(|| AppError::new("展开卸载命令环境变量失败。"))?;
    let command = std::ffi::OsStr::new(&expanded_command)
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut count = 0i32;
    let argv = unsafe { CommandLineToArgvW(PCWSTR::from_raw(command.as_ptr()), &mut count) };
    if argv.is_null() || count <= 0 {
        return Err(AppError::new("无法解析注册表中的卸载命令行。"));
    }
    let values = unsafe { std::slice::from_raw_parts(argv, count as usize) };
    let arguments = values
        .iter()
        .map(|value| {
            let pointer = value.0;
            if pointer.is_null() {
                return String::new();
            }
            let mut length = 0usize;
            while unsafe { *pointer.add(length) } != 0 {
                length += 1;
            }
            let wide = unsafe { std::slice::from_raw_parts(pointer, length) };
            String::from_utf16_lossy(wide)
        })
        .collect::<Vec<_>>();
    unsafe {
        let _ = LocalFree(windows::Win32::Foundation::HLOCAL(argv as isize));
    }
    let mut arguments = arguments;
    if arguments.is_empty() {
        return Err(AppError::new("注册表中的卸载命令行为空。"));
    }
    let executable = arguments.remove(0);
    Ok((executable, arguments))
}

#[cfg(windows)]
fn terminate_uninstaller_process_tree(process_id: u32) {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return;
    }
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]))
        .join("taskkill.exe");
    let _ = crate::run_hidden_output(
        std::process::Command::new(&path).args(["/PID", &process_id.to_string(), "/T", "/F"]),
        &path,
    );
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

fn split_windows_command_line_for_test(command: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    let mut characters = command.chars().peekable();
    while characters.peek().is_some() {
        while characters
            .peek()
            .is_some_and(|character| character.is_whitespace())
        {
            characters.next();
        }
        if characters.peek().is_none() {
            break;
        }
        let mut argument = String::new();
        let mut quoted = false;
        while let Some(character) = characters.peek().copied() {
            if character.is_whitespace() && !quoted {
                break;
            }
            if character == '\\' {
                let mut slash_count = 0usize;
                while characters.peek() == Some(&'\\') {
                    characters.next();
                    slash_count += 1;
                }
                if characters.peek() == Some(&'"') {
                    characters.next();
                    argument.push_str(&"\\".repeat(slash_count / 2));
                    if slash_count % 2 == 1 {
                        argument.push('"');
                    } else if quoted && characters.peek() == Some(&'"') {
                        characters.next();
                        argument.push('"');
                    } else {
                        quoted = !quoted;
                    }
                } else {
                    argument.push_str(&"\\".repeat(slash_count));
                }
                continue;
            }
            if character == '"' {
                characters.next();
                if quoted && characters.peek() == Some(&'"') {
                    characters.next();
                    argument.push('"');
                } else {
                    quoted = !quoted;
                }
                continue;
            }
            argument.push(character);
            characters.next();
        }
        if quoted {
            return None;
        }
        parts.push(argument);
    }
    (!parts.is_empty()).then_some(parts)
}

fn serialize_windows_command_line(executable: &str, arguments: &[String]) -> String {
    std::iter::once(executable)
        .chain(arguments.iter().map(String::as_str))
        .map(quote_windows_argument)
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_windows_argument(argument: &str) -> String {
    let mut quoted = String::from("\"");
    let mut backslashes = 0usize;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                quoted.push(character);
            }
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::resolve_uninstaller_executable;
    use super::{
        choose_uninstall_command, is_blocked_command_host, is_protected_uninstall_entry,
        is_risky_confirmation_for_entry, revalidated_uninstall_risk_error,
        serialize_windows_command_line, validate_risk_confirmation,
        validate_uninstall_registry_path, SoftwareUninstallEntry, UninstallRiskKind,
        RISKY_UNINSTALL_CONFIRMATION,
    };

    #[test]
    fn uninstall_registry_targets_are_limited_to_single_uninstall_subkeys() {
        assert!(validate_uninstall_registry_path(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Example"
        )
        .is_some());
        assert!(validate_uninstall_registry_path(
            r"HKCU\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Example"
        )
        .is_some());
        assert!(validate_uninstall_registry_path(
            r"HKLM\SYSTEM\CurrentControlSet\Services\Example"
        )
        .is_none());
        assert!(validate_uninstall_registry_path(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\..\Services\Example"
        )
        .is_none());
    }

    #[test]
    fn risky_uninstall_requires_the_exact_confirmation_phrase() {
        let entry = SoftwareUninstallEntry {
            name: "System Driver".to_owned(),
            version: String::new(),
            install_date: String::new(),
            publisher: "Vendor".to_owned(),
            estimated_size_bytes: None,
            system_component: false,
            windows_installer: false,
            direct_install_location: String::new(),
            install_location: String::new(),
            uninstall_command: "driver-uninstall.exe".to_owned(),
            quiet_uninstall_command: String::new(),
            icon_path: String::new(),
            registry_path: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Example"
                .to_owned(),
            last_used_ms: None,
            category: "系统".to_owned(),
            risk_kind: UninstallRiskKind::System,
            risk_reason: "系统驱动".to_owned(),
        };
        assert!(validate_risk_confirmation(std::slice::from_ref(&entry), "").is_err());
        assert!(validate_risk_confirmation(&[entry], RISKY_UNINSTALL_CONFIRMATION).is_ok());
    }

    #[test]
    fn risk_confirmation_does_not_disable_protection_for_regular_applications() {
        let regular = SoftwareUninstallEntry {
            name: "Photo Editor".to_owned(),
            version: String::new(),
            install_date: String::new(),
            publisher: "Example".to_owned(),
            estimated_size_bytes: None,
            system_component: false,
            windows_installer: false,
            direct_install_location: String::new(),
            install_location: String::new(),
            uninstall_command: "uninstall.exe".to_owned(),
            quiet_uninstall_command: String::new(),
            icon_path: String::new(),
            registry_path: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Example"
                .to_owned(),
            last_used_ms: None,
            category: "用户".to_owned(),
            risk_kind: UninstallRiskKind::None,
            risk_reason: String::new(),
        };
        assert!(!is_risky_confirmation_for_entry(
            &regular,
            RISKY_UNINSTALL_CONFIRMATION
        ));
    }

    #[test]
    fn revalidated_critical_risk_is_blocked_even_with_a_previous_phrase() {
        assert!(revalidated_uninstall_risk_error(
            UninstallRiskKind::System,
            UninstallRiskKind::Critical,
            true,
        )
        .is_some());
        assert!(revalidated_uninstall_risk_error(
            UninstallRiskKind::Impact,
            UninstallRiskKind::Critical,
            true,
        )
        .is_some());
        assert!(revalidated_uninstall_risk_error(
            UninstallRiskKind::None,
            UninstallRiskKind::Impact,
            false,
        )
        .is_some());
        assert!(revalidated_uninstall_risk_error(
            UninstallRiskKind::None,
            UninstallRiskKind::None,
            false,
        )
        .is_none());
    }

    #[cfg(windows)]
    #[test]
    fn missing_uninstaller_is_skipped_but_remains_available_for_residue_scan() {
        let application = SoftwareUninstallEntry {
            name: "Example App".to_owned(),
            version: String::new(),
            install_date: String::new(),
            publisher: "Example Corp".to_owned(),
            estimated_size_bytes: None,
            system_component: false,
            windows_installer: false,
            direct_install_location: r"C:\Apps\Example".to_owned(),
            install_location: r"C:\Apps\Example".to_owned(),
            uninstall_command: String::new(),
            quiet_uninstall_command: String::new(),
            icon_path: String::new(),
            registry_path: r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Example"
                .to_owned(),
            last_used_ms: None,
            category: "用户".to_owned(),
            risk_kind: UninstallRiskKind::None,
            risk_reason: String::new(),
        };
        let result = super::WindowsScheduledStandardUninstaller.run_interactive(
            std::slice::from_ref(&application),
            false,
            60,
            "",
            &app_core::cancellation::CancellationToken::default(),
        );
        let summary = result.unwrap();
        assert_eq!(summary.skipped, 1);
        assert!(summary.completed_entries.is_empty());
        assert_eq!(summary.leftover_scan_entries, vec![application]);
    }

    #[test]
    fn scheduled_uninstall_blocks_shell_hosts_and_protected_system_products() {
        assert!(is_blocked_command_host(
            r"C:\Windows\System32\powershell.exe"
        ));
        assert!(!is_blocked_command_host(
            r"C:\Program Files\Example\uninstall.exe"
        ));
        assert!(is_protected_uninstall_entry(
            "Windows Security Update KB5000000",
            "Microsoft Windows",
            r"C:\Windows\Installer",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\KB5000000"
        ));
        assert!(!is_protected_uninstall_entry(
            "Example Writer",
            "Example Corp",
            r"C:\Program Files\Example Writer",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{EXAMPLE}"
        ));
    }

    #[test]
    fn silent_uninstall_command_rewrites_msi_and_appends_known_vendor_switches() {
        assert_eq!(
            choose_uninstall_command(r#""C:\Windows\System32\msiexec.exe" /I {ABC}"#, "", true)
                .as_deref(),
            Some(r#""C:\Windows\System32\msiexec.exe" "/x" "{ABC}" "/qn" "/norestart""#)
        );
        assert_eq!(
            choose_uninstall_command(
                r#""C:\Program Files\Example\unins000.exe" /LOG="C:\Temp\uninstall log.txt""#,
                "",
                true
            )
            .as_deref(),
            Some(
                r#""C:\Program Files\Example\unins000.exe" "/LOG=C:\Temp\uninstall log.txt" "/VERYSILENT" "/SUPPRESSMSGBOXES" "/NORESTART""#
            )
        );
        assert_eq!(
            choose_uninstall_command("normal-uninstall.exe /quiet", "quiet.exe /silent", true)
                .as_deref(),
            Some("quiet.exe /silent")
        );
    }

    #[test]
    fn silent_uninstall_command_does_not_duplicate_existing_vendor_switches() {
        assert_eq!(
            choose_uninstall_command(r#"C:\Apps\unins000.exe /VERYSILENT"#, "", true).as_deref(),
            Some(r#""C:\Apps\unins000.exe" "/VERYSILENT""#)
        );
        assert_eq!(
            choose_uninstall_command(r#"C:\Apps\example-uninstaller.exe /S"#, "", true).as_deref(),
            Some(r#""C:\Apps\example-uninstaller.exe" "/S""#)
        );
        assert_eq!(
            choose_uninstall_command(r#"C:\Apps\setup.exe /s"#, "", true).as_deref(),
            Some(r#""C:\Apps\setup.exe" "/s""#)
        );
        assert_eq!(
            choose_uninstall_command(r#"C:\Apps\Update.exe --uninstall --silent"#, "", true)
                .as_deref(),
            Some(r#""C:\Apps\Update.exe" "--uninstall" "--silent""#)
        );
        assert_eq!(
            choose_uninstall_command(r#"C:\Apps\bundle.exe /quiet"#, "", true).as_deref(),
            Some(r#""C:\Apps\bundle.exe" "/quiet""#)
        );
        assert_eq!(
            choose_uninstall_command(r#"C:\Apps\my-update.exe --uninstall"#, "", true).as_deref(),
            Some(r#""C:\Apps\my-update.exe" "--uninstall" "--silent""#)
        );
    }

    #[test]
    fn silent_msi_command_preserves_existing_quiet_levels() {
        assert_eq!(
            choose_uninstall_command(r#"C:\Windows\System32\msiexec.exe /I {ABC} /qr"#, "", true)
                .as_deref(),
            Some(r#""C:\Windows\System32\msiexec.exe" "/x" "{ABC}" "/qr""#)
        );
        assert_eq!(
            choose_uninstall_command(r#"msiexec.exe /I{ABC}"#, "", true).as_deref(),
            Some(r#""msiexec.exe" "/x{ABC}" "/qn" "/norestart""#)
        );
        assert_eq!(
            choose_uninstall_command(r#"msiexec.exe /uninstall {ABC}"#, "", true).as_deref(),
            Some(r#""msiexec.exe" "/uninstall" "{ABC}" "/qn" "/norestart""#)
        );
    }

    #[test]
    fn command_line_serialization_quotes_shell_metacharacters_as_data() {
        assert_eq!(
            serialize_windows_command_line(
                r"C:\Program Files\Example\uninstall.exe",
                &["/S".to_owned(), "a&b|c".to_owned()]
            ),
            r#""C:\Program Files\Example\uninstall.exe" "/S" "a&b|c""#
        );
    }

    #[cfg(windows)]
    #[test]
    fn uninstaller_resolution_never_searches_path_for_bare_commands() {
        assert!(resolve_uninstaller_executable("uninstall.exe").is_err());
        let msi = resolve_uninstaller_executable("MsiExec.exe").unwrap();
        assert_eq!(
            msi.file_name().and_then(|name| name.to_str()),
            Some("msiexec.exe")
        );
        assert!(resolve_uninstaller_executable(r"C:\Apps\Vendor\uninstall.exe").is_ok());
    }
}
