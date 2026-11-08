use app_core::kudu_software_updater::SoftwareUpdateCheckResult;

pub fn scan() -> Result<SoftwareUpdateCheckResult, String> {
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::kudu_software_updater::{
            KuduSoftwareUpdaterProvider, SoftwarePackageManager,
        };
        let provider = app_platform_windows::WindowsKuduSoftwareUpdater::default();
        provider
            .check_for_updates(
                &[SoftwarePackageManager::WinGet],
                &CancellationToken::default(),
            )
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("WinGet is available only on Windows.".to_owned())
    }
}
