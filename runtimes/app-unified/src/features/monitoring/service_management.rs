use objc2::runtime::AnyClass;
use objc2_foundation::NSString;
use objc2_service_management::{SMAppService, SMAppServiceStatus};

const LEGACY_MENU_BAR_HELPER_ID: &str = "com.yumore.OSXUtility.MenuBarAgent";

pub(super) fn unregister_legacy_menu_bar_login_item() -> Result<bool, String> {
    if AnyClass::get(c"SMAppService").is_none() {
        return Ok(false);
    }

    let identifier = NSString::from_str(LEGACY_MENU_BAR_HELPER_ID);
    let service = unsafe { SMAppService::loginItemServiceWithIdentifier(&identifier) };
    let status = unsafe { service.status() };
    if status == SMAppServiceStatus::NotRegistered || status == SMAppServiceStatus::NotFound {
        return Ok(false);
    }

    unsafe { service.unregisterAndReturnError() }
        .map(|()| true)
        .map_err(|error| format!("ServiceManagement rejected unregistration: {error:?}"))
}
