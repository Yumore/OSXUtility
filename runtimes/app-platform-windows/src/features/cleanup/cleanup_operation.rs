#[cfg(windows)]
use app_core::cancellation::CancellationToken;
#[cfg(windows)]
use app_core::ccleaner_rule_execution::{
    CcleanerRuleCandidateKind, CcleanerRuleCleanupCandidate, CcleanerRuleDeleteMode,
};
use app_core::cleanup_audit::CleanupCandidate;
use app_core::cleanup_operation::{
    CleanupExecutor, CleanupFileResult, CleanupOperationResult, ScheduledCleanupDispositionItem,
    ScheduledCleanupDispositionResult,
};
use app_core::error::AppError;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCleanupExecutor;

impl WindowsCleanupExecutor {
    pub fn dispose_for_scheduled_task(
        &self,
        candidates: &[CleanupCandidate],
        permanent_delete: bool,
    ) -> Result<ScheduledCleanupDispositionResult, AppError> {
        #[cfg(windows)]
        {
            dispose_scheduled_cleanup_candidates(candidates, permanent_delete)
        }
        #[cfg(not(windows))]
        {
            let _ = (candidates, permanent_delete);
            Err(AppError::new("定时清理处置目前仅支持 Windows。"))
        }
    }
}

impl CleanupExecutor for WindowsCleanupExecutor {
    fn quarantine(
        &self,
        candidates: &[CleanupCandidate],
        run_id: &str,
        empty_recycle_bin: bool,
    ) -> Result<CleanupOperationResult, AppError> {
        #[cfg(windows)]
        {
            quarantine_windows_cleanup_candidates(candidates, run_id, empty_recycle_bin)
        }
        #[cfg(not(windows))]
        {
            let _ = (candidates, run_id, empty_recycle_bin);
            Err(AppError::new("隔离清理目前仅支持 Windows。"))
        }
    }

    fn restore(&self, manifest_path: &str) -> Result<CleanupOperationResult, AppError> {
        #[cfg(windows)]
        {
            restore_windows_cleanup_manifest(manifest_path)
        }
        #[cfg(not(windows))]
        {
            let _ = manifest_path;
            Err(AppError::new("清理隔离还原目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn dispose_scheduled_cleanup_candidates(
    candidates: &[CleanupCandidate],
    permanent_delete: bool,
) -> Result<ScheduledCleanupDispositionResult, AppError> {
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(AppError::new("执行定时清理需要以管理员身份运行。"));
    }
    let system_root = std::env::var("SystemDrive")
        .map(|drive| format!("{drive}\\"))
        .unwrap_or_else(|_| "C:\\".to_owned());
    let items = candidates
        .iter()
        .map(|candidate| {
            let path = candidate.path.clone();
            let byte_count = candidate.byte_count;
            match dispose_one_scheduled_candidate(candidate, &system_root, permanent_delete) {
                Ok(message) => ScheduledCleanupDispositionItem {
                    path,
                    byte_count,
                    succeeded: true,
                    message,
                },
                Err(error) => ScheduledCleanupDispositionItem {
                    path,
                    byte_count: 0,
                    succeeded: false,
                    message: error.to_string(),
                },
            }
        })
        .collect();
    Ok(ScheduledCleanupDispositionResult {
        permanent_delete,
        items,
    })
}

#[cfg(windows)]
fn dispose_one_scheduled_candidate(
    candidate: &CleanupCandidate,
    system_root: &str,
    permanent_delete: bool,
) -> Result<String, AppError> {
    use std::os::windows::ffi::OsStrExt;

    let path = std::path::Path::new(&candidate.path);
    if !path.is_absolute() || !path_within(&candidate.path, &candidate.root_path) {
        return Err(AppError::new("清理项不在已扫描根目录内。"));
    }
    let allowed_category = is_ccleaner_cleanup_category(&candidate.category)
        || matches!(
            candidate.category.as_str(),
            "CCleanerEmptyDirectory" | "CCleanerInvalidShortcut"
        );
    if !path_within(&candidate.path, system_root)
        && !(allowed_category && is_supported_local_volume_path(&candidate.path))
    {
        return Err(AppError::new("清理源文件不在允许的本地卷范围内。"));
    }
    if allowed_category && !is_supported_local_volume_path(&candidate.root_path) {
        return Err(AppError::new("清理扫描根不是受支持的本地卷。"));
    }
    let root = std::path::Path::new(&candidate.root_path);
    if !root.is_dir() || is_reparse_point(root)? {
        return Err(AppError::new("清理扫描根已不存在或变为重解析路径。"));
    }
    validate_relative_path(&candidate.relative_path)?;
    ensure_no_reparse_ancestors(path)?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取清理项属性失败：{error}")))?;
    if is_reparse_point(path)? || metadata.file_type().is_symlink() {
        return Err(AppError::new("清理项为重解析点，已跳过。"));
    }
    let is_empty_directory = candidate.category == "CCleanerEmptyDirectory";
    if is_empty_directory {
        if !metadata.is_dir() || candidate.byte_count != 0 || !directory_is_empty(path)? {
            return Err(AppError::new("空目录候选已发生变化或不再为空。"));
        }
    } else if !metadata.is_file()
        || metadata.len() != candidate.byte_count
        || modified_unix_seconds(&metadata) != candidate.last_modified_unix_seconds
    {
        return Err(AppError::new("清理文件在扫描后发生变化，拒绝处置。"));
    }

    if permanent_delete {
        if is_empty_directory {
            std::fs::remove_dir(path)
                .map_err(|error| AppError::new(format!("永久删除空目录失败：{error}")))?;
            return Ok("空目录已永久删除。".to_owned());
        }
        match std::fs::remove_file(path) {
            Ok(()) => Ok("文件已永久删除。".to_owned()),
            Err(first_error) => {
                if metadata.permissions().readonly() {
                    let _ = clear_scheduled_cleanup_readonly_attribute(path);
                    if std::fs::remove_file(path).is_ok() {
                        return Ok("已清除只读属性并永久删除文件。".to_owned());
                    }
                }
                if schedule_file_delete_on_reboot(path)? {
                    Ok("文件被占用，已安排在下次重启时删除。".to_owned())
                } else {
                    Err(AppError::new(format!("永久删除文件失败：{first_error}")))
                }
            }
        }
    } else {
        let mut from = path.as_os_str().encode_wide().collect::<Vec<_>>();
        from.extend([0, 0]);
        let mut operation = windows::Win32::UI::Shell::SHFILEOPSTRUCTW {
            wFunc: windows::Win32::UI::Shell::FO_DELETE,
            pFrom: windows::core::PCWSTR::from_raw(from.as_ptr()),
            fFlags: (windows::Win32::UI::Shell::FOF_ALLOWUNDO
                | windows::Win32::UI::Shell::FOF_NOCONFIRMATION
                | windows::Win32::UI::Shell::FOF_NOERRORUI
                | windows::Win32::UI::Shell::FOF_SILENT) as u16,
            ..Default::default()
        };
        let status = unsafe { windows::Win32::UI::Shell::SHFileOperationW(&mut operation) };
        if status != 0 || operation.fAnyOperationsAborted.as_bool() {
            return Err(AppError::new(format!(
                "移入 Windows 回收站失败（ShellFileOperation={status}）。"
            )));
        }
        match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok("文件已移入 Windows 回收站。".to_owned())
            }
            Ok(_) => Err(AppError::new("回收站操作结束，但原清理项仍存在。")),
            Err(error) => Err(AppError::new(format!("检查回收站操作结果失败：{error}"))),
        }
    }
}

#[cfg(windows)]
pub(super) fn dispose_ccleaner_rule_candidate(
    candidate: &CcleanerRuleCleanupCandidate,
    mode: CcleanerRuleDeleteMode,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("清理已取消。"));
    }
    let path = std::path::Path::new(&candidate.path);
    let root = std::path::Path::new(&candidate.root_path);
    if !path.is_absolute()
        || !root.is_absolute()
        || !is_supported_local_volume_path(&candidate.path)
        || !is_supported_local_volume_path(&candidate.root_path)
        || !path_within(&candidate.path, &candidate.root_path)
    {
        return Err(AppError::new("清理候选不在有效的本地规则路径内。"));
    }
    validate_relative_path(&candidate.relative_path)?;
    if !is_single_path_component(&candidate.relative_path) {
        return Err(AppError::new("清理候选不是规则目录的直接子项。"));
    }
    match candidate.rule_kind {
        app_core::ccleaner_rules::CleanupRuleKind::File => {
            if candidate.path != candidate.rule_path
                || root != path.parent().unwrap_or(std::path::Path::new(""))
                || candidate.kind != CcleanerRuleCandidateKind::File
            {
                return Err(AppError::new("文件规则候选与原始规则不一致。"));
            }
        }
        app_core::ccleaner_rules::CleanupRuleKind::Directory => {
            if !path_within(&candidate.path, &candidate.rule_path)
                || comparable_path(&candidate.root_path) != comparable_path(&candidate.rule_path)
            {
                return Err(AppError::new("目录规则候选与原始规则不一致。"));
            }
        }
        app_core::ccleaner_rules::CleanupRuleKind::Glob => {
            let filename = path
                .file_name()
                .ok_or_else(|| AppError::new("Glob 清理候选缺少文件名。"))?
                .to_string_lossy();
            if !path_within(&candidate.path, &candidate.rule_path)
                || comparable_path(&candidate.root_path) != comparable_path(&candidate.rule_path)
                || !super::cleanup_audit::wildcard_matches(&candidate.pattern, &filename)
            {
                return Err(AppError::new("Glob 清理候选与原始规则不一致。"));
            }
        }
    }
    if !root.is_dir() || is_reparse_point(root)? {
        return Err(AppError::new("规则扫描根目录已不存在或变成重解析路径。"));
    }
    ensure_no_reparse_ancestors(path)?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("重新读取清理候选失败：{error}")))?;
    if metadata.file_type().is_symlink() || is_reparse_point(path)? {
        return Err(AppError::new("清理候选已变成重解析路径。"));
    }
    let expected_is_directory = candidate.kind == CcleanerRuleCandidateKind::Directory;
    if metadata.is_dir() != expected_is_directory || metadata.is_file() == expected_is_directory {
        return Err(AppError::new("清理候选类型已变化。"));
    }
    if super::ccleaner_rule_execution::is_protected_rule_path(path) {
        return Err(AppError::new("清理候选位于 Windows 受保护目录。"));
    }
    let current_size = if metadata.is_dir() {
        rule_directory_size(path, cancellation)?
    } else {
        metadata.len()
    };
    if current_size != candidate.byte_count
        || modified_unix_seconds(&metadata) != candidate.last_modified_unix_seconds
    {
        return Err(AppError::new("清理候选在扫描后发生变化，请重新扫描。"));
    }

    match (mode, candidate.kind) {
        (CcleanerRuleDeleteMode::RecycleBin, _) => {
            if cancellation.is_cancelled() {
                return Err(AppError::new("清理已取消。"));
            }
            recycle_rule_candidate(path)
        }
        (CcleanerRuleDeleteMode::Permanent, CcleanerRuleCandidateKind::File) => {
            if cancellation.is_cancelled() {
                return Err(AppError::new("清理已取消。"));
            }
            let generic = CleanupCandidate {
                category: if candidate.is_custom {
                    "CCleanerCustomRule00000".to_owned()
                } else {
                    "CCleanerBuiltinRule00000".to_owned()
                },
                root_path: candidate.root_path.clone(),
                path: candidate.path.clone(),
                relative_path: candidate.relative_path.clone(),
                byte_count: candidate.byte_count,
                last_modified_unix_seconds: candidate.last_modified_unix_seconds,
            };
            let system_root = std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .map(|path| format!("{}\\", path.trim_end_matches(['\\', '/'])))
                .unwrap_or_else(|_| "C:\\Windows\\".to_owned());
            dispose_one_scheduled_candidate(&generic, &system_root, true)
        }
        (CcleanerRuleDeleteMode::Permanent, CcleanerRuleCandidateKind::Directory) => {
            permanently_delete_rule_directory(path, cancellation)
        }
    }
}

#[cfg(windows)]
fn recycle_rule_candidate(path: &std::path::Path) -> Result<String, AppError> {
    use std::os::windows::ffi::OsStrExt;
    let mut from = path.as_os_str().encode_wide().collect::<Vec<_>>();
    from.extend([0, 0]);
    let mut operation = windows::Win32::UI::Shell::SHFILEOPSTRUCTW {
        wFunc: windows::Win32::UI::Shell::FO_DELETE,
        pFrom: windows::core::PCWSTR::from_raw(from.as_ptr()),
        fFlags: (windows::Win32::UI::Shell::FOF_ALLOWUNDO
            | windows::Win32::UI::Shell::FOF_NOCONFIRMATION
            | windows::Win32::UI::Shell::FOF_NOERRORUI
            | windows::Win32::UI::Shell::FOF_SILENT) as u16,
        ..Default::default()
    };
    let status = unsafe { windows::Win32::UI::Shell::SHFileOperationW(&mut operation) };
    if status != 0 || operation.fAnyOperationsAborted.as_bool() {
        return Err(AppError::new(format!(
            "移入 Windows 回收站失败（ShellFileOperation={status}）。"
        )));
    }
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok("已移入 Windows 回收站。".to_owned())
        }
        Ok(_) => Err(AppError::new("回收站操作结束，但原清理项仍存在。")),
        Err(error) => Err(AppError::new(format!("检查回收站操作结果失败：{error}"))),
    }
}

#[cfg(windows)]
fn is_single_path_component(relative_path: &str) -> bool {
    let mut components = std::path::Path::new(relative_path).components();
    matches!(components.next(), Some(std::path::Component::Normal(_)))
        && components.next().is_none()
}

#[cfg(windows)]
fn rule_directory_size(
    path: &std::path::Path,
    cancellation: &CancellationToken,
) -> Result<u64, AppError> {
    fn visit(
        path: &std::path::Path,
        depth: usize,
        started: std::time::Instant,
        entries_seen: &mut usize,
        bytes: &mut u64,
        cancellation: &CancellationToken,
    ) -> Result<(), AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("清理已取消。"));
        }
        if depth > 64
            || *entries_seen >= 100_000
            || started.elapsed() >= std::time::Duration::from_secs(90)
        {
            return Err(AppError::new("清理目录复核超过安全上限，已拒绝处置。"));
        }
        for entry in std::fs::read_dir(path)
            .map_err(|error| AppError::new(format!("重新读取清理目录失败：{error}")))?
        {
            if cancellation.is_cancelled() {
                return Err(AppError::new("清理已取消。"));
            }
            *entries_seen = entries_seen.saturating_add(1);
            if *entries_seen > 100_000 || started.elapsed() >= std::time::Duration::from_secs(90) {
                return Err(AppError::new("清理目录复核超过安全上限，已拒绝处置。"));
            }
            let path = entry
                .map_err(|error| AppError::new(format!("读取清理目录项失败：{error}")))?
                .path();
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|error| AppError::new(format!("读取清理目录项失败：{error}")))?;
            if metadata.file_type().is_symlink() || is_reparse_point(&path)? {
                return Err(AppError::new("清理目录包含重解析项，已拒绝处置。"));
            }
            if metadata.is_dir() {
                visit(&path, depth + 1, started, entries_seen, bytes, cancellation)?;
            } else if metadata.is_file() {
                *bytes = bytes.saturating_add(metadata.len());
            }
        }
        Ok(())
    }

    let mut bytes = 0_u64;
    let mut entries_seen = 0_usize;
    visit(
        path,
        0,
        std::time::Instant::now(),
        &mut entries_seen,
        &mut bytes,
        cancellation,
    )?;
    Ok(bytes)
}

#[cfg(windows)]
fn permanently_delete_rule_directory(
    path: &std::path::Path,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    struct DeleteState<'a> {
        cancellation: &'a CancellationToken,
        started: std::time::Instant,
        entries_seen: usize,
        deleted_entries: usize,
        scheduled_entries: usize,
        failures: Vec<String>,
    }

    impl DeleteState<'_> {
        fn check(&self, depth: usize) -> Result<(), AppError> {
            if self.cancellation.is_cancelled() {
                return Err(AppError::new("永久删除已取消，目录可能已部分删除。"));
            }
            if depth > 64
                || self.entries_seen >= 100_000
                || self.started.elapsed() >= std::time::Duration::from_secs(90)
            {
                return Err(AppError::new(
                    "永久删除达到目录深度、目录项或时间上限，目标可能已部分删除。",
                ));
            }
            Ok(())
        }
    }

    fn defer_or_record_directory_error(
        path: &std::path::Path,
        error: &str,
        depth: usize,
        state: &mut DeleteState<'_>,
    ) -> Result<(), AppError> {
        state.check(depth)?;
        if schedule_file_delete_on_reboot(path)? {
            state.scheduled_entries = state.scheduled_entries.saturating_add(1);
        } else {
            state
                .failures
                .push(format!("{}: {error}", path.display()));
        }
        Ok(())
    }

    fn visit(
        path: &std::path::Path,
        depth: usize,
        state: &mut DeleteState<'_>,
    ) -> Result<(), AppError> {
        state.check(depth)?;
        let metadata = std::fs::symlink_metadata(path)
            .map_err(|error| AppError::new(format!("读取永久删除目标失败：{error}")))?;
        if metadata.file_type().is_symlink() || is_reparse_point(path)? {
            return Err(AppError::new("永久删除目标包含重解析项，已拒绝继续。"));
        }

        if metadata.is_dir() {
            let entries = match std::fs::read_dir(path) {
                Ok(entries) => entries,
                Err(first_error) => {
                    let first_message = first_error.to_string();
                    if metadata.permissions().readonly() {
                        match clear_scheduled_cleanup_readonly_attribute(path) {
                            Ok(()) => match std::fs::read_dir(path) {
                                Ok(entries) => entries,
                                Err(retry_error) => {
                                    defer_or_record_directory_error(
                                        path,
                                        &format!("{first_message}; 重试失败：{retry_error}"),
                                        depth,
                                        state,
                                    )?;
                                    return Ok(());
                                }
                            },
                            Err(retry_error) => {
                                defer_or_record_directory_error(
                                    path,
                                    &format!("{first_message}; 清除只读属性失败：{retry_error}"),
                                    depth,
                                    state,
                                )?;
                                return Ok(());
                            }
                        }
                    } else {
                        defer_or_record_directory_error(path, &first_message, depth, state)?;
                        return Ok(());
                    }
                }
            };
            for entry in entries {
                state.check(depth)?;
                state.entries_seen = state.entries_seen.saturating_add(1);
                let child = match entry {
                    Ok(entry) => entry.path(),
                    Err(error) => {
                        state.failures.push(error.to_string());
                        continue;
                    }
                };
                match visit(&child, depth + 1, state) {
                    Ok(()) => {}
                    Err(error) if state.cancellation.is_cancelled() => return Err(error),
                    Err(error)
                        if state.started.elapsed() >= std::time::Duration::from_secs(90)
                            || state.entries_seen >= 100_000
                            || depth >= 64 =>
                    {
                        return Err(error);
                    }
                    Err(error) => state.failures.push(format!("{}: {error}", child.display())),
                }
            }
            state.check(depth)?;
            let current = std::fs::symlink_metadata(path)
                .map_err(|error| AppError::new(format!("重新检查永久删除目录失败：{error}")))?;
            if current.file_type().is_symlink() || is_reparse_point(path)? || !current.is_dir() {
                return Err(AppError::new("永久删除目录在操作期间发生变化。"));
            }
            match std::fs::remove_dir(path) {
                Ok(()) => state.deleted_entries = state.deleted_entries.saturating_add(1),
                Err(first_error) => {
                    if current.permissions().readonly() {
                        let _ = clear_scheduled_cleanup_readonly_attribute(path);
                        if std::fs::remove_dir(path).is_ok() {
                            state.deleted_entries = state.deleted_entries.saturating_add(1);
                            return Ok(());
                        }
                    }
                    state.check(depth)?;
                    if schedule_file_delete_on_reboot(path)? {
                        state.scheduled_entries = state.scheduled_entries.saturating_add(1);
                    } else {
                        state
                            .failures
                            .push(format!("{}: {first_error}", path.display()));
                    }
                }
            }
        } else if metadata.is_file() {
            match std::fs::remove_file(path) {
                Ok(()) => state.deleted_entries = state.deleted_entries.saturating_add(1),
                Err(first_error) => {
                    if metadata.permissions().readonly() {
                        let _ = clear_scheduled_cleanup_readonly_attribute(path);
                        if std::fs::remove_file(path).is_ok() {
                            state.deleted_entries = state.deleted_entries.saturating_add(1);
                            return Ok(());
                        }
                    }
                    state.check(depth)?;
                    if schedule_file_delete_on_reboot(path)? {
                        state.scheduled_entries = state.scheduled_entries.saturating_add(1);
                    } else {
                        state
                            .failures
                            .push(format!("{}: {first_error}", path.display()));
                    }
                }
            }
        } else {
            return Err(AppError::new("永久删除目标不是普通文件或目录。"));
        }
        Ok(())
    }

    let mut state = DeleteState {
        cancellation,
        started: std::time::Instant::now(),
        entries_seen: 0,
        deleted_entries: 0,
        scheduled_entries: 0,
        failures: Vec::new(),
    };
    visit(path, 0, &mut state)?;
    if !state.failures.is_empty() {
        let preview = state
            .failures
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        return Err(AppError::new(format!(
            "目录有 {} 项未能删除或安排重启删除（已删除 {} 项，已安排 {} 项）：{}",
            state.failures.len(),
            state.deleted_entries,
            state.scheduled_entries,
            preview
        )));
    }
    if state.scheduled_entries > 0 {
        Ok(format!(
            "目录内容已处理；{} 个占用项已安排在下次重启时删除。",
            state.scheduled_entries
        ))
    } else {
        Ok(format!(
            "目录及其内容已永久删除（{} 项）。",
            state.deleted_entries
        ))
    }
}

#[cfg(windows)]
fn clear_scheduled_cleanup_readonly_attribute(path: &std::path::Path) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_READONLY, FILE_FLAGS_AND_ATTRIBUTES,
        INVALID_FILE_ATTRIBUTES,
    };
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let path_wide = PCWSTR::from_raw(wide.as_ptr());
    let attributes = unsafe { GetFileAttributesW(path_wide) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(AppError::new(format!(
            "读取清理文件属性失败：{}",
            std::io::Error::last_os_error()
        )));
    }
    let attributes = attributes & !FILE_ATTRIBUTE_READONLY.0;
    if !unsafe { SetFileAttributesW(path_wide, FILE_FLAGS_AND_ATTRIBUTES(attributes)).as_bool() } {
        return Err(AppError::new(format!(
            "清除清理文件只读属性失败：{}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn directory_is_empty(path: &std::path::Path) -> Result<bool, AppError> {
    let mut entries = std::fs::read_dir(path)
        .map_err(|error| AppError::new(format!("检查空目录内容失败：{error}")))?;
    Ok(entries.next().is_none())
}

#[cfg(windows)]
fn modified_unix_seconds(metadata: &std::fs::Metadata) -> u64 {
    metadata
        .modified()
        .unwrap_or(std::time::UNIX_EPOCH)
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(windows)]
fn schedule_file_delete_on_reboot(path: &std::path::Path) -> Result<bool, AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    Ok(unsafe {
        MoveFileExW(
            PCWSTR::from_raw(wide.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    }
    .as_bool())
}

#[cfg(windows)]
fn quarantine_windows_cleanup_candidates(
    candidates: &[CleanupCandidate],
    run_id: &str,
    empty_recycle_bin: bool,
) -> Result<CleanupOperationResult, AppError> {
    if run_id.is_empty()
        || !run_id
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-')
    {
        return Err(AppError::new("清理运行编号格式无效。"));
    }
    let tool_root = locate_tool_root()?;
    let quarantine_root = tool_root
        .join("runtimes")
        .join("quarantine")
        .join("cleanup")
        .join(run_id);
    ensure_no_reparse_ancestors(&quarantine_root)?;
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(AppError::new("执行清理需要以管理员身份运行。"));
    }
    std::fs::create_dir_all(&quarantine_root)
        .map_err(|error| AppError::new(format!("创建清理隔离目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&quarantine_root)?;
    let system_root = std::env::var("SystemDrive")
        .map(|drive| format!("{drive}\\"))
        .unwrap_or_else(|_| "C:\\".to_owned());
    let mut files = Vec::with_capacity(candidates.len());
    let mut moved_file_count = 0usize;
    let mut moved_byte_count = 0u64;
    let mut recycle_bin_status = "NotRequested".to_owned();
    let manifest_path = quarantine_root.join("manifest.json");
    write_manifest(&manifest_path, run_id, &files, candidates)?;
    let mut manifest_error = None;

    for candidate in candidates {
        match quarantine_one_candidate(candidate, &system_root, &quarantine_root) {
            Ok(file) => {
                if file.quarantine_path.is_some() {
                    moved_file_count += 1;
                    moved_byte_count = moved_byte_count.saturating_add(file.byte_count);
                }
                files.push(file);
            }
            Err(error) => files.push(CleanupFileResult {
                source_path: candidate.path.clone(),
                quarantine_path: None,
                byte_count: 0,
                sha256: String::new(),
                restored: false,
                message: error.to_string(),
            }),
        }
        if let Err(error) = write_manifest(&manifest_path, run_id, &files, candidates) {
            manifest_error = Some(error.to_string());
            break;
        }
    }

    if empty_recycle_bin && manifest_error.is_none() {
        recycle_bin_status = match empty_recycle_bin_now() {
            Ok(()) => "Emptied".to_owned(),
            Err(error) => format!("Failed: {error}"),
        };
    }
    if let Err(error) = write_manifest(&manifest_path, run_id, &files, candidates) {
        manifest_error = Some(error.to_string());
    }
    if let Some(error) = manifest_error {
        recycle_bin_status = format!("Failed: quarantine manifest could not be persisted: {error}");
    }
    Ok(CleanupOperationResult {
        operation: "Quarantine".to_owned(),
        run_id: run_id.to_owned(),
        manifest_path: manifest_path.to_string_lossy().into_owned(),
        moved_file_count,
        moved_byte_count,
        files,
        recycle_bin_status,
    })
}

#[cfg(windows)]
fn quarantine_one_candidate(
    candidate: &CleanupCandidate,
    system_root: &str,
    quarantine_root: &std::path::Path,
) -> Result<CleanupFileResult, AppError> {
    let source = std::path::Path::new(&candidate.path);
    if !source.is_file() {
        return Err(AppError::new("清理文件已不存在。"));
    }
    if !path_within(&candidate.path, system_root)
        && !(is_ccleaner_cleanup_category(&candidate.category)
            && is_supported_local_volume_path(&candidate.path))
    {
        return Err(AppError::new("清理源文件不在系统盘范围内。"));
    }
    if is_reparse_point(source)? {
        return Err(AppError::new("清理源文件是重解析点，已跳过。"));
    }
    let root = std::path::Path::new(&candidate.root_path);
    if !root.is_dir()
        || is_reparse_point(root)?
        || (is_ccleaner_cleanup_category(&candidate.category)
            && !is_supported_local_volume_path(&candidate.root_path))
        || !path_within(&candidate.path, &candidate.root_path)
    {
        return Err(AppError::new("清理源路径不再位于已扫描的根目录。"));
    }
    validate_relative_path(&candidate.relative_path)?;
    ensure_no_reparse_ancestors(source)?;
    let root_label = safe_root_label(&candidate.root_path);
    let destination_root = quarantine_root
        .join(safe_component(&candidate.category))
        .join(root_label);
    let destination = destination_root.join(&candidate.relative_path);
    if !path_within(
        &destination.to_string_lossy(),
        &destination_root.to_string_lossy(),
    ) {
        return Err(AppError::new("清理隔离目标超出隔离目录。"));
    }
    if destination.exists() {
        return Err(AppError::new("隔离目标文件已存在。"));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| AppError::new("无法解析隔离目标父目录。"))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建隔离目标父目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&destination)?;
    let before = std::fs::metadata(source)
        .map_err(|error| AppError::new(format!("读取清理源文件失败：{error}")))?;
    let source_hash = crate::sha256::sha256_file(source)?;
    std::fs::rename(source, &destination)
        .or_else(|_| {
            std::fs::copy(source, &destination)?;
            let copied_hash = crate::sha256::sha256_file(&destination)
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            if copied_hash != source_hash {
                let _ = std::fs::remove_file(&destination);
                return Err(std::io::Error::other("隔离复制后的 SHA-256 校验失败。"));
            }
        std::fs::remove_file(source).map_err(|error| {
            let cleanup_error = std::fs::remove_file(&destination).err();
            match cleanup_error {
                Some(cleanup_error) => std::io::Error::other(format!(
                    "remove source failed: {error}; remove duplicate quarantine copy failed: {cleanup_error}"
                )),
                None => error,
            }
        })
        })
        .map_err(|error| AppError::new(format!("隔离文件失败：{error}")))?;
    let after = std::fs::metadata(&destination)
        .map_err(|error| AppError::new(format!("隔离目标验证失败：{error}")))?;
    let destination_hash = crate::sha256::sha256_file(&destination)?;
    if before.len() != after.len() || source_hash != destination_hash {
        if !source.exists() {
            let _ = std::fs::rename(&destination, source);
        }
        return Err(AppError::new("隔离目标大小或 SHA-256 与源文件不一致。"));
    }
    Ok(CleanupFileResult {
        source_path: candidate.path.clone(),
        quarantine_path: Some(destination.to_string_lossy().into_owned()),
        byte_count: before.len(),
        sha256: source_hash,
        restored: false,
        message: "Moved to quarantine and verified by size and SHA-256.".to_owned(),
    })
}

#[cfg(windows)]
fn write_manifest(
    path: &std::path::Path,
    run_id: &str,
    files: &[CleanupFileResult],
    candidates: &[CleanupCandidate],
) -> Result<(), AppError> {
    let content = serde_json::to_vec_pretty(&serde_json::json!({
        "RunId": run_id,
        "Mode": "Clean",
        "Files": files.iter().map(|file| {
            let candidate = candidates.iter().find(|candidate| candidate.path == file.source_path);
            serde_json::json!({
                "SourcePath": file.source_path,
                "QuarantinePath": file.quarantine_path,
                "ByteCount": file.byte_count,
                "Sha256": file.sha256,
                "Restored": file.restored,
                "Message": file.message,
                "Category": candidate.map(|candidate| candidate.category.as_str()),
                "SourceRoot": candidate.map(|candidate| candidate.root_path.as_str()),
                "RelativePath": candidate.map(|candidate| candidate.relative_path.as_str()),
            })
        }).collect::<Vec<_>>(),
    }))
    .map_err(|error| AppError::new(format!("序列化隔离清单失败：{error}")))?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, content)
        .map_err(|error| AppError::new(format!("写入隔离清单失败：{error}")))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| AppError::new(format!("替换隔离清单失败：{error}")))
}

#[cfg(windows)]
fn restore_windows_cleanup_manifest(
    manifest_path: &str,
) -> Result<CleanupOperationResult, AppError> {
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(AppError::new("还原隔离文件需要以管理员身份运行。"));
    }
    let tool_root = locate_tool_root()?;
    let allowed_root = tool_root
        .join("runtimes")
        .join("quarantine")
        .join("cleanup");
    let manifest = std::path::Path::new(manifest_path)
        .canonicalize()
        .map_err(|error| AppError::new(format!("无法读取隔离清单路径：{error}")))?;
    let allowed_root = allowed_root
        .canonicalize()
        .map_err(|error| AppError::new(format!("隔离目录不存在：{error}")))?;
    if !path_within(&manifest.to_string_lossy(), &allowed_root.to_string_lossy())
        || manifest.file_name().and_then(std::ffi::OsStr::to_str) != Some("manifest.json")
    {
        return Err(AppError::new(
            "隔离清单必须位于应用的 cleanup quarantine 目录中。",
        ));
    }
    ensure_no_reparse_ancestors(&manifest)?;
    let mut data: serde_json::Value = serde_json::from_slice(
        &std::fs::read(&manifest)
            .map_err(|error| AppError::new(format!("读取隔离清单失败：{error}")))?,
    )
    .map_err(|error| AppError::new(format!("隔离清单 JSON 无效：{error}")))?;
    if data.get("Mode").and_then(serde_json::Value::as_str) != Some("Clean") {
        return Err(AppError::new("隔离清单不是 Clean 清单。"));
    }
    let run_id = data
        .get("RunId")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| AppError::new("隔离清单缺少运行编号。"))?
        .to_owned();
    let entry_count = data
        .get("Files")
        .and_then(serde_json::Value::as_array)
        .map(Vec::len)
        .ok_or_else(|| AppError::new("隔离清单缺少 Files 数组。"))?;
    let system_root = std::env::var("SystemDrive")
        .map(|drive| format!("{drive}\\"))
        .unwrap_or_else(|_| "C:\\".to_owned());
    let mut files = Vec::with_capacity(entry_count);
    let mut restored_count = 0usize;
    let mut restored_bytes = 0u64;
    for index in 0..entry_count {
        let (
            source_path,
            quarantine_path,
            byte_count,
            sha256,
            already_restored,
            category,
            source_root,
            relative_path,
        ) = {
            let entry = data
                .get_mut("Files")
                .and_then(serde_json::Value::as_array_mut)
                .and_then(|entries| entries.get_mut(index))
                .ok_or_else(|| AppError::new("隔离清单 Files 项无效。"))?;
            (
                entry
                    .get("SourcePath")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                entry
                    .get("QuarantinePath")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                entry
                    .get("ByteCount")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0),
                entry
                    .get("Sha256")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                entry
                    .get("Restored")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                entry
                    .get("Category")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                entry
                    .get("SourceRoot")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                entry
                    .get("RelativePath")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
            )
        };
        if already_restored {
            files.push(CleanupFileResult {
                source_path,
                quarantine_path,
                byte_count,
                sha256,
                restored: true,
                message: "Already restored by a previous operation.".to_owned(),
            });
            continue;
        }
        let Some(quarantine_path_value) = quarantine_path.as_deref() else {
            files.push(CleanupFileResult {
                source_path,
                quarantine_path: None,
                byte_count,
                sha256,
                restored: true,
                message: "No restore needed; this item was not quarantined.".to_owned(),
            });
            continue;
        };
        match restore_one_file(
            &source_path,
            quarantine_path_value,
            byte_count,
            &sha256,
            CleanupRestorePolicy {
                system_root: &system_root,
                category: category.as_deref(),
                source_root: source_root.as_deref(),
                relative_path: relative_path.as_deref(),
                allowed_quarantine_root: &allowed_root,
            },
        ) {
            Ok(()) => {
                data["Files"][index]["Restored"] = serde_json::Value::Bool(true);
                restored_count += 1;
                restored_bytes = restored_bytes.saturating_add(byte_count);
                files.push(CleanupFileResult {
                    source_path,
                    quarantine_path,
                    byte_count,
                    sha256,
                    restored: true,
                    message: "Restored and verified by size and SHA-256.".to_owned(),
                });
            }
            Err(error) => files.push(CleanupFileResult {
                source_path,
                quarantine_path,
                byte_count,
                sha256,
                restored: false,
                message: error.to_string(),
            }),
        }
        persist_manifest_value(&manifest, &data)?;
    }
    persist_manifest_value(&manifest, &data)?;
    Ok(CleanupOperationResult {
        operation: "Restore".to_owned(),
        run_id,
        manifest_path: manifest.to_string_lossy().into_owned(),
        moved_file_count: restored_count,
        moved_byte_count: restored_bytes,
        files,
        recycle_bin_status: "NotRequested".to_owned(),
    })
}

#[cfg(windows)]
struct CleanupRestorePolicy<'a> {
    system_root: &'a str,
    category: Option<&'a str>,
    source_root: Option<&'a str>,
    relative_path: Option<&'a str>,
    allowed_quarantine_root: &'a std::path::Path,
}

#[cfg(windows)]
fn restore_one_file(
    source_path: &str,
    quarantine_path: &str,
    byte_count: u64,
    expected_sha256: &str,
    policy: CleanupRestorePolicy<'_>,
) -> Result<(), AppError> {
    let source = std::path::Path::new(source_path);
    let quarantined = std::path::Path::new(quarantine_path);
    let ccleaner_restore = match (policy.category, policy.source_root, policy.relative_path) {
        (Some(category), Some(root), Some(relative)) if is_ccleaner_cleanup_category(category) => {
            validate_relative_path(relative)?;
            let root_path = std::path::Path::new(root);
            if !is_supported_local_volume_path(root)
                || !root_path.is_dir()
                || is_reparse_point(root_path)?
                || !path_within(source_path, root)
                || !root_path
                    .join(relative)
                    .to_string_lossy()
                    .eq_ignore_ascii_case(source_path)
            {
                return Err(AppError::new("C Cleaner 隔离清单中的原路径校验失败。"));
            }
            true
        }
        _ => false,
    };
    if (!ccleaner_restore && !path_within(source_path, policy.system_root))
        || !path_within(
            quarantine_path,
            &policy.allowed_quarantine_root.to_string_lossy(),
        )
    {
        return Err(AppError::new("清单中的还原路径超出允许目录。"));
    }
    ensure_no_reparse_ancestors(source)?;
    if !ccleaner_restore && !is_allowed_cleanup_source_parent(source) {
        return Err(AppError::new("清单中的原位置不属于可清理目录。"));
    }
    if source.exists() {
        return Err(AppError::new("原位置已有文件，为避免覆盖已跳过还原。"));
    }
    if !quarantined.is_file() || is_reparse_point(quarantined)? {
        return Err(AppError::new("隔离文件不存在或是重解析点。"));
    }
    ensure_no_reparse_ancestors(quarantined)?;
    let quarantined = quarantined
        .canonicalize()
        .map_err(|error| AppError::new(format!("解析隔离文件真实路径失败：{error}")))?;
    if !path_within(
        &quarantined.to_string_lossy(),
        &policy.allowed_quarantine_root.to_string_lossy(),
    ) {
        return Err(AppError::new("隔离文件真实路径超出应用隔离目录。"));
    }
    let metadata = std::fs::metadata(&quarantined)
        .map_err(|error| AppError::new(format!("读取隔离文件元数据失败：{error}")))?;
    let hash = crate::sha256::sha256_file(&quarantined)?;
    if metadata.len() != byte_count || !hash.eq_ignore_ascii_case(expected_sha256) {
        return Err(AppError::new("隔离文件与清单校验值不匹配。"));
    }
    let parent = source
        .parent()
        .ok_or_else(|| AppError::new("无法解析原文件父目录。"))?;
    if !parent.is_dir() {
        return Err(AppError::new("原文件父目录不存在，已跳过还原。"));
    }
    std::fs::rename(&quarantined, source)
        .or_else(|_| {
            std::fs::copy(&quarantined, source)?;
            let restored_hash = crate::sha256::sha256_file(source)
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            if !restored_hash.eq_ignore_ascii_case(expected_sha256) {
                let _ = std::fs::remove_file(source);
                return Err(std::io::Error::other("还原副本 SHA-256 校验失败。"));
            }
            std::fs::remove_file(&quarantined)
        })
        .map_err(|error| AppError::new(format!("还原隔离文件失败：{error}")))?;
    let restored_metadata = std::fs::metadata(source)
        .map_err(|error| AppError::new(format!("读取还原文件失败：{error}")))?;
    let restored_hash = crate::sha256::sha256_file(source)?;
    if restored_metadata.len() != byte_count || !restored_hash.eq_ignore_ascii_case(expected_sha256)
    {
        if !quarantined.exists() {
            let _ = std::fs::rename(source, quarantined);
        }
        return Err(AppError::new("还原后 SHA-256 或大小与清单不匹配。"));
    }
    Ok(())
}

#[cfg(windows)]
fn is_allowed_cleanup_source_parent(source: &std::path::Path) -> bool {
    let Some(parent) = source.parent().and_then(|path| path.canonicalize().ok()) else {
        return false;
    };
    let roots = [
        std::env::var("TEMP").ok(),
        std::env::var("windir")
            .ok()
            .map(|path| format!("{path}\\Temp")),
        std::env::var("ProgramData")
            .ok()
            .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportArchive")),
        std::env::var("ProgramData")
            .ok()
            .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportQueue")),
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportArchive")),
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportQueue")),
    ];
    roots.into_iter().flatten().any(|root| {
        std::path::Path::new(&root)
            .canonicalize()
            .is_ok_and(|root| path_within(&parent.to_string_lossy(), &root.to_string_lossy()))
    })
}

#[cfg(windows)]
fn persist_manifest_value(
    path: &std::path::Path,
    value: &serde_json::Value,
) -> Result<(), AppError> {
    let content = serde_json::to_vec_pretty(value)
        .map_err(|error| AppError::new(format!("序列化隔离清单失败：{error}")))?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, content)
        .map_err(|error| AppError::new(format!("更新隔离清单失败：{error}")))
        .and_then(|()| {
            std::fs::rename(&temporary, path)
                .map_err(|error| AppError::new(format!("替换隔离清单失败：{error}")))
        })
}

#[cfg(windows)]
fn empty_recycle_bin_now() -> Result<(), AppError> {
    use windows::Win32::UI::Shell::{
        SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
    };
    let status = unsafe {
        SHEmptyRecycleBinW(
            None,
            None,
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
    };
    status.map_err(|error| AppError::new(format!("清空回收站失败：{error}")))
}

#[cfg(windows)]
fn locate_tool_root() -> Result<std::path::PathBuf, AppError> {
    if let Ok(executable) = std::env::current_exe() {
        if let Some(root) = executable
            .parent()
            .into_iter()
            .flat_map(std::path::Path::ancestors)
            .find(|ancestor| ancestor.join("configs").is_dir() || ancestor.join("config").is_dir())
        {
            return Ok(root.to_path_buf());
        }
    }
    std::env::current_dir().map_err(|error| AppError::new(format!("读取当前目录失败：{error}")))
}

#[cfg(windows)]
fn validate_relative_path(relative: &str) -> Result<(), AppError> {
    let path = std::path::Path::new(relative);
    if relative.trim().is_empty()
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(AppError::new("清理相对路径无效。"));
    }
    Ok(())
}

#[cfg(windows)]
fn safe_root_label(root: &str) -> String {
    let safe = root
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    safe.chars().take(96).collect()
}

#[cfg(windows)]
fn safe_component(value: &str) -> String {
    let safe = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if safe.is_empty() {
        "Unknown".to_owned()
    } else {
        safe
    }
}

#[cfg(windows)]
fn path_within(candidate: &str, root: &str) -> bool {
    let candidate = comparable_path(candidate);
    let root = comparable_path(root);
    candidate == root || candidate.starts_with(&(root + "\\"))
}

#[cfg(windows)]
fn is_supported_local_volume_path(value: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};

    let mut characters = value.chars();
    let Some(letter) = characters.next() else {
        return false;
    };
    if !letter.is_ascii_alphabetic() || characters.next() != Some(':') {
        return false;
    }
    if !matches!(characters.next(), Some('\\' | '/')) {
        return false;
    }
    if std::path::Path::new(value).components().any(|component| {
        matches!(
            component,
            std::path::Component::ParentDir | std::path::Component::CurDir
        )
    }) {
        return false;
    }
    let root = format!("{}:\\\0", letter.to_ascii_uppercase());
    let wide = root.encode_utf16().collect::<Vec<_>>();
    let drive_type = unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) };
    drive_type == DRIVE_FIXED || drive_type == DRIVE_REMOVABLE
}

#[cfg(windows)]
fn is_ccleaner_cleanup_category(category: &str) -> bool {
    category.starts_with("CCleanerBuiltinRule")
        || category.starts_with("CCleanerCustomRule")
        || matches!(
            category,
            "CCleanerGpuD3D"
                | "CCleanerGpuNvidiaDx"
                | "CCleanerGpuNvidiaGl"
                | "CCleanerGpuNvidiaCompute"
                | "CCleanerGpuNvidiaProgramData"
                | "CCleanerGpuAmdDx"
                | "CCleanerGpuAmdGl"
                | "CCleanerThumbnailCache"
                | "CCleanerBrowserEdgeCache"
                | "CCleanerBrowserEdgeCodeCache"
                | "CCleanerBrowserChromeCache"
                | "CCleanerBrowserChromeCodeCache"
                | "CCleanerGameSteamShader"
                | "CCleanerLargeFile"
                | "CCleanerDuplicate"
                | "CCleanerInvalidShortcut"
                | "CCleanerPrefetch"
                | "CCleanerCbsLogs"
                | "CCleanerDismLogs"
                | "CCleanerLiveKernelReports"
                | "CCleanerUserWer"
                | "CCleanerSystemWer"
                | "CCleanerMinidump"
                | "CCleanerMemoryDump"
                | "CCleanerSteamDownloading"
                | "CCleanerPipCache"
                | "CCleanerNugetCache"
                | "CCleanerNpmCache"
                | "CCleanerYarnCache"
                | "CCleanerPnpmStore"
                | "CCleanerGoBuildCache"
                | "CCleanerCargoCache"
                | "CCleanerGradleCache"
                | "CCleanerMavenRepository"
                | "CCleanerComposerCache"
                | "CCleanerWindowsUpdateDownload"
                | "CCleanerDeliveryOptimization"
        )
}

#[cfg(windows)]
fn comparable_path(path: &str) -> String {
    path.trim_end_matches(['\\', '/']).to_lowercase()
}

#[cfg(windows)]
fn is_reparse_point(path: &std::path::Path) -> Result<bool, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let wide = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        return Err(AppError::new(format!(
            "读取文件属性失败：{}",
            path.display()
        )));
    }
    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(path: &std::path::Path) -> Result<(), AppError> {
    let mut current = Some(path);
    while let Some(component) = current {
        if component.exists() && is_reparse_point(component)? {
            return Err(AppError::new(format!(
                "隔离路径经过重解析点：{}",
                component.display()
            )));
        }
        current = component.parent();
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        dispose_one_scheduled_candidate, modified_unix_seconds, path_within,
        validate_relative_path, write_manifest,
    };
    use app_core::cleanup_audit::CleanupCandidate;
    use app_core::cleanup_operation::CleanupFileResult;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn quarantine_relative_paths_reject_parent_escape_and_absolute_paths() {
        assert!(validate_relative_path(r"nested\file.tmp").is_ok());
        assert!(validate_relative_path(r"..\outside.tmp").is_err());
        assert!(validate_relative_path(r"C:\outside.tmp").is_err());
    }

    #[test]
    fn quarantine_containment_requires_a_path_boundary() {
        assert!(path_within(r"C:\Temp\folder\file.tmp", r"C:\Temp"));
        assert!(!path_within(r"C:\Temporary\file.tmp", r"C:\Temp"));
    }

    #[test]
    fn manifest_persists_cleaner_restore_root_and_relative_path() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "AntiDefender-cleanup-manifest-{}-{nonce}.json",
            std::process::id()
        ));
        let candidate = CleanupCandidate {
            category: "CCleanerInvalidShortcut".into(),
            root_path: "D:\\".into(),
            path: "D:\\bad.lnk".into(),
            relative_path: "bad.lnk".into(),
            byte_count: 10,
            last_modified_unix_seconds: 1,
        };
        let file = CleanupFileResult {
            source_path: candidate.path.clone(),
            quarantine_path: Some("C:\\quarantine\\bad.lnk".into()),
            byte_count: 10,
            sha256: "digest".into(),
            restored: false,
            message: "moved".into(),
        };
        write_manifest(
            &path,
            "test-run",
            std::slice::from_ref(&file),
            std::slice::from_ref(&candidate),
        )
        .expect("write manifest");
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read manifest"))
                .expect("valid manifest JSON");
        std::fs::remove_file(path).expect("remove manifest fixture");
        let item = &manifest["Files"][0];
        assert_eq!(item["Category"], "CCleanerInvalidShortcut");
        assert_eq!(item["SourceRoot"], "D:\\");
        assert_eq!(item["RelativePath"], "bad.lnk");
    }

    #[test]
    fn scheduled_permanent_delete_only_removes_the_validated_test_fixture() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "AntiDefender-scheduled-cleanup-{nonce}-{}",
            std::process::id()
        ));
        std::fs::create_dir(&root).expect("create isolated test root");
        let file = root.join("candidate.tmp");
        std::fs::write(&file, b"fixture owned by this test").expect("create isolated fixture");
        let metadata = std::fs::metadata(&file).expect("read isolated fixture metadata");
        let candidate = CleanupCandidate {
            category: "CCleanerBuiltinRuleTest".into(),
            root_path: root.to_string_lossy().into_owned(),
            path: file.to_string_lossy().into_owned(),
            relative_path: "candidate.tmp".into(),
            byte_count: metadata.len(),
            last_modified_unix_seconds: modified_unix_seconds(&metadata),
        };

        let result = dispose_one_scheduled_candidate(&candidate, "Z:\\", true);

        assert!(result.is_ok(), "{result:?}");
        assert!(!file.exists());
        std::fs::remove_dir(root).expect("remove isolated empty test root");
    }

    #[test]
    fn scheduled_cleanup_refuses_an_empty_directory_that_gained_contents() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "AntiDefender-scheduled-empty-dir-{nonce}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("candidate")).expect("create isolated test directory");
        let marker = root.join("candidate").join("keep.tmp");
        std::fs::write(&marker, b"must remain").expect("create directory marker");
        let metadata =
            std::fs::metadata(root.join("candidate")).expect("read isolated directory metadata");
        let candidate = CleanupCandidate {
            category: "CCleanerEmptyDirectory".into(),
            root_path: root.to_string_lossy().into_owned(),
            path: root.join("candidate").to_string_lossy().into_owned(),
            relative_path: "candidate".into(),
            byte_count: 0,
            last_modified_unix_seconds: modified_unix_seconds(&metadata),
        };

        let result = dispose_one_scheduled_candidate(&candidate, "Z:\\", true);

        assert!(result
            .expect_err("changed non-empty directory must be rejected")
            .to_string()
            .contains("不再为空"));
        assert!(marker.is_file());
        std::fs::remove_dir_all(root).expect("remove isolated test directory");
    }
}
