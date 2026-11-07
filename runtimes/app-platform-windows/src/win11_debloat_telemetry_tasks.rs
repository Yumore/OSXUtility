use app_core::error::AppError;
#[cfg(windows)]
use app_core::win11_debloat_telemetry_tasks::{
    capture_win11_debloat_telemetry_task_snapshot as capture_snapshot,
    disable_win11_debloat_telemetry_tasks as disable_tasks,
    ensure_win11_debloat_telemetry_task_snapshot_current as ensure_snapshot_current,
};
#[cfg(any(windows, test))]
use app_core::win11_debloat_telemetry_tasks::{
    restore_win11_debloat_telemetry_tasks as restore_tasks, Win11DebloatTelemetryTaskAccess,
    Win11DebloatTelemetryTaskStatus,
};
use app_core::win11_debloat_telemetry_tasks::{
    validate_win11_debloat_telemetry_task_snapshot, Win11DebloatTelemetryTaskSnapshot,
    WIN11_DEBLOAT_TELEMETRY_TASKS,
};

pub fn capture_win11_debloat_telemetry_task_states(
) -> Result<Vec<Win11DebloatTelemetryTaskSnapshot>, AppError> {
    #[cfg(windows)]
    {
        let mut scheduler = WindowsTaskScheduler::connect()?;
        capture_snapshot(&mut scheduler)
    }
    #[cfg(not(windows))]
    {
        Err(AppError::new(
            "Win11Debloat 遥测计划任务快照仅支持 Windows。",
        ))
    }
}

pub fn ensure_win11_debloat_telemetry_task_states_current(
    expected: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<(), AppError> {
    validate_win11_debloat_telemetry_task_snapshot(expected)?;
    #[cfg(windows)]
    {
        let mut scheduler = WindowsTaskScheduler::connect()?;
        ensure_snapshot_current(&mut scheduler, expected)
    }
    #[cfg(not(windows))]
    {
        Err(AppError::new(
            "Win11Debloat 遥测计划任务操作仅支持 Windows。",
        ))
    }
}

pub fn disable_win11_debloat_telemetry_task_states(
    expected: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<(), AppError> {
    validate_win11_debloat_telemetry_task_snapshot(expected)?;
    #[cfg(windows)]
    {
        let mut scheduler = WindowsTaskScheduler::connect()?;
        disable_tasks(&mut scheduler, expected)
    }
    #[cfg(not(windows))]
    {
        Err(AppError::new(
            "Win11Debloat 遥测计划任务操作仅支持 Windows。",
        ))
    }
}

pub fn restore_win11_debloat_telemetry_task_states(
    original: &[Win11DebloatTelemetryTaskSnapshot],
    current: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<usize, AppError> {
    validate_win11_debloat_telemetry_task_snapshot(original)?;
    validate_win11_debloat_telemetry_task_snapshot(current)?;
    #[cfg(windows)]
    {
        let mut scheduler = WindowsTaskScheduler::connect()?;
        restore_tasks_with_access(&mut scheduler, original, current)
    }
    #[cfg(not(windows))]
    {
        Err(AppError::new(
            "Win11Debloat 遥测计划任务操作仅支持 Windows。",
        ))
    }
}

#[cfg(any(windows, test))]
fn restore_tasks_with_access<A: Win11DebloatTelemetryTaskAccess>(
    access: &mut A,
    original: &[Win11DebloatTelemetryTaskSnapshot],
    current: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<usize, AppError> {
    restore_tasks(access, original, current)
}

#[cfg(windows)]
struct WindowsTaskScheduler {
    _apartment: TaskSchedulerComApartment,
    service: windows::Win32::System::TaskScheduler::ITaskService,
}

#[cfg(windows)]
impl WindowsTaskScheduler {
    fn connect() -> Result<Self, AppError> {
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        };
        use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};

        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .map_err(|error| AppError::new(format!("初始化任务计划程序 COM 失败：{error}")))?;
        let apartment = TaskSchedulerComApartment;
        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
                .map_err(|error| AppError::new(format!("连接任务计划程序失败：{error}")))?;
        let empty = super::kudu_startup::empty_variant();
        unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) }
            .map_err(|error| AppError::new(format!("连接本机任务计划程序失败：{error}")))?;
        Ok(Self {
            _apartment: apartment,
            service,
        })
    }

    fn registered_task(
        &self,
        task_path: &str,
        task_name: &str,
    ) -> Result<Option<windows::Win32::System::TaskScheduler::IRegisteredTask>, String> {
        use windows::core::BSTR;
        if !is_allowlisted_task(task_path, task_name) {
            return Err("遥测计划任务不在固定白名单中。".to_owned());
        }
        let folder_path = task_path.trim_end_matches('\\');
        let folder = match unsafe { self.service.GetFolder(&BSTR::from(folder_path)) } {
            Ok(folder) => folder,
            Err(error) if is_missing_scheduler_object(error.code().0) => return Ok(None),
            Err(error) => return Err(format!("打开计划任务目录失败：{error}")),
        };
        let task = match unsafe { folder.GetTask(&BSTR::from(task_name)) } {
            Ok(task) => task,
            Err(error) if is_missing_scheduler_object(error.code().0) => return Ok(None),
            Err(error) => return Err(format!("读取计划任务失败：{error}")),
        };
        let actual_path = unsafe { task.Path() }
            .map_err(|error| format!("读取计划任务路径失败：{error}"))?
            .to_string();
        let expected_path = format!("{task_path}{task_name}");
        if !actual_path.eq_ignore_ascii_case(&expected_path) {
            return Err("计划任务路径与固定白名单不匹配。".to_owned());
        }
        Ok(Some(task))
    }
}

#[cfg(windows)]
impl Win11DebloatTelemetryTaskAccess for WindowsTaskScheduler {
    fn read_status(
        &mut self,
        task_path: &str,
        task_name: &str,
    ) -> Result<Win11DebloatTelemetryTaskStatus, String> {
        let Some(task) = self.registered_task(task_path, task_name)? else {
            return Ok(Win11DebloatTelemetryTaskStatus::Missing);
        };
        let enabled = unsafe { task.Enabled() }
            .map_err(|error| format!("读取计划任务启用状态失败：{error}"))?;
        Ok(if enabled.as_bool() {
            Win11DebloatTelemetryTaskStatus::Enabled
        } else {
            Win11DebloatTelemetryTaskStatus::Disabled
        })
    }

    fn set_enabled(
        &mut self,
        task_path: &str,
        task_name: &str,
        enabled: bool,
    ) -> Result<(), String> {
        use windows::Win32::Foundation::VARIANT_BOOL;
        let Some(task) = self.registered_task(task_path, task_name)? else {
            return Err("计划任务在状态复核后已不存在。".to_owned());
        };
        unsafe { task.SetEnabled(VARIANT_BOOL(if enabled { -1 } else { 0 })) }.map_err(|error| {
            format!(
                "{}计划任务失败：{error}",
                if enabled { "启用" } else { "禁用" }
            )
        })
    }
}

fn is_allowlisted_task(task_path: &str, task_name: &str) -> bool {
    WIN11_DEBLOAT_TELEMETRY_TASKS.iter().any(|task| {
        task.task_path.eq_ignore_ascii_case(task_path)
            && task.task_name.eq_ignore_ascii_case(task_name)
    })
}

fn is_missing_scheduler_object(hresult: i32) -> bool {
    matches!(
        hresult as u32,
        0x8007_0002 // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
            | 0x8007_0003 // HRESULT_FROM_WIN32(ERROR_PATH_NOT_FOUND)
    )
}

#[cfg(windows)]
struct TaskSchedulerComApartment;

#[cfg(windows)]
impl Drop for TaskSchedulerComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::restore_tasks_with_access;
    use super::{is_allowlisted_task, is_missing_scheduler_object};
    use app_core::win11_debloat_telemetry_tasks::{
        Win11DebloatTelemetryTaskAccess, Win11DebloatTelemetryTaskSnapshot as Snapshot,
        Win11DebloatTelemetryTaskStatus as Status, WIN11_DEBLOAT_TELEMETRY_TASKS,
    };

    struct FakeScheduler {
        states: Vec<Status>,
        fail_enable: bool,
        fail_verify_after_enable: bool,
        has_enabled: bool,
    }

    impl Win11DebloatTelemetryTaskAccess for FakeScheduler {
        fn read_status(&mut self, task_path: &str, task_name: &str) -> Result<Status, String> {
            if self.fail_verify_after_enable && self.has_enabled {
                return Err("simulated verification failure".to_owned());
            }
            let index = WIN11_DEBLOAT_TELEMETRY_TASKS
                .iter()
                .position(|task| {
                    task.task_path.eq_ignore_ascii_case(task_path)
                        && task.task_name.eq_ignore_ascii_case(task_name)
                })
                .ok_or_else(|| "outside fixed allowlist".to_owned())?;
            Ok(self.states[index])
        }

        fn set_enabled(
            &mut self,
            task_path: &str,
            task_name: &str,
            enabled: bool,
        ) -> Result<(), String> {
            if enabled && self.fail_enable {
                return Err("simulated enable failure".to_owned());
            }
            let index = WIN11_DEBLOAT_TELEMETRY_TASKS
                .iter()
                .position(|task| {
                    task.task_path.eq_ignore_ascii_case(task_path)
                        && task.task_name.eq_ignore_ascii_case(task_name)
                })
                .ok_or_else(|| "outside fixed allowlist".to_owned())?;
            self.states[index] = if enabled {
                Status::Enabled
            } else {
                Status::Disabled
            };
            self.has_enabled |= enabled;
            Ok(())
        }
    }

    fn one_enabled_original_snapshot() -> Vec<Snapshot> {
        WIN11_DEBLOAT_TELEMETRY_TASKS
            .iter()
            .enumerate()
            .map(|(index, task)| Snapshot {
                task_path: task.task_path.to_owned(),
                task_name: task.task_name.to_owned(),
                status: if index == 0 {
                    Status::Enabled
                } else {
                    Status::Disabled
                },
            })
            .collect()
    }

    fn all_disabled_snapshot() -> Vec<Snapshot> {
        WIN11_DEBLOAT_TELEMETRY_TASKS
            .iter()
            .map(|task| Snapshot {
                task_path: task.task_path.to_owned(),
                task_name: task.task_name.to_owned(),
                status: Status::Disabled,
            })
            .collect()
    }

    #[test]
    fn platform_adapter_rejects_paths_and_names_outside_the_frozen_catalog() {
        assert!(is_allowlisted_task(
            r"\Microsoft\Windows\Application Experience\",
            "Microsoft Compatibility Appraiser"
        ));
        assert!(!is_allowlisted_task(
            r"\Microsoft\Windows\Application Experience\",
            "arbitrary-task"
        ));
        assert!(!is_allowlisted_task(
            r"\Microsoft\Windows\Application Experience\..\",
            "Microsoft Compatibility Appraiser"
        ));
    }

    #[test]
    fn only_file_and_folder_not_found_errors_are_missing_objects() {
        assert!(is_missing_scheduler_object(0x8007_0002u32 as i32));
        assert!(is_missing_scheduler_object(0x8007_0003u32 as i32));
        assert!(!is_missing_scheduler_object(0x8004_130fu32 as i32));
        assert!(!is_missing_scheduler_object(0x8004_1321u32 as i32));
        assert!(!is_missing_scheduler_object(0x8004_1315u32 as i32));
    }

    #[test]
    fn platform_restore_propagates_task_enable_failure() {
        let original = one_enabled_original_snapshot();
        let current = all_disabled_snapshot();
        let mut scheduler = FakeScheduler {
            states: vec![Status::Disabled; WIN11_DEBLOAT_TELEMETRY_TASKS.len()],
            fail_enable: true,
            fail_verify_after_enable: false,
            has_enabled: false,
        };

        let error = restore_tasks_with_access(&mut scheduler, &original, &current)
            .expect_err("platform adapter must not swallow enable failures");

        assert!(error.to_string().contains("遥测任务恢复部分失败"));
        assert!(error.to_string().contains("启用"));
    }

    #[test]
    fn platform_restore_propagates_post_enable_verification_failure() {
        let original = one_enabled_original_snapshot();
        let current = all_disabled_snapshot();
        let mut scheduler = FakeScheduler {
            states: vec![Status::Disabled; WIN11_DEBLOAT_TELEMETRY_TASKS.len()],
            fail_enable: false,
            fail_verify_after_enable: true,
            has_enabled: false,
        };

        let error = restore_tasks_with_access(&mut scheduler, &original, &current)
            .expect_err("platform adapter must not swallow verification failures");

        assert!(error.to_string().contains("遥测任务恢复部分失败"));
        assert!(error.to_string().contains("验证"));
        assert_eq!(scheduler.states[0], Status::Enabled);
    }
}
