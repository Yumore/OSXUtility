#[cfg(windows)]
use app_core::kudu_startup::KuduStartupProvider;
use app_core::kudu_startup::{StartupBootTrace, StartupItem, StartupScanReport};

pub fn supported() -> bool {
    cfg!(windows)
}

pub fn scan() -> Result<StartupScanReport, String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.scan()
    }
    #[cfg(not(windows))]
    {
        Err("Startup management is not yet available on this platform.".to_owned())
    }
}

pub fn boot_trace() -> Result<StartupBootTrace, String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.boot_trace()
    }
    #[cfg(not(windows))]
    {
        Ok(StartupBootTrace::default())
    }
}

pub fn set_enabled(item: &StartupItem, enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.set_enabled(item, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = (item, enabled);
        Err("Startup management is not yet available on this platform.".to_owned())
    }
}

pub fn delete(item: &StartupItem) -> Result<(), String> {
    #[cfg(windows)]
    {
        use app_platform_windows::WindowsKuduStartup;
        WindowsKuduStartup.delete(item)
    }
    #[cfg(not(windows))]
    {
        let _ = item;
        Err("Startup management is not yet available on this platform.".to_owned())
    }
}
