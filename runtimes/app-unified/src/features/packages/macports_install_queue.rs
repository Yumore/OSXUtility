#[cfg(target_os = "macos")]
use serde::{Deserialize, Serialize};
#[cfg(target_os = "macos")]
use std::collections::BTreeSet;
#[cfg(target_os = "macos")]
use std::fs;
#[cfg(target_os = "macos")]
use std::io::Write;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use tempfile::Builder;

#[cfg(target_os = "macos")]
const MAX_QUEUE_ITEMS: usize = 1_000;
#[cfg(target_os = "macos")]
const MAX_QUEUE_BYTES: u64 = 256 * 1024;

#[cfg(target_os = "macos")]
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct InstallQueueState {
    ports: Vec<String>,
}

pub(crate) fn load() -> Result<(Vec<String>, Option<String>), String> {
    #[cfg(target_os = "macos")]
    {
        return load_macos();
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok((Vec::new(), None))
    }
}

pub(crate) fn save(ports: &[String]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        return save_macos(ports);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ports;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn load_macos() -> Result<(Vec<String>, Option<String>), String> {
    let path = queue_path()?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            validate_file_metadata(&metadata)?;
            if let Some(parent) = path.parent() {
                validate_directory(parent)?;
            }
            let bytes = fs::read(&path)
                .map_err(|error| format!("Could not read MacPorts install queue: {error}"))?;
            if bytes.len() as u64 > MAX_QUEUE_BYTES {
                return Err("MacPorts install queue exceeds 256 KiB.".to_owned());
            }
            let state: InstallQueueState = serde_json::from_slice(&bytes)
                .map_err(|error| format!("MacPorts install queue is invalid: {error}"))?;
            validate_ports(&state.ports)?;
            Ok((state.ports, None))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let Some((ports, skipped)) = load_legacy_queue()? else {
                return Ok((Vec::new(), None));
            };
            if ports.is_empty() {
                return Ok((ports, None));
            }
            let notice = match save_macos(&ports) {
                Ok(()) if skipped == 0 => {
                    "Imported the previous MacPorts install queue.".to_owned()
                }
                Ok(()) => format!(
                    "Imported the previous MacPorts install queue and skipped {skipped} invalid entr{}.",
                    if skipped == 1 { "y" } else { "ies" }
                ),
                Err(error) => format!(
                    "Loaded the previous MacPorts install queue, but could not save its Rust copy: {error}"
                ),
            };
            Ok((ports, Some(notice)))
        }
        Err(error) => Err(format!("Could not inspect MacPorts install queue: {error}")),
    }
}

#[cfg(target_os = "macos")]
fn save_macos(ports: &[String]) -> Result<(), String> {
    validate_ports(ports)?;
    let path = queue_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "MacPorts install queue directory is unavailable.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create MacPorts install queue directory: {error}"))?;
    validate_directory(parent)?;
    let bytes = serde_json::to_vec(&InstallQueueState {
        ports: ports.to_vec(),
    })
    .map_err(|error| format!("Could not encode MacPorts install queue: {error}"))?;
    if bytes.len() as u64 > MAX_QUEUE_BYTES {
        return Err("MacPorts install queue exceeds 256 KiB.".to_owned());
    }
    let mut temporary = Builder::new()
        .prefix(".macports-install-queue-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create MacPorts install queue state: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write MacPorts install queue: {error}"))?;
    use std::os::unix::fs::PermissionsExt;
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("Could not secure MacPorts install queue: {error}"))?;
    temporary
        .persist(&path)
        .map_err(|error| format!("Could not replace MacPorts install queue: {}", error.error))?;
    crate::operation_log::record(&format!(
        "[Packages] MacPorts install queue updated with {} ports",
        ports.len()
    ));
    Ok(())
}

#[cfg(target_os = "macos")]
fn validate_ports(ports: &[String]) -> Result<(), String> {
    if ports.len() > MAX_QUEUE_ITEMS {
        return Err(format!(
            "MacPorts install queue contains more than {MAX_QUEUE_ITEMS} ports."
        ));
    }
    let mut seen = BTreeSet::new();
    for port in ports {
        if crate::macports::PortOperation::new(crate::macports::PortAction::Install, port).is_err()
            || !seen.insert(port)
        {
            return Err("MacPorts install queue contains an invalid or duplicate port.".to_owned());
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn queue_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("The current user's home directory is unavailable.")?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))?;
    Ok(home.join("Library/Application Support/OSXUtility/macports-install-queue.json"))
}

#[cfg(target_os = "macos")]
fn validate_file_metadata(metadata: &fs::Metadata) -> Result<(), String> {
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > MAX_QUEUE_BYTES
    {
        return Err("MacPorts install queue must be a bounded regular file.".to_owned());
    }
    use std::os::unix::fs::MetadataExt;
    if metadata.uid() != current_uid()? {
        return Err("MacPorts install queue is owned by another account.".to_owned());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn validate_directory(path: &std::path::Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect MacPorts install queue directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("MacPorts install queue directory is not a regular directory.".to_owned());
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve MacPorts install queue directory: {error}"))?;
    let expected_parent = path
        .parent()
        .ok_or_else(|| "MacPorts install queue directory has no parent.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve application support directory: {error}"))?;
    if canonical.parent() != Some(expected_parent.as_path()) {
        return Err("MacPorts install queue directory resolved unexpectedly.".to_owned());
    }
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    if metadata.uid() != current_uid()? {
        return Err("MacPorts install queue directory is owned by another account.".to_owned());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not secure MacPorts install queue directory: {error}"))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn current_uid() -> Result<u32, String> {
    use std::os::unix::fs::MetadataExt;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "The current user's home directory is unavailable.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))?;
    fs::metadata(home)
        .map(|metadata| metadata.uid())
        .map_err(|error| format!("Could not determine the current user's ID: {error}"))
}

#[cfg(target_os = "macos")]
fn load_legacy_queue() -> Result<Option<(Vec<String>, usize)>, String> {
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType, TCFTypeRef};
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::{
        CFPreferencesAppSynchronize, CFPreferencesCopyAppValue,
    };

    const DOMAIN: &str = "com.yumore.OSXUtility";
    const KEY: &str = "persistedInstallQueue";
    let domain = CFString::new(DOMAIN);
    unsafe {
        CFPreferencesAppSynchronize(domain.as_concrete_TypeRef());
    }
    let key = CFString::new(KEY);
    let value = unsafe {
        CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef())
    };
    if value.is_null() {
        return Ok(None);
    }
    let value = unsafe { CFType::wrap_under_create_rule(value) };
    let array = value
        .downcast::<CFArray>()
        .ok_or("Previous MacPorts install queue is not an array.")?;
    if array.len() < 0 || array.len() as usize > MAX_QUEUE_ITEMS {
        return Err(format!(
            "Previous MacPorts install queue exceeds {MAX_QUEUE_ITEMS} entries."
        ));
    }
    let mut ports = Vec::new();
    let mut seen = BTreeSet::new();
    let mut skipped = 0;
    for pointer in array.get_values(core_foundation::base::CFRange {
        location: 0,
        length: array.len(),
    }) {
        let value = unsafe { CFType::wrap_under_get_rule(TCFTypeRef::from_void_ptr(pointer)) };
        let Some(name) = value.downcast::<CFString>().map(|value| value.to_string()) else {
            skipped += 1;
            continue;
        };
        if crate::macports::PortOperation::new(crate::macports::PortAction::Install, &name).is_err()
            || !seen.insert(name.clone())
        {
            skipped += 1;
            continue;
        }
        ports.push(name);
    }
    Ok(Some((ports, skipped)))
}
