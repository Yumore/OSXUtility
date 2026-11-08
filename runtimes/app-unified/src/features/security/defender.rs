use app_core::defender_status::DefenderStatus;

pub fn collect() -> DefenderStatus {
    #[cfg(windows)]
    {
        use app_core::defender_status::DefenderStatusProvider;
        app_platform_windows::WindowsDefenderStatus.collect()
    }
    #[cfg(not(windows))]
    {
        DefenderStatus::Unavailable {
            reason: "Microsoft Defender status is available only on Windows.".to_owned(),
        }
    }
}
