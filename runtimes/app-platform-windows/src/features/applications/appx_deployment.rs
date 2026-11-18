use app_core::cancellation::CancellationToken;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsAppInstallerBootstrap;

impl WindowsAppInstallerBootstrap {
    pub fn install_bundled(&self, cancellation: &CancellationToken) -> Result<(), String> {
        #[cfg(windows)]
        {
            install_bundled_app_installer(cancellation)
        }

        #[cfg(not(windows))]
        {
            let _ = cancellation;
            Err("App Installer 仅能部署到当前 Windows 用户。".to_owned())
        }
    }

    pub fn ensure_store_registered(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<String, String> {
        #[cfg(windows)]
        {
            ensure_current_user_store_registration(cancellation)
        }

        #[cfg(not(windows))]
        {
            let _ = cancellation;
            Err("Microsoft Store 注册检查仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn install_bundled_app_installer(cancellation: &CancellationToken) -> Result<(), String> {
    use windows::Management::Deployment::PackageManager;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    const BUNDLE: &str = "Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle";
    const BUNDLE_HASH: &str = "65DEA9C01CE08EE7B763366B27C0E651F97DB857C11CA9B9C301826C10092F2E";
    const LICENSE: &str = "e53e159d00e04f729cc2180cffd1c02e_License1.xml";
    const LICENSE_HASH: &str = "BCB15118EC47DF24E3E6013A7006147C3A15B3A8104ED660FE87C8B4ED01F485";

    let architecture = appx_architecture()?;
    let root = find_runtime_root()
        .ok_or_else(|| "未找到随包 runtimes/winget 目录；未联网下载或安装替代包。".to_owned())?;
    let bundle = root.join(BUNDLE);
    verify_asset(&bundle, BUNDLE_HASH)?;
    verify_asset(&root.join(LICENSE), LICENSE_HASH)?;
    let dependencies = appx_dependencies(&root, architecture)?;

    if cancellation.is_cancelled() {
        return Err("部署 App Installer 前已取消。".to_owned());
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Runtime 失败：{error}"))?;
    let _runtime = WinRtGuard;
    let manager =
        PackageManager::new().map_err(|error| format!("创建 AppX 包管理器失败：{error}"))?;

    for dependency in dependencies {
        if cancellation.is_cancelled() {
            return Err("部署 App Installer 依赖包时已取消。".to_owned());
        }
        if !dependency_is_satisfied(&manager, &dependency)? {
            deploy_package(&manager, &dependency.path, cancellation).map_err(|error| {
                format!("部署依赖包 {} 失败：{error}", dependency.path.display())
            })?;
        }
    }
    if cancellation.is_cancelled() {
        return Err("部署 App Installer 前已取消。".to_owned());
    }
    deploy_package(&manager, &bundle, cancellation)
        .map_err(|error| format!("为当前用户部署 App Installer 失败：{error}"))?;
    Ok(())
}

#[cfg(windows)]
pub(super) struct WinRtGuard;

#[cfg(windows)]
impl Drop for WinRtGuard {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::WinRT::RoUninitialize() };
    }
}

#[cfg(windows)]
fn appx_architecture() -> Result<&'static str, String> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("x64"),
        "aarch64" => Ok("arm64"),
        architecture => Err(format!(
            "随包 App Installer 仅支持 x64/ARM64，当前架构为 {architecture}。"
        )),
    }
}

#[cfg(windows)]
fn find_runtime_root() -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let mut directory = executable.parent()?.to_path_buf();
    for _ in 0..5 {
        let candidate = directory.join("runtimes").join("winget");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if !directory.pop() {
            break;
        }
    }
    None
}

#[cfg(windows)]
fn appx_dependencies(
    root: &std::path::Path,
    architecture: &str,
) -> Result<Vec<AppxDependency>, String> {
    let metadata = if architecture == "x64" {
        AppxDependencyMetadata {
            assets: [
                "Microsoft.VCLibs.140.00_14.0.33519.0_x64.appx",
                "Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_x64.appx",
                "Microsoft.WindowsAppRuntime.1.8_8000.616.304.0_x64.appx",
            ],
            hashes: [
                "9C17B521F9D690A1F504DA5108ED6EEC5669EB3A8FD1331EEF43E40D84E74283",
                "077A3D1A5D0622BD3004DCA85F5E192D6E98EC79B83D4AA06766759EA6C09C3D",
                "A31595CC4B5AEBC18466EC24E8D4B566FE0FCAFB52D833B6D139B8691D0E5177",
            ],
            families: [
                "Microsoft.VCLibs.140.00_8wekyb3d8bbwe",
                "Microsoft.VCLibs.140.00.UWPDesktop_8wekyb3d8bbwe",
                "Microsoft.WindowsAppRuntime.1.8_8wekyb3d8bbwe",
            ],
            versions: [(14, 0, 33519, 0), (14, 0, 33728, 0), (8000, 616, 304, 0)],
        }
    } else {
        AppxDependencyMetadata {
            assets: [
                "Microsoft.VCLibs.140.00_14.0.33519.0_arm64.appx",
                "Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_arm64.appx",
                "Microsoft.WindowsAppRuntime.1.8_8000.616.304.0_arm64.appx",
            ],
            hashes: [
                "C73D0F55DDA331F9DCBEFC99FF5A420B62120773D2917387639382AA478533EE",
                "831118F2F5CAC8E29284E4ECC23BF4236436CCC2EA4A7C225C4946F8CFD29DD3",
                "70A518282C2CE7FF7579870958C059BED48323BEF9B1020632BA10C41BAC27A0",
            ],
            families: [
                "Microsoft.VCLibs.140.00_8wekyb3d8bbwe",
                "Microsoft.VCLibs.140.00.UWPDesktop_8wekyb3d8bbwe",
                "Microsoft.WindowsAppRuntime.1.8_8wekyb3d8bbwe",
            ],
            versions: [(14, 0, 33519, 0), (14, 0, 33728, 0), (8000, 616, 304, 0)],
        }
    };
    metadata
        .assets
        .into_iter()
        .zip(metadata.hashes)
        .zip(metadata.families)
        .zip(metadata.versions)
        .map(|(((asset, hash), family), required_version)| {
            let path = root.join("dependencies").join(architecture).join(asset);
            verify_asset(&path, hash)?;
            Ok(AppxDependency {
                path,
                family: family.to_owned(),
                required_version,
            })
        })
        .collect()
}

#[cfg(windows)]
struct AppxDependencyMetadata {
    assets: [&'static str; 3],
    hashes: [&'static str; 3],
    families: [&'static str; 3],
    versions: [(u16, u16, u16, u16); 3],
}

#[cfg(windows)]
struct AppxDependency {
    path: std::path::PathBuf,
    family: String,
    required_version: (u16, u16, u16, u16),
}

#[cfg(windows)]
fn dependency_is_satisfied(
    manager: &windows::Management::Deployment::PackageManager,
    dependency: &AppxDependency,
) -> Result<bool, String> {
    use windows::core::HSTRING;

    let packages = manager
        .FindPackagesByUserSecurityIdPackageFamilyName(
            &HSTRING::new(),
            &HSTRING::from(dependency.family.as_str()),
        )
        .map_err(|error| format!("查询已注册依赖包失败：{error}"))?;
    for package in packages {
        let package_id = package
            .Id()
            .map_err(|error| format!("读取已注册依赖包身份失败：{error}"))?;
        let version = package_id
            .Version()
            .map_err(|error| format!("读取已注册依赖包版本失败：{error}"))?;
        let installed_version = (
            version.Major,
            version.Minor,
            version.Build,
            version.Revision,
        );
        if installed_version >= dependency.required_version {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
fn verify_asset(path: &std::path::Path, expected_hash: &str) -> Result<(), String> {
    let actual_hash = crate::sha256_file(path).map_err(|error| error.to_string())?;
    if !actual_hash.eq_ignore_ascii_case(expected_hash) {
        return Err(format!(
            "随包 App Installer 文件校验失败：{}；SHA-256={actual_hash}",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn deploy_package(
    manager: &windows::Management::Deployment::PackageManager,
    path: &std::path::Path,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    use url::Url;
    use windows::core::HSTRING;
    use windows::Foundation::Uri;
    use windows::Management::Deployment::DeploymentOptions;

    let file_uri = Url::from_file_path(path)
        .map_err(|_| format!("无法转换为 MSIX 文件 URI：{}", path.display()))?;
    let uri = Uri::CreateUri(&HSTRING::from(file_uri.as_str()))
        .map_err(|error| format!("创建 MSIX 文件 URI 失败：{error}"))?;
    let operation = manager
        .AddPackageAsync(
            &uri,
            None::<&windows::Foundation::Collections::IIterable<Uri>>,
            DeploymentOptions::None,
        )
        .map_err(|error| format!("启动当前用户包部署失败：{error}"))?;
    wait_for_deployment(operation, cancellation)
}

#[cfg(windows)]
fn wait_for_deployment(
    operation: windows::Foundation::IAsyncOperationWithProgress<
        windows::Management::Deployment::DeploymentResult,
        windows::Management::Deployment::DeploymentProgress,
    >,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    use std::time::{Duration, Instant};
    use windows::core::ComInterface;
    use windows::Foundation::{AsyncStatus, IAsyncInfo};
    use windows::Management::Deployment::DeploymentResult;

    let info: IAsyncInfo = operation
        .cast()
        .map_err(|error| format!("读取包部署状态失败：{error}"))?;
    let started = Instant::now();
    loop {
        if cancellation.is_cancelled() {
            let _ = info.Cancel();
            return Err("用户取消了 AppX 包部署。".to_owned());
        }
        if started.elapsed() > Duration::from_secs(15 * 60) {
            let _ = info.Cancel();
            return Err("AppX 包部署超过 15 分钟，已请求取消。".to_owned());
        }
        match info
            .Status()
            .map_err(|error| format!("读取包部署状态失败：{error}"))?
        {
            AsyncStatus::Started => std::thread::sleep(Duration::from_millis(100)),
            AsyncStatus::Completed => {
                let result: DeploymentResult = operation
                    .GetResults()
                    .map_err(|error| format!("读取包部署结果失败：{error}"))?;
                let error_code = result
                    .ExtendedErrorCode()
                    .map_err(|error| format!("读取包部署错误码失败：{error}"))?;
                if error_code.0 != 0 {
                    let detail = result
                        .ErrorText()
                        .map(|text| text.to_string())
                        .unwrap_or_else(|_| "Windows 未提供错误详情".to_owned());
                    return Err(format!("HRESULT 0x{:08X}：{detail}", error_code.0 as u32));
                }
                return Ok(());
            }
            AsyncStatus::Canceled => return Err("Windows 取消了 AppX 包部署。".to_owned()),
            AsyncStatus::Error => {
                let code = info.ErrorCode().map_err(|error| error.to_string())?;
                return Err(format!("AppX 包部署失败：HRESULT 0x{:08X}", code.0 as u32));
            }
            _ => return Err("Windows 返回未知 AppX 部署状态。".to_owned()),
        }
    }
}

#[cfg(windows)]
fn ensure_current_user_store_registration(
    cancellation: &CancellationToken,
) -> Result<String, String> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::{DeploymentOptions, PackageManager};
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    const STORE_FAMILY: &str = "Microsoft.WindowsStore_8wekyb3d8bbwe";
    if cancellation.is_cancelled() {
        return Err("Microsoft Store 注册预检已取消。".to_owned());
    }

    let store_policy = store_disabled_by_policy();

    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Runtime 失败：{error}"))?;
    let _runtime = WinRtGuard;
    let manager =
        PackageManager::new().map_err(|error| format!("创建 AppX 包管理器失败：{error}"))?;
    let family = HSTRING::from(STORE_FAMILY);
    let current_user_query_warning = match current_user_package_version(&manager, &family) {
        Ok(Some(version)) => {
            return Ok(if store_policy.as_ref().is_ok_and(|disabled| *disabled) {
                format!(
                    "检测到 Windows Store 禁用策略；当前用户 Microsoft Store 已注册：version={version}，不会重新注册以绕过策略。"
                )
            } else {
                format!("当前用户 Microsoft Store 已注册：version={version}")
            });
        }
        Ok(None) => None,
        Err(error) => Some(error),
    };
    let with_current_user_query_warning = |message: String| {
        current_user_query_warning
            .as_ref()
            .map(|warning| format!("{warning}；{message}"))
            .unwrap_or(message)
    };
    if cancellation.is_cancelled() {
        return Err(with_current_user_query_warning(
            "Microsoft Store 注册预检已取消。".to_owned(),
        ));
    }
    if store_policy.map_err(|error| with_current_user_query_warning(error))? {
        return Err(with_current_user_query_warning(
            "检测到 Windows Store 禁用策略；不会重新注册以绕过该策略，仍继续所选软件更新。"
                .to_owned(),
        ));
    }

    let installed_packages = manager
        .FindPackagesByPackageFamilyName(&family)
        .map_err(|error| {
            with_current_user_query_warning(format!("查询设备上的 Microsoft Store 包失败：{error}"))
        })?;
    let mut package_candidates = Vec::new();
    for package in installed_packages {
        let package_id = package.Id().map_err(|error| {
            with_current_user_query_warning(format!("读取 Microsoft Store 包身份失败：{error}"))
        })?;
        let version = package_id.Version().map_err(|error| {
            with_current_user_query_warning(format!("读取 Microsoft Store 包版本失败：{error}"))
        })?;
        let full_name = package_id.FullName().map_err(|error| {
            with_current_user_query_warning(format!("读取 Microsoft Store 包全名失败：{error}"))
        })?;
        package_candidates.push((
            (
                version.Major,
                version.Minor,
                version.Build,
                version.Revision,
            ),
            full_name,
        ));
    }
    let Some((_, full_name)) = package_candidates
        .into_iter()
        .max_by_key(|(version, _)| *version)
    else {
        return Err(with_current_user_query_warning(
            "设备上未发现 Microsoft Store 包；不尝试静默安装，仍继续所选更新。".to_owned(),
        ));
    };

    if cancellation.is_cancelled() {
        return Err(with_current_user_query_warning(
            "Microsoft Store 重新注册前已取消。".to_owned(),
        ));
    }
    let operation = manager
        .RegisterPackageByFullNameAsync(
            &full_name,
            None::<&windows::Foundation::Collections::IIterable<HSTRING>>,
            DeploymentOptions::None,
        )
        .map_err(|error| {
            with_current_user_query_warning(format!(
                "启动 Microsoft Store 当前用户重新注册失败：{error}"
            ))
        })?;
    wait_for_deployment(operation, cancellation).map_err(|error| {
        with_current_user_query_warning(format!("Microsoft Store 当前用户重新注册失败：{error}"))
    })?;
    let version = current_user_package_version(&manager, &family)
        .map_err(|error| with_current_user_query_warning(error))?
        .ok_or_else(|| {
            with_current_user_query_warning(
                "重新注册完成后仍未查询到当前用户 Microsoft Store 包。".to_owned(),
            )
        })?;
    Ok(with_current_user_query_warning(format!(
        "Microsoft Store 已为当前用户重新注册：version={version}"
    )))
}

#[cfg(windows)]
fn current_user_package_version(
    manager: &windows::Management::Deployment::PackageManager,
    package_family: &windows::core::HSTRING,
) -> Result<Option<String>, String> {
    use windows::core::HSTRING;

    let packages = manager
        .FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::from(""), package_family)
        .map_err(|error| format!("查询当前用户 Microsoft Store 注册状态失败：{error}"))?;
    let mut versions = Vec::new();
    for package in packages {
        let version = package
            .Id()
            .map_err(|error| format!("读取当前用户 Microsoft Store 包身份失败：{error}"))?
            .Version()
            .map_err(|error| format!("读取当前用户 Microsoft Store 版本失败：{error}"))?;
        versions.push((
            (
                version.Major,
                version.Minor,
                version.Build,
                version.Revision,
            ),
            format!(
                "{}.{}.{}.{}",
                version.Major, version.Minor, version.Build, version.Revision
            ),
        ));
    }
    Ok(versions
        .into_iter()
        .max_by_key(|(version, _)| *version)
        .map(|(_, version)| version))
}

#[cfg(windows)]
fn store_disabled_by_policy() -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD,
    };

    const KEY: &str = "SOFTWARE\\Policies\\Microsoft\\WindowsStore";
    const VALUE: &str = "RemoveWindowsStore";
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let key = to_wide(KEY);
        let value_name = to_wide(VALUE);
        let mut value = 0u32;
        let mut byte_count = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                root,
                PCWSTR::from_raw(key.as_ptr()),
                PCWSTR::from_raw(value_name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut byte_count),
            )
        };
        if status.0 == ERROR_FILE_NOT_FOUND.0 || status.0 == ERROR_PATH_NOT_FOUND.0 {
            continue;
        }
        if status.0 != 0 {
            return Err(format!(
                "读取 Microsoft Store 策略失败，错误码 {}。",
                status.0
            ));
        }
        if value == 1 {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(all(test, windows))]
mod tests {
    use super::appx_architecture;

    #[test]
    fn maps_supported_windows_target_architectures_to_bundle_directories() {
        let expected = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => panic!("unexpected Windows target architecture: {other}"),
        };
        assert_eq!(appx_architecture().unwrap(), expected);
    }
}
