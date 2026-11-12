use app_core::kudu_software_updater::{
    SoftwarePackageManager, SoftwareUpdateCheckResult, SoftwareUpdateRequestItem,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageAction {
    Install,
    Uninstall,
}

impl PackageAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "Install",
            Self::Uninstall => "Uninstall",
        }
    }
}

pub fn scan(managers: &[SoftwarePackageManager]) -> Result<SoftwareUpdateCheckResult, String> {
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::kudu_software_updater::KuduSoftwareUpdaterProvider;
        if managers.is_empty() || managers.iter().any(|manager| !manager.is_windows_manager()) {
            return Err(
                "At least one supported Windows package manager must be selected.".to_owned(),
            );
        }
        let provider = app_platform_windows::WindowsKuduSoftwareUpdater::default();
        provider
            .check_for_updates(managers, &CancellationToken::default())
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = managers;
        Err("Windows package manager updates are available only on Windows.".to_owned())
    }
}

pub fn update(item: &SoftwareUpdateRequestItem) -> Result<String, String> {
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::kudu_software_updater::{
            validate_software_update_id, KuduSoftwareUpdaterProvider,
        };
        if !matches!(
            item.source.as_str(),
            "winget" | "msstore" | "choco" | "scoop" | "npm"
        ) || !validate_software_update_id(&item.id, &item.source)
        {
            return Err("Invalid Windows package ID or source.".to_owned());
        }
        let provider = app_platform_windows::WindowsKuduSoftwareUpdater::default();
        let result = provider
            .update_selected(&[item.clone()], &CancellationToken::default(), &mut |_| {})
            .map_err(|error| error.to_string())?;
        if result.failed > 0 {
            return Err(result
                .errors
                .first()
                .map(|error| error.reason.clone())
                .unwrap_or_else(|| "WinGet update failed.".to_owned()));
        }
        if result.succeeded != 1 {
            return Err("WinGet did not report a completed update.".to_owned());
        }
        Ok(format!("Updated {} via {}.", item.id, item.source))
    }
    #[cfg(not(windows))]
    {
        let _ = item;
        Err("Windows package updates are available only on Windows.".to_owned())
    }
}

pub fn package_action(
    action: PackageAction,
    item: &SoftwareUpdateRequestItem,
) -> Result<String, String> {
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::kudu_software_updater::validate_software_update_id;
        if !matches!(
            item.source.as_str(),
            "winget" | "msstore" | "choco" | "scoop" | "npm"
        ) || !validate_software_update_id(&item.id, &item.source)
        {
            return Err("Invalid Windows package ID or source.".to_owned());
        }
        let provider = app_platform_windows::WindowsKuduSoftwareUpdater::default();
        let result = match action {
            PackageAction::Install => provider.install_package(item, &CancellationToken::default()),
            PackageAction::Uninstall => {
                provider.uninstall_package(item, &CancellationToken::default())
            }
        };
        result.map_err(|error| error.to_string())?;
        Ok(format!(
            "{} {} via {}.",
            action.label(),
            item.id,
            item.source
        ))
    }
    #[cfg(not(windows))]
    {
        let _ = (action, item);
        Err("Windows package actions are available only on Windows.".to_owned())
    }
}
