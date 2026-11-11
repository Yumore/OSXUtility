use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use tempfile::Builder;

const MAX_COLLECTION_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_COLLECTIONS: usize = 500;
const MAX_APPLICATION_KEYS_PER_COLLECTION: usize = 20_000;
const MAX_APPLICATION_KEYS_TOTAL: usize = 100_000;
const MAX_NAME_BYTES: usize = 256;
const MAX_KEY_BYTES: usize = 4_096;

#[cfg(target_os = "macos")]
const LEGACY_PREFERENCES_DOMAIN: &str = "com.yumore.OSXUtility";
#[cfg(target_os = "macos")]
const LEGACY_PREFERENCES_KEY: &str = "applicationUninstallerCollections";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ApplicationCollection {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) application_keys: BTreeSet<String>,
}

pub(super) struct LoadReport {
    pub(super) collections: Vec<ApplicationCollection>,
    pub(super) selected_collection_id: Option<String>,
    pub(super) migration_notice: Option<String>,
}

pub(super) fn load() -> Result<LoadReport, String> {
    let path = collections_path()?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink()
                || !metadata.is_file()
                || metadata.len() > MAX_COLLECTION_FILE_BYTES
            {
                return Err(
                    "Application collections file is not a bounded regular file.".to_owned(),
                );
            }
            #[cfg(unix)]
            if metadata.uid() != current_uid()? {
                return Err("Application collections file is owned by another account.".to_owned());
            }
            let bytes = fs::read(&path)
                .map_err(|error| format!("Could not read application collections: {error}"))?;
            if bytes.len() as u64 > MAX_COLLECTION_FILE_BYTES {
                return Err("Application collections file exceeds 2 MiB.".to_owned());
            }
            let collections: Vec<ApplicationCollection> = serde_json::from_slice(&bytes)
                .map_err(|error| format!("Application collections data is invalid: {error}"))?;
            validate(&collections)?;
            Ok(LoadReport {
                selected_collection_id: load_selected_collection_id(&collections)?,
                collections,
                migration_notice: None,
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => load_legacy_or_empty(),
        Err(error) => Err(format!(
            "Could not inspect application collections: {error}"
        )),
    }
}

pub(super) fn save_selected_collection_id(id: Option<&str>) -> Result<(), String> {
    if id.is_some_and(|value| {
        value.is_empty() || value.len() > 64 || value.chars().any(char::is_control)
    }) {
        return Err("Selected collection ID is invalid.".to_owned());
    }
    let path = selection_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "Application collection directory is unavailable.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create application collection directory: {error}"))?;
    validate_directory(parent)?;
    let bytes = serde_json::to_vec(&id)
        .map_err(|error| format!("Could not encode selected collection: {error}"))?;
    let mut temporary = Builder::new()
        .prefix(".application-collection-selection-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create selected collection state: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write selected collection state: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("Could not secure selected collection state: {error}"))?;
    }
    temporary.persist(&path).map_err(|error| {
        format!(
            "Could not replace selected collection state: {}",
            error.error
        )
    })?;
    Ok(())
}

fn load_selected_collection_id(
    collections: &[ApplicationCollection],
) -> Result<Option<String>, String> {
    let path = selection_path()?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Could not inspect selected collection state: {error}"
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 128 {
        return Err("Selected collection state is not a bounded regular file.".to_owned());
    }
    #[cfg(unix)]
    if metadata.uid() != current_uid()? {
        return Err("Selected collection state is owned by another account.".to_owned());
    }
    let bytes = fs::read(&path)
        .map_err(|error| format!("Could not read selected collection state: {error}"))?;
    let id: Option<String> = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Selected collection state is invalid: {error}"))?;
    Ok(id.filter(|id| collections.iter().any(|collection| &collection.id == id)))
}

pub(super) fn save(collections: &[ApplicationCollection]) -> Result<(), String> {
    validate(collections)?;
    let path = collections_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "Application collections directory is unavailable.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create application collections directory: {error}"))?;
    validate_directory(parent)?;
    let bytes = serde_json::to_vec_pretty(collections)
        .map_err(|error| format!("Could not encode application collections: {error}"))?;
    if bytes.len() as u64 > MAX_COLLECTION_FILE_BYTES {
        return Err("Updated application collections would exceed 2 MiB.".to_owned());
    }
    let mut temporary = Builder::new()
        .prefix(".application-collections-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create temporary application collections: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write application collections: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("Could not secure application collections: {error}"))?;
    }
    temporary
        .persist(&path)
        .map_err(|error| format!("Could not replace application collections: {}", error.error))?;
    Ok(())
}

pub(super) fn validate(collections: &[ApplicationCollection]) -> Result<(), String> {
    if collections.len() > MAX_COLLECTIONS {
        return Err("Application collections contain too many folders.".to_owned());
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut total_keys = 0usize;
    for collection in collections {
        total_keys = total_keys.saturating_add(collection.application_keys.len());
        if total_keys > MAX_APPLICATION_KEYS_TOTAL
            || collection.id.is_empty()
            || collection.id.len() > 64
            || collection.id.chars().any(char::is_control)
            || collection.name.trim().is_empty()
            || collection.name.len() > MAX_NAME_BYTES
            || collection.name.chars().any(char::is_control)
            || collection.application_keys.len() > MAX_APPLICATION_KEYS_PER_COLLECTION
            || !ids.insert(collection.id.clone())
            || !names.insert(collection.name.to_lowercase())
            || collection.application_keys.iter().any(|key| {
                key.is_empty() || key.len() > MAX_KEY_BYTES || key.chars().any(char::is_control)
            })
        {
            return Err("Application collections contain invalid or duplicate data.".to_owned());
        }
    }
    Ok(())
}

fn collections_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    {
        let home = home_directory()?;
        return Ok(home.join("Library/Application Support/OSXUtility/application-collections.json"));
    }
    #[cfg(target_os = "windows")]
    {
        let root = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("The user config directory is unavailable.")?;
        return Ok(root.join("OSXUtility/application-collections.json"));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                return Ok(path.join("osxutility/application-collections.json"));
            }
        }
        return Ok(home_directory()?.join(".config/osxutility/application-collections.json"));
    }
    #[allow(unreachable_code)]
    Err("Application collection storage is not supported on this platform.".to_owned())
}

fn selection_path() -> Result<PathBuf, String> {
    let mut path = collections_path()?;
    path.set_file_name("application-collection-selection.json");
    Ok(path)
}

fn validate_directory(path: &std::path::Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect application collections directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Application collections directory is not a regular directory.".to_owned());
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve application collections directory: {error}"))?;
    let expected_parent = path
        .parent()
        .ok_or_else(|| "Application collections directory has no parent.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve application config directory: {error}"))?;
    if canonical.parent() != Some(expected_parent.as_path()) {
        return Err("Application collections directory resolved unexpectedly.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.uid() != current_uid()? {
            return Err(
                "Application collections directory is owned by another account.".to_owned(),
            );
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|error| {
            format!("Could not secure application collections directory: {error}")
        })?;
    }
    Ok(())
}

#[cfg(unix)]
fn current_uid() -> Result<u32, String> {
    use std::os::unix::fs::MetadataExt;
    let home = home_directory()?;
    fs::metadata(home)
        .map(|metadata| metadata.uid())
        .map_err(|error| format!("Could not determine the current user's ID: {error}"))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn home_directory() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "The current user's home directory is unavailable.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))
}

#[cfg(target_os = "macos")]
fn load_legacy_or_empty() -> Result<LoadReport, String> {
    match legacy_collection_data()? {
        Some(bytes) => {
            if bytes.len() as u64 > MAX_COLLECTION_FILE_BYTES {
                return Err("Legacy application collections exceed 2 MiB; the original data was left untouched.".to_owned());
            }
            let collections: Vec<ApplicationCollection> = serde_json::from_slice(&bytes)
                .map_err(|error| format!("Legacy application collections are invalid; the original data was left untouched: {error}"))?;
            validate(&collections)?;
            let migration_notice = match save(&collections) {
                Ok(()) => {
                    Some("Imported application collections from the previous macOS app.".to_owned())
                }
                Err(error) => Some(format!(
                    "Loaded legacy collections, but could not save the Rust copy: {error}"
                )),
            };
            Ok(LoadReport {
                selected_collection_id: load_selected_collection_id(&collections)?,
                collections,
                migration_notice,
            })
        }
        None => Ok(LoadReport {
            selected_collection_id: None,
            collections: Vec::new(),
            migration_notice: None,
        }),
    }
}

#[cfg(not(target_os = "macos"))]
fn load_legacy_or_empty() -> Result<LoadReport, String> {
    Ok(LoadReport {
        selected_collection_id: None,
        collections: Vec::new(),
        migration_notice: None,
    })
}

#[cfg(target_os = "macos")]
fn legacy_collection_data() -> Result<Option<Vec<u8>>, String> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::data::CFData;
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::CFPreferencesCopyAppValue;

    let key = CFString::new(LEGACY_PREFERENCES_KEY);
    let domain = CFString::new(LEGACY_PREFERENCES_DOMAIN);
    let value = unsafe {
        CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef())
    };
    if value.is_null() {
        return Ok(None);
    }
    let value = unsafe { CFType::wrap_under_create_rule(value) };
    let Some(data) = value.downcast::<CFData>() else {
        return Err("Legacy application collections are not stored as data; the original value was left untouched.".to_owned());
    };
    if data.len() < 0 || data.len() as u64 > MAX_COLLECTION_FILE_BYTES {
        return Err(
            "Legacy application collections exceed 2 MiB; the original data was left untouched."
                .to_owned(),
        );
    }
    Ok(Some(data.bytes().to_vec()))
}

#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
