#[cfg(windows)]
use crate::appx_deployment::WinRtGuard;
use app_core::cancellation::CancellationToken;
pub use app_core::win11_debloat::{
    Win11DebloatAppRemovalResult as Win11DebloatAppxRemovalResult, Win11DebloatAppRemovalScope,
    Win11DebloatAppRemovalStatus as Win11DebloatAppxRemovalStatus,
    WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION,
};

pub const WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION: &str = WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION;
pub const WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION: &str =
    app_core::win11_debloat::WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION;
pub const KUDU_BLOATWARE_REMOVE_CONFIRMATION: &str =
    app_core::kudu_debloater::REMOVE_CONFIRMATION_PHRASE;
pub const KUDU_BLOATWARE_PROVISIONED_REMOVE_CONFIRMATION: &str =
    app_core::kudu_debloater::REMOVE_PROVISIONED_CONFIRMATION_PHRASE;
const MAX_SELECTED_APP_IDS: usize = 166;

pub fn remove_selected_kudu_bloatware_appx_apps(
    package_names: &[String],
    confirmed: bool,
    confirmation_phrase: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    remove_selected_kudu_bloatware_appx_apps_with_progress(
        package_names,
        confirmed,
        confirmation_phrase,
        cancellation,
        &|_| {},
    )
}

pub fn remove_selected_kudu_bloatware_appx_apps_with_progress(
    package_names: &[String],
    confirmed: bool,
    confirmation_phrase: &str,
    cancellation: &CancellationToken,
    progress: &dyn Fn(app_core::kudu_debloater::KuduBloatwareProgress),
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    remove_selected_kudu_bloatware_appx_apps_with_options_and_progress(
        package_names,
        confirmed,
        confirmation_phrase,
        false,
        "",
        cancellation,
        progress,
    )
}

pub fn remove_selected_kudu_bloatware_appx_apps_with_options_and_progress(
    package_names: &[String],
    confirmed: bool,
    confirmation_phrase: &str,
    remove_provisioned: bool,
    provisioned_confirmation_phrase: &str,
    cancellation: &CancellationToken,
    progress: &dyn Fn(app_core::kudu_debloater::KuduBloatwareProgress),
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    if !confirmed || confirmation_phrase != KUDU_BLOATWARE_REMOVE_CONFIRMATION {
        return Err("Kudu 应用移除需要勾选确认并输入完整确认短语。".to_owned());
    }
    if remove_provisioned
        && provisioned_confirmation_phrase != KUDU_BLOATWARE_PROVISIONED_REMOVE_CONFIRMATION
    {
        return Err("移除 Windows 映像预配应用需要单独输入完整确认短语。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("Kudu 应用移除已取消。".to_owned());
    }

    #[cfg(windows)]
    {
        let installed_names = list_current_user_win11_debloat_appx_names()?;
        let package_names =
            app_core::kudu_debloater::validate_selected_packages(&installed_names, package_names)?;
        let mut results = remove_current_user_appx_packages_with_progress(
            &package_names,
            cancellation,
            progress,
        )?;
        if remove_provisioned {
            let total = results.len();
            for (index, result) in results.iter_mut().enumerate() {
                if !matches!(
                    result.status,
                    Win11DebloatAppxRemovalStatus::Removed
                        | Win11DebloatAppxRemovalStatus::AlreadyAbsent
                ) {
                    continue;
                }
                if cancellation.is_cancelled() {
                    result
                        .message
                        .push_str(" 收到停止请求，Windows 映像预配包未处理。");
                    continue;
                }
                progress(app_core::kudu_debloater::KuduBloatwareProgress {
                    current: index + 1,
                    total,
                    package_name: result.app_id.clone(),
                    status:
                        app_core::kudu_debloater::KuduBloatwareProgressStatus::RemovingProvisioned,
                });
                match remove_provisioned_kudu_appx_packages(&result.app_id, cancellation) {
                    Ok(0) => {
                        result.message.push_str(" Windows 映像中未发现同名预配包。");
                        progress(app_core::kudu_debloater::KuduBloatwareProgress {
                            current: index + 1,
                            total,
                            package_name: result.app_id.clone(),
                            status:
                                app_core::kudu_debloater::KuduBloatwareProgressStatus::AlreadyAbsent,
                        });
                    }
                    Ok(removed) => {
                        result.message.push_str(&format!(
                            " 已从 Windows 映像移除并复核 {removed} 个预配包。"
                        ));
                        progress(app_core::kudu_debloater::KuduBloatwareProgress {
                            current: index + 1,
                            total,
                            package_name: result.app_id.clone(),
                            status: app_core::kudu_debloater::KuduBloatwareProgressStatus::ProvisionedRemoved,
                        });
                    }
                    Err(error) => {
                        result
                            .message
                            .push_str(&format!(" Windows 映像预配包未能全部移除：{error}"));
                        progress(app_core::kudu_debloater::KuduBloatwareProgress {
                            current: index + 1,
                            total,
                            package_name: result.app_id.clone(),
                            status: app_core::kudu_debloater::KuduBloatwareProgressStatus::Failed,
                        });
                    }
                }
            }
        } else {
            for result in &mut results {
                result
                    .message
                    .push_str(" Windows 映像中的预配包未更改；当前操作仅移除当前用户包。");
            }
        }
        Ok(results)
    }
    #[cfg(not(windows))]
    {
        let _ = (
            package_names,
            progress,
            remove_provisioned,
            provisioned_confirmation_phrase,
        );
        Err("Kudu AppX 应用移除仅支持 Windows。".to_owned())
    }
}

pub fn list_current_user_win11_debloat_appx_names(
) -> Result<std::collections::BTreeSet<String>, String> {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Management::Deployment::PackageManager;
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .map_err(|error| format!("初始化 Windows Runtime 失败：{error}"))?;
        let _runtime = WinRtGuard;
        let manager =
            PackageManager::new().map_err(|error| format!("创建 AppX 管理器失败：{error}"))?;
        let packages = manager
            .FindPackagesByUserSecurityId(&HSTRING::from(""))
            .map_err(|error| format!("查询当前用户 AppX 包失败：{error}"))?;
        let mut names = std::collections::BTreeSet::new();
        for package in packages {
            let identity = package
                .Id()
                .map_err(|error| format!("读取 AppX 包身份失败：{error}"))?;
            let name = identity
                .Name()
                .map_err(|error| format!("读取 AppX 包名失败：{error}"))?;
            names.insert(name.to_string().to_ascii_lowercase());
        }
        Ok(names)
    }
    #[cfg(not(windows))]
    {
        Err("Win11Debloat AppX 已安装清单仅支持 Windows 当前用户。".to_owned())
    }
}

pub fn remove_selected_win11_debloat_widgets(
    confirmed: bool,
    confirmation_phrase: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    if !confirmed || confirmation_phrase != WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION {
        return Err("移除 Win11Debloat Widgets 组件需要勾选确认并输入完整确认短语。".to_owned());
    }
    let app_ids = app_core::win11_debloat::WIN11_DEBLOAT_WIDGET_APP_IDS
        .iter()
        .map(|app_id| (*app_id).to_owned())
        .collect::<Vec<_>>();
    remove_selected_win11_debloat_appx_apps(
        &app_ids,
        true,
        WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
        cancellation,
    )
}

pub fn remove_selected_win11_debloat_appx_apps(
    app_ids: &[String],
    confirmed: bool,
    confirmation_phrase: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    remove_selected_win11_debloat_appx_apps_for_scope(
        app_ids,
        Win11DebloatAppRemovalScope::CurrentUser,
        confirmed,
        confirmation_phrase,
        cancellation,
    )
}

pub fn remove_selected_win11_debloat_appx_apps_for_scope(
    app_ids: &[String],
    scope: Win11DebloatAppRemovalScope,
    confirmed: bool,
    confirmation_phrase: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    if !confirmed || confirmation_phrase != WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION {
        return Err("移除 Win11Debloat AppX 应用需要勾选确认并输入完整确认短语。".to_owned());
    }
    if app_ids.is_empty() || app_ids.len() > MAX_SELECTED_APP_IDS {
        return Err("所选 AppX 应用数量必须介于 1 和 166 项之间。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("Win11Debloat AppX 移除已取消。".to_owned());
    }

    let resources = crate::WindowsWin11DebloatCatalog
        .load()
        .map_err(|error| error.to_string())?;
    let mut unique_ids = std::collections::BTreeSet::new();
    for app_id in app_ids {
        if app_id.trim().is_empty()
            || app_id.len() > 256
            || !unique_ids.insert(app_id.to_ascii_lowercase())
        {
            return Err("Win11Debloat AppX 应用 ID 为空、过长或重复。".to_owned());
        }
        let allowed = resources.apps.apps.iter().any(|app| {
            app.removal_method == "Appx"
                && app.app_ids.iter().any(|catalog_id| catalog_id == app_id)
        });
        if !allowed {
            return Err(format!(
                "应用 ID {app_id} 不在冻结版 Win11Debloat AppX 目录中。"
            ));
        }
    }

    #[cfg(windows)]
    {
        match scope {
            Win11DebloatAppRemovalScope::CurrentUser => {
                remove_current_user_appx_packages(app_ids, cancellation)
            }
            Win11DebloatAppRemovalScope::AllUsers => {
                remove_all_user_appx_packages(app_ids, cancellation)
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app_ids, scope, cancellation);
        Err("Win11Debloat AppX 应用移除仅支持 Windows。".to_owned())
    }
}

#[cfg(windows)]
fn remove_all_user_appx_packages(
    app_ids: &[String],
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    use windows::Management::Deployment::PackageManager;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    if !crate::win11_debloat_start_menu::is_elevated() {
        return Err("AllUsers AppX 移除需要以管理员身份运行。".to_owned());
    }

    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Runtime 失败：{error}"))?;
    let _runtime = WinRtGuard;
    let manager =
        PackageManager::new().map_err(|error| format!("创建 AppX 管理器失败：{error}"))?;

    // Inventory both scopes before making changes. If either inventory is incomplete,
    // fail closed instead of removing only half of an AllUsers request.
    let installed = all_user_appx_package_full_names(&manager, app_ids)?;
    let provisioned = all_user_appx_provisioned_families(&manager, app_ids)?;
    let mut states = app_ids
        .iter()
        .map(|app_id| AllUserAppxRemovalState {
            app_id: app_id.clone(),
            installed_targets: installed
                .get(&app_id.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default(),
            provisioned_targets: provisioned
                .get(&app_id.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default(),
            ..AllUserAppxRemovalState::default()
        })
        .collect::<Vec<_>>();

    // AppX removal operations cannot be reliably interrupted once submitted.
    // Honor cancellation only between AppIds and wait for the active AppId to finish.
    for state in &mut states {
        if cancellation.is_cancelled() {
            state.cancelled = true;
            continue;
        }
        for full_name in &state.installed_targets {
            match remove_all_user_appx_package_full_name(&manager, full_name) {
                Ok(()) => state.removed_installed += 1,
                Err(error) => state
                    .errors
                    .push(format!("全用户已安装包 {full_name}：{error}")),
            }
        }
        for family_name in &state.provisioned_targets {
            match deprovision_all_user_appx_family(&manager, family_name) {
                Ok(()) => state.removed_provisioned += 1,
                Err(error) => state
                    .errors
                    .push(format!("新用户预配包族 {family_name}：{error}")),
            }
        }
    }

    // Verify both scopes once after all attempted IDs instead of rescanning the
    // complete device package inventory for every selected AppId.
    let remaining_installed = all_user_appx_package_full_names(&manager, app_ids);
    let remaining_provisioned = all_user_appx_provisioned_families(&manager, app_ids);
    let mut results = Vec::with_capacity(app_ids.len());
    for mut state in states {
        if state.cancelled {
            results.push(result(
                &state.app_id,
                0,
                Win11DebloatAppxRemovalStatus::Cancelled,
                "收到停止请求；此 AppId 尚未启动移除。",
            ));
            continue;
        }

        let installed_remaining = match &remaining_installed {
            Ok(packages) => packages
                .get(&state.app_id.to_ascii_lowercase())
                .map_or(0, |packages| packages.len()),
            Err(error) => {
                state
                    .errors
                    .push(format!("全用户已安装包复核失败：{error}"));
                0
            }
        };
        let provisioned_remaining = match &remaining_provisioned {
            Ok(packages) => packages
                .get(&state.app_id.to_ascii_lowercase())
                .map_or(0, |packages| packages.len()),
            Err(error) => {
                state.errors.push(format!("新用户预配包复核失败：{error}"));
                0
            }
        };
        if installed_remaining > 0 {
            state.errors.push(format!(
                "全用户已安装包仍残留 {installed_remaining} 个唯一 PackageFullName。"
            ));
        }
        if provisioned_remaining > 0 {
            state.errors.push(format!(
                "新用户预配包仍残留 {provisioned_remaining} 个唯一 PackageFamilyName。"
            ));
        }

        let removed = state.removed_installed + state.removed_provisioned;
        let status = if !state.errors.is_empty() {
            Win11DebloatAppxRemovalStatus::Failed
        } else if removed == 0 {
            Win11DebloatAppxRemovalStatus::AlreadyAbsent
        } else {
            Win11DebloatAppxRemovalStatus::Removed
        };
        let mut message = format!(
            "全用户已安装包：匹配 {} 个唯一 PackageFullName，移除 {} 个，复核残留 {} 个；新用户预配包：匹配 {} 个唯一 PackageFamilyName，解除预配 {} 个，复核残留 {} 个。",
            state.installed_targets.len(),
            state.removed_installed,
            installed_remaining,
            state.provisioned_targets.len(),
            state.removed_provisioned,
            provisioned_remaining,
        );
        if cancellation.is_cancelled() {
            message.push_str(" 收到停止请求；此 AppId 已启动的移除操作均已等待完成。");
        }
        if !state.errors.is_empty() {
            message.push_str(" 错误：");
            message.push_str(&state.errors.join("；"));
        }
        results.push(result(&state.app_id, removed, status, &message));
    }
    Ok(results)
}

#[cfg(windows)]
#[derive(Default)]
struct AllUserAppxRemovalState {
    app_id: String,
    installed_targets: std::collections::BTreeSet<String>,
    provisioned_targets: std::collections::BTreeSet<String>,
    removed_installed: usize,
    removed_provisioned: usize,
    errors: Vec<String>,
    cancelled: bool,
}

#[cfg(windows)]
fn all_user_appx_package_full_names(
    manager: &windows::Management::Deployment::PackageManager,
    app_ids: &[String],
) -> Result<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>, String> {
    const MAX_ALL_USER_APPX_PACKAGES: usize = 100_000;
    let mut matches = app_ids
        .iter()
        .map(|app_id| {
            (
                app_id.to_ascii_lowercase(),
                std::collections::BTreeSet::new(),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let packages = manager
        .FindPackages()
        .map_err(|error| format!("枚举所有用户已安装 AppX 包失败：{error}"))?;
    let mut scanned = 0;
    for package in packages {
        scanned += 1;
        if scanned > MAX_ALL_USER_APPX_PACKAGES {
            return Err("所有用户 AppX 包清单超过安全扫描上限；未执行移除。".to_owned());
        }
        let identity = package
            .Id()
            .map_err(|error| format!("读取全用户 AppX 包身份失败：{error}"))?;
        let name = identity
            .Name()
            .map_err(|error| format!("读取全用户 AppX 包名失败：{error}"))?
            .to_string()
            .to_ascii_lowercase();
        if let Some(targets) = matches.get_mut(&name) {
            let full_name = identity
                .FullName()
                .map_err(|error| format!("读取全用户 AppX PackageFullName 失败：{error}"))?
                .to_string();
            targets.insert(full_name);
        }
    }
    Ok(matches)
}

#[cfg(windows)]
fn all_user_appx_provisioned_families(
    manager: &windows::Management::Deployment::PackageManager,
    app_ids: &[String],
) -> Result<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>, String> {
    const MAX_PROVISIONED_PACKAGES: usize = 10_000;
    let mut matches = app_ids
        .iter()
        .map(|app_id| {
            (
                app_id.to_ascii_lowercase(),
                std::collections::BTreeSet::new(),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let packages = manager
        .FindProvisionedPackages()
        .map_err(|error| format!("枚举 Windows 映像预配 AppX 包失败：{error}"))?;
    for (index, package) in packages.into_iter().enumerate() {
        if index >= MAX_PROVISIONED_PACKAGES {
            return Err("Windows 映像预配 AppX 清单超过安全扫描上限；未执行移除。".to_owned());
        }
        let identity = package
            .Id()
            .map_err(|error| format!("读取预配 AppX 包身份失败：{error}"))?;
        let name = identity
            .Name()
            .map_err(|error| format!("读取预配 AppX 包名失败：{error}"))?
            .to_string()
            .to_ascii_lowercase();
        let display_name = package
            .DisplayName()
            .map_err(|error| format!("读取预配 AppX 显示名称失败：{error}"))?
            .to_string()
            .to_ascii_lowercase();
        if matches.contains_key(&name) || matches.contains_key(&display_name) {
            let family_name = identity
                .FamilyName()
                .map_err(|error| format!("读取预配 AppX PackageFamilyName 失败：{error}"))?
                .to_string();
            if let Some(targets) = matches.get_mut(&name) {
                targets.insert(family_name.clone());
            } else if let Some(targets) = matches.get_mut(&display_name) {
                targets.insert(family_name);
            }
        }
    }
    Ok(matches)
}

#[cfg(windows)]
fn remove_all_user_appx_package_full_name(
    manager: &windows::Management::Deployment::PackageManager,
    package_full_name: &str,
) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::RemovalOptions;

    let operation = manager
        .RemovePackageWithOptionsAsync(
            &HSTRING::from(package_full_name),
            RemovalOptions::RemoveForAllUsers,
        )
        .map_err(|error| format!("启动全用户 AppX 移除失败：{error}"))?;
    wait_for_all_user_appx_deployment(operation, "全用户 AppX 移除")
}

#[cfg(windows)]
fn deprovision_all_user_appx_family(
    manager: &windows::Management::Deployment::PackageManager,
    package_family_name: &str,
) -> Result<(), String> {
    use windows::core::HSTRING;

    let operation = manager
        .DeprovisionPackageForAllUsersAsync(&HSTRING::from(package_family_name))
        .map_err(|error| format!("启动 AppX 全用户解除预配失败：{error}"))?;
    wait_for_all_user_appx_deployment(operation, "AppX 全用户解除预配")
}

#[cfg(windows)]
fn wait_for_all_user_appx_deployment(
    operation: windows::Foundation::IAsyncOperationWithProgress<
        windows::Management::Deployment::DeploymentResult,
        windows::Management::Deployment::DeploymentProgress,
    >,
    operation_name: &str,
) -> Result<(), String> {
    use std::time::Duration;
    use windows::core::ComInterface;
    use windows::Foundation::{AsyncStatus, IAsyncInfo};
    use windows::Management::Deployment::DeploymentResult;

    let info: IAsyncInfo = operation
        .cast()
        .map_err(|error| format!("读取{operation_name}状态失败：{error}"))?;
    loop {
        match info
            .Status()
            .map_err(|error| format!("读取{operation_name}状态失败：{error}"))?
        {
            AsyncStatus::Started => std::thread::sleep(Duration::from_millis(100)),
            AsyncStatus::Completed => {
                let result: DeploymentResult = operation
                    .GetResults()
                    .map_err(|error| format!("读取{operation_name}结果失败：{error}"))?;
                let error_code = result
                    .ExtendedErrorCode()
                    .map_err(|error| format!("读取{operation_name}错误码失败：{error}"))?;
                if error_code.0 != 0 {
                    let detail = result
                        .ErrorText()
                        .map(|text| text.to_string())
                        .unwrap_or_else(|_| "Windows 未提供错误详情".to_owned());
                    return Err(format!("HRESULT 0x{:08X}：{detail}", error_code.0 as u32));
                }
                return Ok(());
            }
            AsyncStatus::Canceled => return Err(format!("Windows 已取消{operation_name}。")),
            AsyncStatus::Error => {
                let code = info
                    .ErrorCode()
                    .map_err(|error| format!("读取{operation_name}错误码失败：{error}"))?;
                return Err(format!(
                    "{operation_name}失败：HRESULT 0x{:08X}",
                    code.0 as u32
                ));
            }
            _ => return Err(format!("Windows 返回未知{operation_name}状态。")),
        }
    }
}
#[cfg(windows)]
fn remove_current_user_appx_packages(
    app_ids: &[String],
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    remove_current_user_appx_packages_with_progress(app_ids, cancellation, &|_| {})
}

#[cfg(windows)]
fn remove_current_user_appx_packages_with_progress(
    app_ids: &[String],
    cancellation: &CancellationToken,
    progress: &dyn Fn(app_core::kudu_debloater::KuduBloatwareProgress),
) -> Result<Vec<Win11DebloatAppxRemovalResult>, String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::PackageManager;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Runtime 失败：{error}"))?;
    let _runtime = WinRtGuard;
    let manager =
        PackageManager::new().map_err(|error| format!("创建 AppX 管理器失败：{error}"))?;
    let mut results = Vec::with_capacity(app_ids.len());

    for (app_index, app_id) in app_ids.iter().enumerate() {
        progress(app_core::kudu_debloater::KuduBloatwareProgress {
            current: app_index + 1,
            total: app_ids.len(),
            package_name: app_id.clone(),
            status: app_core::kudu_debloater::KuduBloatwareProgressStatus::Removing,
        });
        if cancellation.is_cancelled() {
            for (cancelled_index, id) in app_ids[app_index..].iter().enumerate() {
                results.push(result(
                    id,
                    0,
                    Win11DebloatAppxRemovalStatus::Cancelled,
                    "用户取消；尚未启动此应用的移除。",
                ));
                progress(app_core::kudu_debloater::KuduBloatwareProgress {
                    current: app_index + cancelled_index + 1,
                    total: app_ids.len(),
                    package_name: id.clone(),
                    status: app_core::kudu_debloater::KuduBloatwareProgressStatus::Cancelled,
                });
            }
            break;
        }
        let packages = match current_user_packages_matching(&manager, app_id) {
            Ok(packages) => packages,
            Err(error) => {
                results.push(result(
                    app_id,
                    0,
                    Win11DebloatAppxRemovalStatus::Failed,
                    &error,
                ));
                progress(app_core::kudu_debloater::KuduBloatwareProgress {
                    current: app_index + 1,
                    total: app_ids.len(),
                    package_name: app_id.clone(),
                    status: app_core::kudu_debloater::KuduBloatwareProgressStatus::Failed,
                });
                continue;
            }
        };
        if packages.is_empty() {
            results.push(result(
                app_id,
                0,
                Win11DebloatAppxRemovalStatus::AlreadyAbsent,
                "当前用户未安装目录中精确匹配的 AppX 包。",
            ));
            progress(app_core::kudu_debloater::KuduBloatwareProgress {
                current: app_index + 1,
                total: app_ids.len(),
                package_name: app_id.clone(),
                status: app_core::kudu_debloater::KuduBloatwareProgressStatus::AlreadyAbsent,
            });
            continue;
        }

        let mut removed = 0;
        let mut failure = None;
        for package_full_name in &packages {
            if cancellation.is_cancelled() {
                failure = Some("用户取消；当前应用的剩余包未处理。".to_owned());
                break;
            }
            let operation = match manager.RemovePackageAsync(&HSTRING::from(package_full_name)) {
                Ok(operation) => operation,
                Err(error) => {
                    failure = Some(format!("启动移除 {package_full_name} 失败：{error}"));
                    break;
                }
            };
            if let Err(error) = wait_for_non_cancellable_removal(operation, cancellation) {
                failure = Some(format!("移除 {package_full_name} 失败：{error}"));
                break;
            }
            removed += 1;
        }

        let remains = match current_user_packages_matching(&manager, app_id) {
            Ok(packages) => !packages.is_empty(),
            Err(error) => {
                if failure.is_none() {
                    failure = Some(format!("移除后无法复核当前用户包清单：{error}"));
                }
                false
            }
        };
        if failure.is_none() && remains {
            failure = Some("Windows 完成移除调用后，仍检测到同名当前用户包。".to_owned());
        }
        let completed = if let Some(message) = failure {
            result(
                app_id,
                removed,
                Win11DebloatAppxRemovalStatus::Failed,
                &message,
            )
        } else {
            let cancellation_message = if cancellation.is_cancelled() {
                "；收到停止请求，但当前包操作不可取消，已等待其完成，后续应用将停止处理"
            } else {
                ""
            };
            result(
                app_id,
                removed,
                Win11DebloatAppxRemovalStatus::Removed,
                &format!("已移除并通过当前用户包清单复核{cancellation_message}。"),
            )
        };
        progress(app_core::kudu_debloater::KuduBloatwareProgress {
            current: app_index + 1,
            total: app_ids.len(),
            package_name: app_id.clone(),
            status: match completed.status {
                Win11DebloatAppxRemovalStatus::Removed => {
                    app_core::kudu_debloater::KuduBloatwareProgressStatus::Removed
                }
                Win11DebloatAppxRemovalStatus::AlreadyAbsent => {
                    app_core::kudu_debloater::KuduBloatwareProgressStatus::AlreadyAbsent
                }
                Win11DebloatAppxRemovalStatus::Failed => {
                    app_core::kudu_debloater::KuduBloatwareProgressStatus::Failed
                }
                Win11DebloatAppxRemovalStatus::Cancelled => {
                    app_core::kudu_debloater::KuduBloatwareProgressStatus::Cancelled
                }
            },
        });
        results.push(completed);
        if cancellation.is_cancelled() {
            for (cancelled_index, id) in app_ids[app_index + 1..].iter().enumerate() {
                results.push(result(
                    id,
                    0,
                    Win11DebloatAppxRemovalStatus::Cancelled,
                    "停止请求已生效；未启动此应用的移除。",
                ));
                progress(app_core::kudu_debloater::KuduBloatwareProgress {
                    current: app_index + cancelled_index + 2,
                    total: app_ids.len(),
                    package_name: id.clone(),
                    status: app_core::kudu_debloater::KuduBloatwareProgressStatus::Cancelled,
                });
            }
            break;
        }
    }
    Ok(results)
}

#[cfg(windows)]
fn wait_for_non_cancellable_removal(
    operation: windows::Foundation::IAsyncOperationWithProgress<
        windows::Management::Deployment::DeploymentResult,
        windows::Management::Deployment::DeploymentProgress,
    >,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    use std::time::Duration;
    use windows::core::ComInterface;
    use windows::Foundation::{AsyncStatus, IAsyncInfo};
    use windows::Management::Deployment::DeploymentResult;

    let info: IAsyncInfo = operation
        .cast()
        .map_err(|error| format!("读取 AppX 移除状态失败：{error}"))?;
    loop {
        let cancellation_requested = cancellation.is_cancelled();
        match info
            .Status()
            .map_err(|error| format!("读取 AppX 移除状态失败：{error}"))?
        {
            AsyncStatus::Started => std::thread::sleep(Duration::from_millis(100)),
            AsyncStatus::Completed => {
                let result: DeploymentResult = operation
                    .GetResults()
                    .map_err(|error| format!("读取 AppX 移除结果失败：{error}"))?;
                let error_code = result
                    .ExtendedErrorCode()
                    .map_err(|error| format!("读取 AppX 移除错误码失败：{error}"))?;
                if error_code.0 != 0 {
                    let detail = result
                        .ErrorText()
                        .map(|text| text.to_string())
                        .unwrap_or_else(|_| "Windows 未提供错误详情".to_owned());
                    return Err(format!(
                        "HRESULT 0x{:08X}：{detail}{}",
                        error_code.0 as u32,
                        if cancellation_requested {
                            "；停止请求未能中断当前包操作"
                        } else {
                            ""
                        }
                    ));
                }
                return Ok(());
            }
            AsyncStatus::Canceled => return Err("Windows 返回 AppX 移除已取消状态。".to_owned()),
            AsyncStatus::Error => {
                let code = info
                    .ErrorCode()
                    .map_err(|error| format!("读取 AppX 移除错误码失败：{error}"))?;
                return Err(format!("AppX 移除失败：HRESULT 0x{:08X}", code.0 as u32));
            }
            _ => return Err("Windows 返回未知 AppX 移除状态。".to_owned()),
        }
    }
}

#[cfg(windows)]
fn remove_provisioned_kudu_appx_packages(
    display_name: &str,
    cancellation: &CancellationToken,
) -> Result<usize, String> {
    use std::process::Command;

    if !crate::win11_debloat_start_menu::is_elevated() {
        return Err("移除 Windows 映像预配应用需要管理员权限。".to_owned());
    }
    let targets = list_provisioned_kudu_appx_packages()?
        .into_iter()
        .filter(|(candidate_display_name, _)| {
            candidate_display_name.eq_ignore_ascii_case(display_name)
        })
        .map(|(_, package_full_name)| package_full_name)
        .collect::<Vec<_>>();
    if targets.len() > 32 {
        return Err("同名 Windows 映像预配包数量超过安全上限。".to_owned());
    }
    if targets.is_empty() {
        return Ok(0);
    }

    let windows_root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let dism = windows_root.join(r"System32\dism.exe");
    if !dism.is_file() {
        return Err("找不到 Windows 系统 DISM 工具。".to_owned());
    }

    let mut removed = 0;
    for package_full_name in targets {
        if cancellation.is_cancelled() {
            return Err("收到停止请求，未启动后续 Windows 映像预配包移除。".to_owned());
        }
        if !valid_provisioned_package_full_name(&package_full_name) {
            return Err("Windows 返回了无效的预配 AppX 包全名。".to_owned());
        }
        let package_argument = format!("/PackageName:{package_full_name}");
        let output = crate::run_hidden_output(
            Command::new(&dism).args([
                "/Online",
                "/Remove-ProvisionedAppxPackage",
                package_argument.as_str(),
            ]),
            &dism,
        )
        .map_err(|error| format!("启动 DISM 移除预配 AppX 包失败：{error}"))?;
        let status = output.status;
        if !status.success() {
            return Err(format!(
                "DISM 移除预配 AppX 包失败，退出码 {:?}。",
                status.code()
            ));
        }

        let remaining = list_provisioned_kudu_appx_packages()?;
        if remaining
            .iter()
            .any(|(_, full_name)| full_name.eq_ignore_ascii_case(&package_full_name))
        {
            return Err("DISM 返回成功，但仍检测到该 Windows 映像预配包。".to_owned());
        }
        removed += 1;
    }
    Ok(removed)
}

#[cfg(not(windows))]
fn remove_provisioned_kudu_appx_packages(
    _display_name: &str,
    _cancellation: &CancellationToken,
) -> Result<usize, String> {
    Err("Windows 映像预配 AppX 移除仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn list_provisioned_kudu_appx_packages() -> Result<Vec<(String, String)>, String> {
    use crate::appx_deployment::WinRtGuard;
    use windows::Management::Deployment::PackageManager;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    const MAX_PROVISIONED_PACKAGES: usize = 10_000;
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Runtime 失败：{error}"))?;
    let _runtime = WinRtGuard;
    let manager =
        PackageManager::new().map_err(|error| format!("创建 AppX 管理器失败：{error}"))?;
    let packages = manager
        .FindProvisionedPackages()
        .map_err(|error| format!("枚举 Windows 映像预配 AppX 包失败：{error}"))?;
    let mut matches = Vec::new();
    for package in packages {
        if matches.len() >= MAX_PROVISIONED_PACKAGES {
            return Err("Windows 映像预配 AppX 包数量超过扫描上限。".to_owned());
        }
        let display_name = package
            .DisplayName()
            .map_err(|error| format!("读取预配 AppX 显示名称失败：{error}"))?
            .to_string();
        let package_full_name = package
            .Id()
            .and_then(|identity| identity.FullName())
            .map_err(|error| format!("读取预配 AppX 包全名失败：{error}"))?
            .to_string();
        matches.push((display_name, package_full_name));
    }
    Ok(matches)
}

#[cfg(not(windows))]
fn list_provisioned_kudu_appx_packages() -> Result<Vec<(String, String)>, String> {
    Err("Windows 映像预配 AppX 清单仅支持 Windows。".to_owned())
}

fn valid_provisioned_package_full_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 512
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-~".contains(&byte))
}

#[cfg(windows)]
fn current_user_packages_matching(
    manager: &windows::Management::Deployment::PackageManager,
    app_id: &str,
) -> Result<Vec<String>, String> {
    use windows::core::HSTRING;

    let packages = manager
        .FindPackagesByUserSecurityId(&HSTRING::from(""))
        .map_err(|error| format!("查询当前用户 AppX 包失败：{error}"))?;
    let mut matches = Vec::new();
    for package in packages {
        let id = package
            .Id()
            .map_err(|error| format!("读取 AppX 包身份失败：{error}"))?;
        let name = id
            .Name()
            .map_err(|error| format!("读取 AppX 包名失败：{error}"))?;
        if name.to_string().eq_ignore_ascii_case(app_id) {
            let full_name = id
                .FullName()
                .map_err(|error| format!("读取 AppX 包全名失败：{error}"))?;
            matches.push(full_name.to_string());
        }
    }
    matches.sort_unstable();
    matches.dedup();
    Ok(matches)
}

#[cfg(windows)]
fn result(
    app_id: &str,
    removed_packages: usize,
    status: Win11DebloatAppxRemovalStatus,
    message: &str,
) -> Win11DebloatAppxRemovalResult {
    Win11DebloatAppxRemovalResult {
        app_id: app_id.to_owned(),
        removed_packages,
        status,
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        remove_selected_kudu_bloatware_appx_apps,
        remove_selected_kudu_bloatware_appx_apps_with_options_and_progress,
        remove_selected_win11_debloat_appx_apps, remove_selected_win11_debloat_appx_apps_for_scope,
        remove_selected_win11_debloat_widgets, valid_provisioned_package_full_name,
        CancellationToken, Win11DebloatAppRemovalScope,
        KUDU_BLOATWARE_PROVISIONED_REMOVE_CONFIRMATION, KUDU_BLOATWARE_REMOVE_CONFIRMATION,
        WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION as WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
        WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION,
    };

    #[test]
    fn kudu_bloatware_removal_requires_checkbox_and_exact_confirmation_before_platform_access() {
        let error = remove_selected_kudu_bloatware_appx_apps(
            &["Microsoft.BingNews".to_owned()],
            false,
            KUDU_BLOATWARE_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("missing checkbox must block AppX access");
        assert!(error.contains("勾选确认"));

        let error = remove_selected_kudu_bloatware_appx_apps(
            &["Microsoft.BingNews".to_owned()],
            true,
            "REMOVE",
            &CancellationToken::default(),
        )
        .expect_err("partial confirmation must block AppX access");
        assert!(error.contains("完整确认短语"));
    }

    #[test]
    fn provisioned_removal_requires_a_second_exact_confirmation() {
        let error = remove_selected_kudu_bloatware_appx_apps_with_options_and_progress(
            &["Microsoft.BingNews".to_owned()],
            true,
            KUDU_BLOATWARE_REMOVE_CONFIRMATION,
            true,
            "REMOVE BLOATWARE",
            &CancellationToken::default(),
            &|_| {},
        )
        .unwrap_err();
        assert!(error.contains("单独输入完整确认短语"));

        let cancellation = CancellationToken::default();
        cancellation.cancel();
        let error = remove_selected_kudu_bloatware_appx_apps_with_options_and_progress(
            &["Microsoft.BingNews".to_owned()],
            true,
            KUDU_BLOATWARE_REMOVE_CONFIRMATION,
            true,
            KUDU_BLOATWARE_PROVISIONED_REMOVE_CONFIRMATION,
            &cancellation,
            &|_| {},
        )
        .unwrap_err();
        assert!(error.contains("已取消"));
    }

    #[test]
    fn provisioned_package_full_names_reject_path_and_command_characters() {
        assert!(valid_provisioned_package_full_name(
            "Microsoft.BingNews_1.0.0.0_neutral__8wekyb3d8bbwe"
        ));
        assert!(!valid_provisioned_package_full_name("..\\dism.exe"));
        assert!(!valid_provisioned_package_full_name(
            "Microsoft.BingNews;whoami"
        ));
        assert!(!valid_provisioned_package_full_name(""));
    }

    #[test]
    fn requires_explicit_confirmation_before_loading_or_removing_apps() {
        let error = remove_selected_win11_debloat_appx_apps(
            &["Clipchamp.Clipchamp".to_owned()],
            false,
            WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("missing checkbox must block execution");
        assert!(error.contains("勾选确认"));

        let error = remove_selected_win11_debloat_appx_apps(
            &["Clipchamp.Clipchamp".to_owned()],
            true,
            "REMOVE",
            &CancellationToken::default(),
        )
        .expect_err("partial confirmation must block execution");
        assert!(error.contains("完整确认短语"));
    }

    #[test]
    fn all_users_scope_keeps_the_same_explicit_confirmation_gate() {
        let error = remove_selected_win11_debloat_appx_apps_for_scope(
            &["Clipchamp.Clipchamp".to_owned()],
            Win11DebloatAppRemovalScope::AllUsers,
            false,
            WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("AllUsers must not bypass the explicit confirmation gate");
        assert!(error.contains("勾选确认"));
    }

    #[test]
    fn all_users_scope_rejects_ids_outside_the_frozen_catalog_before_platform_access() {
        let error = remove_selected_win11_debloat_appx_apps_for_scope(
            &["Vendor.App; Remove-AppxPackage -AllUsers".to_owned()],
            Win11DebloatAppRemovalScope::AllUsers,
            true,
            WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("an unlisted id must never reach the AppX adapter");
        assert!(error.contains("不在冻结版 Win11Debloat AppX 目录中"));
    }

    #[test]
    fn refuses_empty_selection_after_confirmation() {
        let error = remove_selected_win11_debloat_appx_apps(
            &[],
            true,
            WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("empty selection must be rejected");
        assert!(error.contains("1 和 166"));
    }

    #[test]
    fn cancellation_blocks_before_resource_access() {
        let cancellation = CancellationToken::default();
        cancellation.cancel();
        let error = remove_selected_win11_debloat_appx_apps(
            &["Clipchamp.Clipchamp".to_owned()],
            true,
            WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
            &cancellation,
        )
        .expect_err("cancelled request must not touch package inventory");
        assert!(error.contains("已取消"));
    }

    #[test]
    fn widgets_removal_requires_its_own_explicit_confirmation() {
        let error = remove_selected_win11_debloat_widgets(
            true,
            WIN11_DEBLOAT_APPX_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("generic app confirmation must not authorize widget package removal");
        assert!(error.contains("完整确认短语"));
        assert_eq!(
            WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION,
            "REMOVE-WIN11-DEBLOAT-WIDGETS"
        );
    }
}
