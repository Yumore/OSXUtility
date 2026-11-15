use crate::NativeExtension;
use std::collections::BTreeSet;
use std::time::Duration;

const HTTP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeExtensionPackage {
    pub name: String,
    pub version: String,
    pub prebuilt: bool,
}

pub fn native_extension_packages() -> Result<Vec<NativeExtensionPackage>, String> {
    let packages = match crate::cli::install::read_native_package_registry()
        .map_err(|error| error.to_string())?
    {
        crate::cli::install::NativePackageRegistry::Missing => return Ok(Vec::new()),
        crate::cli::install::NativePackageRegistry::Valid(packages) => packages,
    };
    Ok(packages
        .into_iter()
        .map(|package| NativeExtensionPackage {
            name: package.name,
            version: package.version,
            prebuilt: package.prebuilt.is_some(),
        })
        .collect())
}

pub fn install_prebuilt_native_extension(
    name: &str,
    version: Option<&str>,
    repository: Option<&str>,
) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("native extension package name is empty".to_owned());
    }
    let version = version.filter(|value| !value.trim().is_empty());
    let repository = repository.filter(|value| !value.trim().is_empty());
    let previous = installed_extension_identities(name)?;
    runtime()?.block_on(crate::cli::prebuilt_extensions::install(
        name,
        version.map(str::trim),
        repository.map(str::trim),
        false,
        None,
    ))?;
    revoke_new_extension_approvals(name, &previous)?;
    Ok(())
}

pub fn install_native_extension_from_source(
    name: &str,
    version: Option<&str>,
) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("native extension package name is empty".to_owned());
    }
    let previous = installed_extension_identities(name)?;
    let mut args = vec![name.to_owned(), "--build".to_owned()];
    if let Some(version) = version.filter(|value| !value.trim().is_empty()) {
        args.push("--version".to_owned());
        args.push(version.trim().to_owned());
    }
    let status = runtime()?.block_on(crate::cli::install::run_async(&args));
    if status != 0 {
        return Err(format!(
            "pi-rust Cargo source installation failed with exit code {status}"
        ));
    }
    revoke_new_extension_approvals(name, &previous)
}

pub fn check_prebuilt_native_extension_update(name: &str) -> Result<Option<String>, String> {
    let packages = match crate::cli::install::read_native_package_registry()
        .map_err(|error| error.to_string())?
    {
        crate::cli::install::NativePackageRegistry::Missing => {
            return Err(format!(
                "native extension package `{name}` is no longer installed"
            ));
        }
        crate::cli::install::NativePackageRegistry::Valid(packages) => packages,
    };
    let package = packages
        .iter()
        .find(|package| package.name == name)
        .ok_or_else(|| format!("native extension package `{name}` is no longer installed"))?;
    if package.prebuilt.is_none() {
        return Ok(None);
    }
    let client = reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent(format!("OSXUtility/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| format!("could not create update check client: {error}"))?;
    runtime()?.block_on(crate::cli::prebuilt_extensions::latest_compatible_version(
        &client, package,
    ))
}

pub fn uninstall_native_extension_package(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("native extension package name is empty".to_owned());
    }
    let installed = crate::installed_native_extensions()?;
    for extension in installed
        .into_iter()
        .filter(|extension: &NativeExtension| extension.name == name)
    {
        crate::set_native_extension_approval(&extension.path, &extension.sha256, false)?;
    }
    let status = crate::cli::install::uninstall(&[name.to_owned()]);
    if status == 0 {
        Ok(())
    } else {
        Err(format!(
            "upstream pi-rust uninstall failed with exit code {status}"
        ))
    }
}

fn extension_identity(extension: &NativeExtension) -> (std::path::PathBuf, String, String) {
    (
        extension.path.clone(),
        extension.sha256.clone(),
        extension.version.clone(),
    )
}

fn installed_extension_identities(
    name: &str,
) -> Result<BTreeSet<(std::path::PathBuf, String, String)>, String> {
    Ok(crate::installed_native_extensions()?
        .into_iter()
        .filter(|extension| extension.name == name)
        .map(|extension| extension_identity(&extension))
        .collect())
}

fn revoke_new_extension_approvals(
    name: &str,
    previous: &BTreeSet<(std::path::PathBuf, String, String)>,
) -> Result<(), String> {
    for extension in crate::installed_native_extensions()?
        .into_iter()
        .filter(|extension| {
            extension.name == name && !previous.contains(&extension_identity(extension))
        })
    {
        crate::set_native_extension_approval(&extension.path, &extension.sha256, false)?;
    }
    Ok(())
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("could not start pi-rust package operation: {error}"))
}
