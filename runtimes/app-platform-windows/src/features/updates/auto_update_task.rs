use app_core::auto_update_task::{
    task_definition_xml, AUTO_UPDATE_TASK_NAME, LEGACY_AUTO_UPDATE_TASK_NAME,
};
use app_core::error::AppError;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsAutoUpdateTaskManager;

impl WindowsAutoUpdateTaskManager {
    pub fn register_current_executable(&self) -> Result<String, AppError> {
        ensure_administrator()?;
        register_after_task_snapshot(
            query_auto_update_task_snapshot,
            || {
                let executable = std::env::current_exe()
                    .map_err(|error| AppError::new(format!("无法确定当前程序路径：{error}")))?;
                let local_date = current_local_date()?;
                let xml = task_definition_xml(&executable, &local_date)?;
                create_task(&xml)
            },
            || delete_task(LEGACY_AUTO_UPDATE_TASK_NAME),
        )?;
        Ok(format!(
            "每日自动更新任务已注册：{AUTO_UPDATE_TASK_NAME}；每天 03:00 以 SYSTEM 身份运行 UpdateDefinitions。"
        ))
    }

    pub fn unregister(&self) -> Result<String, AppError> {
        ensure_administrator()?;
        let existing_tasks = query_auto_update_task_snapshot()?;
        let mut removed = Vec::new();
        for task_name in [AUTO_UPDATE_TASK_NAME, LEGACY_AUTO_UPDATE_TASK_NAME] {
            if has_root_task(&existing_tasks, task_name) {
                delete_task(task_name)?;
                removed.push(task_name);
            }
        }
        if removed.is_empty() {
            Ok("新旧每日自动更新任务均不存在，无需移除。".to_owned())
        } else {
            Ok(format!("已移除每日自动更新任务：{}。", removed.join("、")))
        }
    }
}

fn register_after_task_snapshot(
    query_snapshot: impl FnOnce() -> Result<Vec<String>, AppError>,
    register_new_task: impl FnOnce() -> Result<(), AppError>,
    remove_legacy_task: impl FnOnce() -> Result<(), AppError>,
) -> Result<(), AppError> {
    let existing_tasks = query_snapshot()?;
    register_new_task()?;
    if has_root_task(&existing_tasks, LEGACY_AUTO_UPDATE_TASK_NAME) {
        remove_legacy_task()?;
    }
    Ok(())
}

#[cfg(windows)]
fn create_task(xml: &str) -> Result<(), AppError> {
    super::kudu_task_scheduler::register_system_task_xml(&format!("\\{AUTO_UPDATE_TASK_NAME}"), xml)
        .map_err(AppError::new)
}

#[cfg(not(windows))]
fn create_task(_xml: &str) -> Result<(), AppError> {
    Err(AppError::new("自动更新计划任务仅支持 Windows。"))
}

#[cfg(windows)]
fn current_local_date() -> Result<String, AppError> {
    use windows::Win32::System::SystemInformation::GetLocalTime;

    let local_time = unsafe { GetLocalTime() };
    Ok(format!(
        "{:04}-{:02}-{:02}",
        local_time.wYear, local_time.wMonth, local_time.wDay
    ))
}

#[cfg(not(windows))]
fn current_local_date() -> Result<String, AppError> {
    Err(AppError::new("自动更新计划任务仅支持 Windows。"))
}

#[cfg(windows)]
fn ensure_administrator() -> Result<(), AppError> {
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        Ok(())
    } else {
        Err(AppError::new(
            "注册或移除 SYSTEM 计划任务需要以管理员身份运行。",
        ))
    }
}

#[cfg(not(windows))]
fn ensure_administrator() -> Result<(), AppError> {
    Err(AppError::new("自动更新计划任务仅支持 Windows。"))
}

#[cfg(windows)]
fn query_auto_update_task_snapshot() -> Result<Vec<String>, AppError> {
    let mut existing_tasks = Vec::new();
    for task_name in [AUTO_UPDATE_TASK_NAME, LEGACY_AUTO_UPDATE_TASK_NAME] {
        let task_path = format!("\\{task_name}");
        if super::kudu_task_scheduler::task_exists(&task_path).map_err(AppError::new)? {
            existing_tasks.push(format!("\\{task_name}"));
        }
    }
    Ok(existing_tasks)
}

#[cfg(not(windows))]
fn query_auto_update_task_snapshot() -> Result<Vec<String>, AppError> {
    Err(AppError::new("自动更新计划任务仅支持 Windows。"))
}

fn has_root_task(task_names: &[String], task_name: &str) -> bool {
    let expected = format!("\\{task_name}");
    task_names
        .iter()
        .any(|registered| registered.eq_ignore_ascii_case(&expected))
}

#[cfg(not(windows))]
fn delete_task(_task_name: &str) -> Result<(), AppError> {
    Err(AppError::new("自动更新计划任务仅支持 Windows。"))
}

#[cfg(windows)]
fn delete_task(task_name: &str) -> Result<(), AppError> {
    super::kudu_task_scheduler::delete_task_path(&format!("\\{task_name}")).map_err(AppError::new)
}

#[cfg(test)]
mod tests {
    use super::register_after_task_snapshot;
    use app_core::error::AppError;
    use std::cell::RefCell;

    #[test]
    fn task_snapshot_failure_blocks_registration_and_cleanup() {
        let events = RefCell::new(Vec::new());
        let result = register_after_task_snapshot(
            || {
                events.borrow_mut().push("query");
                Err(AppError::new("query failed"))
            },
            || {
                events.borrow_mut().push("register");
                Ok(())
            },
            || {
                events.borrow_mut().push("remove legacy");
                Ok(())
            },
        );

        assert_eq!(result.unwrap_err().to_string(), "query failed");
        assert_eq!(*events.borrow(), vec!["query"]);
    }

    #[test]
    fn registration_uses_snapshot_before_registering_and_removing_legacy_task() {
        let events = RefCell::new(Vec::new());
        let result = register_after_task_snapshot(
            || {
                events.borrow_mut().push("query");
                Ok(vec!["\\DefenderMaintenanceAutoUpdate".to_owned()])
            },
            || {
                events.borrow_mut().push("register");
                Ok(())
            },
            || {
                events.borrow_mut().push("remove legacy");
                Ok(())
            },
        );

        assert!(result.is_ok());
        assert_eq!(*events.borrow(), vec!["query", "register", "remove legacy"]);
    }

    #[test]
    fn task_names_keep_legacy_cleanup_compatibility() {
        assert_eq!(
            app_core::auto_update_task::AUTO_UPDATE_TASK_NAME,
            "AntiDefenderAutoUpdate"
        );
        assert_eq!(
            app_core::auto_update_task::LEGACY_AUTO_UPDATE_TASK_NAME,
            "DefenderMaintenanceAutoUpdate"
        );
    }
}
