use app_core::kudu_software_updater::{SoftwareUpdateCheckResult, SoftwareUpdateRequestItem};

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

pub fn update(item: &SoftwareUpdateRequestItem) -> Result<String, String> {
    #[cfg(windows)]
    {
        use app_core::cancellation::CancellationToken;
        use app_core::kudu_software_updater::{
            validate_software_update_id, KuduSoftwareUpdaterProvider,
        };
        if !matches!(item.source.as_str(), "winget" | "msstore")
            || !validate_software_update_id(&item.id, &item.source)
        {
            return Err("Invalid WinGet package ID.".to_owned());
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
        Ok(format!("Updated {}.", item.id))
    }
    #[cfg(not(windows))]
    {
        let _ = item;
        Err("WinGet is available only on Windows.".to_owned())
    }
}
