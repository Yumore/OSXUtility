use app_core::error::AppError;
use app_core::platform::{PlatformInfo, PlatformSnapshot};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsPlatform;

impl PlatformInfo for WindowsPlatform {
    fn snapshot(&self) -> Result<PlatformSnapshot, AppError> {
        #[cfg(windows)]
        {
            let elevated = unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() };
            Ok(PlatformSnapshot {
                name: "Windows".to_owned(),
                supported: true,
                elevated,
            })
        }

        #[cfg(not(windows))]
        {
            Ok(PlatformSnapshot {
                name: std::env::consts::OS.to_owned(),
                supported: false,
                elevated: false,
            })
        }
    }
}
