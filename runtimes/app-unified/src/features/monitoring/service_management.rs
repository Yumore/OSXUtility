use objc2::runtime::AnyClass;
use objc2_foundation::NSString;
use objc2_service_management::{SMAppService, SMAppServiceStatus};

const LEGACY_MENU_BAR_HELPER_ID: &str = "com.yumore.OSXUtility.MenuBarAgent";

pub(super) fn main_app_login_item_status() -> Result<SMAppServiceStatus, String> {
    ensure_app_service_available()?;
    let service = unsafe { SMAppService::mainAppService() };
    Ok(unsafe { service.status() })
}

pub(super) fn set_main_app_login_item_enabled(enabled: bool) -> Result<SMAppServiceStatus, String> {
    ensure_app_service_available()?;
    let service = unsafe { SMAppService::mainAppService() };
    let result = if enabled {
        unsafe { service.registerAndReturnError() }
    } else {
        unsafe { service.unregisterAndReturnError() }
    };
    result.map_err(|error| format!("ServiceManagement rejected login item change: {error:?}"))?;
    Ok(unsafe { service.status() })
}

pub(crate) fn with_main_app_login_item_unregistered<T>(
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    if AnyClass::get(c"SMAppService").is_none() {
        return operation();
    }

    let service = unsafe { SMAppService::mainAppService() };
    let status = unsafe { service.status() };
    let was_registered =
        status != SMAppServiceStatus::NotRegistered && status != SMAppServiceStatus::NotFound;
    if !was_registered {
        return operation();
    }

    unsafe { service.unregisterAndReturnError() }
        .map_err(|error| format!("ServiceManagement rejected login-item migration: {error:?}"))?;

    match operation() {
        Ok(value) => Ok(value),
        Err(operation_error) => match unsafe { service.registerAndReturnError() } {
            Ok(()) => Err(operation_error),
            Err(restore_error) => Err(format!(
                "{operation_error}; could not restore the previous ServiceManagement login item: {restore_error:?}"
            )),
        },
    }
}

pub(super) fn open_login_items_settings() -> Result<(), String> {
    ensure_app_service_available()?;
    unsafe { SMAppService::openSystemSettingsLoginItems() };
    Ok(())
}

fn ensure_app_service_available() -> Result<(), String> {
    if AnyClass::get(c"SMAppService").is_some() {
        Ok(())
    } else {
        Err("Login item controls require macOS 13 or later.".to_owned())
    }
}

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
