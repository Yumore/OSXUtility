use app_core::kudu_restore_point::{
    validate_restore_point_description, KuduRestorePointProvider, KuduRestorePointResult,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduRestorePoint;

impl KuduRestorePointProvider for WindowsKuduRestorePoint {
    fn create_restore_point(&self, description: &str) -> KuduRestorePointResult {
        #[cfg(windows)]
        {
            create_windows_restore_point(description)
        }
        #[cfg(not(windows))]
        {
            let _ = description;
            failure("System restore points are only available on Windows.")
        }
    }
}

#[cfg(windows)]
fn create_windows_restore_point(description: &str) -> KuduRestorePointResult {
    if !crate::win11_debloat_start_menu::is_elevated() {
        return failure("Administrator privileges required to create a restore point.");
    }
    if let Err(error) = validate_restore_point_description(description) {
        return failure(&error);
    }
    match crate::create_system_restore_point(description) {
        Ok(()) => KuduRestorePointResult {
            success: true,
            error: None,
        },
        Err(error) => failure(&error.to_string()),
    }
}

fn failure(message: &str) -> KuduRestorePointResult {
    KuduRestorePointResult {
        success: false,
        error: Some(message.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::failure;

    #[test]
    fn failure_result_keeps_the_legacy_success_and_error_shape() {
        let result = failure("Administrator privileges required.");
        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("Administrator privileges required.")
        );
    }
}
