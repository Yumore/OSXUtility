use crate::c_cleaner_uninstall::{SoftwareUninstallEntry, UninstallRiskKind};
use crate::error::AppError;

pub const FORCE_UNINSTALL_CRITICAL_BLOCK_MESSAGE: &str =
    "疑似 BitLocker、TPM 或磁盘加密关键组件，已禁止强力卸载。";

pub fn authorize_force_uninstall(
    application: &SoftwareUninstallEntry,
    risk_confirmation: &str,
) -> Result<(), AppError> {
    if application.registry_path.trim().is_empty() {
        return Err(AppError::new("卸载项缺少注册表身份，请重新扫描软件清单。"));
    }
    if application.risk_kind == UninstallRiskKind::Critical {
        return Err(AppError::new(FORCE_UNINSTALL_CRITICAL_BLOCK_MESSAGE));
    }
    if application.risk_kind != UninstallRiskKind::None
        && risk_confirmation != crate::c_cleaner_uninstall::RISKY_UNINSTALL_CONFIRMATION
    {
        return Err(AppError::new(format!(
            "强力卸载目标属于高风险软件，请输入 {} 确认。",
            crate::c_cleaner_uninstall::RISKY_UNINSTALL_CONFIRMATION
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{authorize_force_uninstall, FORCE_UNINSTALL_CRITICAL_BLOCK_MESSAGE};
    use crate::c_cleaner_uninstall::{
        SoftwareUninstallEntry, UninstallRiskKind, RISKY_UNINSTALL_CONFIRMATION,
    };

    fn application(risk_kind: UninstallRiskKind) -> SoftwareUninstallEntry {
        SoftwareUninstallEntry {
            name: "Example Editor".to_owned(),
            version: "1.0".to_owned(),
            install_date: String::new(),
            publisher: "Example Inc".to_owned(),
            estimated_size_bytes: None,
            system_component: false,
            windows_installer: false,
            direct_install_location: String::new(),
            install_location: r"C:\Apps\Example Editor".to_owned(),
            uninstall_command: String::new(),
            quiet_uninstall_command: String::new(),
            icon_path: String::new(),
            registry_path: r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Example"
                .to_owned(),
            last_used_ms: None,
            category: "用户".to_owned(),
            risk_kind,
            risk_reason: String::new(),
        }
    }

    #[test]
    fn force_uninstall_allows_regular_entries_and_requires_risk_phrase() {
        assert!(authorize_force_uninstall(&application(UninstallRiskKind::None), "").is_ok());
        assert!(authorize_force_uninstall(&application(UninstallRiskKind::Impact), "").is_err());
        assert!(authorize_force_uninstall(
            &application(UninstallRiskKind::System),
            RISKY_UNINSTALL_CONFIRMATION
        )
        .is_ok());
    }

    #[test]
    fn force_uninstall_blocks_critical_entries_and_missing_identity() {
        assert_eq!(
            authorize_force_uninstall(
                &application(UninstallRiskKind::Critical),
                RISKY_UNINSTALL_CONFIRMATION
            )
            .unwrap_err()
            .to_string(),
            FORCE_UNINSTALL_CRITICAL_BLOCK_MESSAGE
        );
        let mut missing_identity = application(UninstallRiskKind::None);
        missing_identity.registry_path.clear();
        assert!(authorize_force_uninstall(&missing_identity, "").is_err());
    }
}
