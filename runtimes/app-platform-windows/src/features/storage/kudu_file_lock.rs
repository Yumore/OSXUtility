use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

pub(super) fn sharing_violation_hint(
    path: &Path,
    error_code: Option<i32>,
    expected_identity: &super::downloads_review::FileIdentity,
) -> Option<String> {
    if !matches!(error_code, Some(32 | 33)) {
        return None;
    }
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
        return None;
    }
    let current_identity = super::downloads_review::FileIdentity::from_path(path, false).ok()?;
    if !expected_identity.matches_after_move(&current_identity) {
        return None;
    }
    let canonical_path = std::fs::canonicalize(path).ok()?;
    let canonical_identity =
        super::downloads_review::FileIdentity::from_path(&canonical_path, false).ok()?;
    if !expected_identity.matches_after_move(&canonical_identity) {
        return None;
    }
    let mut path_wide = canonical_path.as_os_str().encode_wide().collect::<Vec<_>>();
    path_wide.push(0);
    let hint = query_restart_manager_processes(&path_wide)?;
    let final_identity =
        super::downloads_review::FileIdentity::from_path(&canonical_path, false).ok()?;
    if !expected_identity.matches_after_move(&final_identity) {
        return None;
    }
    Some(hint)
}

fn query_restart_manager_processes(path_wide: &[u16]) -> Option<String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::RestartManager::{
        RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO,
    };

    const ERROR_MORE_DATA: u32 = 234;
    const MAX_DISPLAYED_PROCESSES: usize = 64;
    const MAX_PROCESS_NAMES_IN_MESSAGE: usize = 8;

    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).ok()?;
    let mut session_key = [0_u16; CCH_RM_SESSION_KEY as usize + 1];
    for (index, byte) in random.iter().enumerate() {
        let digits = b"0123456789abcdef";
        session_key[index * 2] = digits[(byte >> 4) as usize] as u16;
        session_key[index * 2 + 1] = digits[(byte & 0x0f) as usize] as u16;
    }

    let mut session = 0_u32;
    let start_status = unsafe { RmStartSession(&mut session, 0, PWSTR(session_key.as_mut_ptr())) };
    if start_status != 0 {
        return None;
    }
    let _session_guard = RestartManagerSession(session);

    let files = [PCWSTR(path_wide.as_ptr())];
    if unsafe { RmRegisterResources(session, Some(&files), None, None) } != 0 {
        return None;
    }

    let mut needed = 0_u32;
    let mut count = 0_u32;
    let mut reboot_reasons = 0_u32;
    let mut status =
        unsafe { RmGetList(session, &mut needed, &mut count, None, &mut reboot_reasons) };
    if status == 0 && needed == 0 {
        return Some("未能定位到占用进程；请手动关闭占用程序后重新扫描".to_owned());
    }
    if status != ERROR_MORE_DATA && status != 0 {
        return None;
    }
    if needed as usize > MAX_DISPLAYED_PROCESSES {
        return Some(format!(
            "检测到至少 {needed} 个相关进程，超过显示上限；请手动关闭占用程序后重新扫描"
        ));
    }
    if needed == 0 {
        return Some("未能定位到占用进程；请手动关闭占用程序后重新扫描".to_owned());
    }

    for _ in 0..3 {
        let capacity = needed as usize;
        let mut processes = vec![RM_PROCESS_INFO::default(); capacity];
        count = capacity as u32;
        status = unsafe {
            RmGetList(
                session,
                &mut needed,
                &mut count,
                Some(processes.as_mut_ptr()),
                &mut reboot_reasons,
            )
        };
        if status == 0 {
            let actual_count = (count as usize).min(processes.len());
            let mut seen = HashSet::new();
            let names = processes
                .iter()
                .take(actual_count)
                .filter_map(|process| {
                    let process_id = process.Process.dwProcessId;
                    if process_id == 0 || !seen.insert(process_id) {
                        return None;
                    }
                    let name = restart_manager_name(&process.strAppName)
                        .or_else(|| restart_manager_name(&process.strServiceShortName))
                        .unwrap_or_else(|| "未知进程".to_owned());
                    Some(format!("{name} (PID {process_id})"))
                })
                .collect::<Vec<_>>();
            if names.is_empty() {
                return Some("未能定位到占用进程；请手动关闭占用程序后重新扫描".to_owned());
            }
            let remaining = names.len().saturating_sub(MAX_PROCESS_NAMES_IN_MESSAGE);
            let mut message = format!(
                "检测到占用该文件的进程：{}",
                names
                    .iter()
                    .take(MAX_PROCESS_NAMES_IN_MESSAGE)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("、")
            );
            if remaining > 0 {
                message.push_str(&format!("，另有 {remaining} 个进程未显示"));
            }
            message.push_str("。请手动关闭后重新扫描；本工具不会结束这些进程");
            return Some(message);
        }
        if status != ERROR_MORE_DATA || needed == 0 {
            return None;
        }
        if needed as usize > MAX_DISPLAYED_PROCESSES {
            return Some(format!(
                "检测到至少 {needed} 个相关进程，超过显示上限；请手动关闭占用程序后重新扫描"
            ));
        }
    }
    Some("占用进程列表持续变化；请手动关闭占用程序后重新扫描".to_owned())
}

fn restart_manager_name(value: &[u16]) -> Option<String> {
    let end = value
        .iter()
        .position(|character| *character == 0)
        .unwrap_or(value.len());
    let name = String::from_utf16_lossy(&value[..end])
        .chars()
        .filter(|character| !character.is_control())
        .take(96)
        .collect::<String>();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

struct RestartManagerSession(u32);

impl Drop for RestartManagerSession {
    fn drop(&mut self) {
        use windows::Win32::System::RestartManager::RmEndSession;
        let _ = unsafe { RmEndSession(self.0) };
    }
}
