use crate::activity_task_handle::ActivityTaskHandle;

#[cfg(windows)]
pub(crate) fn after_task_completion(category: &str, activity_task_handle: ActivityTaskHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};

    if !is_legacy_cleanup_category(category) {
        return;
    }

    static WORKING_SET_TRIM_RUNNING: AtomicBool = AtomicBool::new(false);
    if WORKING_SET_TRIM_RUNNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    std::thread::spawn(move || {
        let result = unsafe {
            windows::Win32::System::ProcessStatus::EmptyWorkingSet(
                windows::Win32::System::Threading::GetCurrentProcess(),
            )
        };
        if !result.as_bool() {
            activity_task_handle.record_sampled_session_error(
                "Trim process working set",
                windows::core::Error::from_win32().to_string(),
                3,
            );
        }
        WORKING_SET_TRIM_RUNNING.store(false, Ordering::Release);
    });
}

#[cfg(windows)]
fn is_legacy_cleanup_category(category: &str) -> bool {
    [
        crate::language::Language::SimplifiedChinese,
        crate::language::Language::TraditionalChinese,
        crate::language::Language::English,
    ]
    .into_iter()
    .any(|language| {
        ["nav_cleanup", "nav_applications"]
            .into_iter()
            .any(|key| crate::language::text(language, key) == category)
    })
}

#[cfg(not(windows))]
pub(crate) fn after_task_completion(_category: &str, _activity_task_handle: ActivityTaskHandle) {}
