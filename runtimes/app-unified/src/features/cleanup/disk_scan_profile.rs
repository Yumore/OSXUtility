use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{DiskKind, DiskRefreshKind, Disks};
use tempfile::Builder;

const CACHE_FILE_NAME: &str = "large-file-scan-cache.json";
const CACHE_VERSION: u64 = 1;
const MAX_CACHE_BYTES: u64 = 64 * 1024;
const MAX_CACHE_ENTRIES: usize = 64;
const KNOWN_DISK_TTL_SECONDS: u64 = 24 * 60 * 60;
const UNKNOWN_DISK_TTL_SECONDS: u64 = 5 * 60;

static CACHE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskMediaKind {
    Ssd,
    Hdd,
    Unknown,
}

impl DiskMediaKind {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Ssd => "cleanup_disk_type_ssd",
            Self::Hdd => "cleanup_disk_type_hdd",
            Self::Unknown => "cleanup_disk_type_unknown",
        }
    }

    pub fn worker_count(self) -> usize {
        match self {
            Self::Ssd => 12,
            Self::Hdd => 2,
            Self::Unknown => 4,
        }
    }

    fn ttl_seconds(self) -> u64 {
        match self {
            Self::Unknown => UNKNOWN_DISK_TTL_SECONDS,
            Self::Ssd | Self::Hdd => KNOWN_DISK_TTL_SECONDS,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DiskScanProfile {
    pub requested_path: String,
    pub media_kind: DiskMediaKind,
    pub workers: usize,
    pub force_refreshed: bool,
    pub cache_warning: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct CachedProfile {
    media_kind: DiskMediaKind,
    detected_at_unix_seconds: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ProfileCache {
    version: u64,
    entries: BTreeMap<String, CachedProfile>,
}

impl Default for ProfileCache {
    fn default() -> Self {
        Self {
            version: CACHE_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

pub fn profile_for_path(path: &str, force_refresh: bool) -> Result<DiskScanProfile, String> {
    let root = canonical_scan_root(path)?;
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut disks = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing()).ok();
    let cache_key = disks
        .as_ref()
        .and_then(|disks| selected_disk(disks, &root))
        .map(|disk| disk.mount_point().to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned());

    let now = unix_time_seconds();
    let mut cache_warning = None;
    let mut cache = match load_cache() {
        Ok(cache) => cache,
        Err(error) => {
            cache_warning = Some(error);
            ProfileCache::default()
        }
    };
    let cached_kind = if !force_refresh {
        cache
            .entries
            .get(&cache_key)
            .filter(|entry| {
                now.saturating_sub(entry.detected_at_unix_seconds) < entry.media_kind.ttl_seconds()
            })
            .map(|entry| entry.media_kind)
    } else {
        None
    };
    let media_kind = cached_kind.unwrap_or_else(|| {
        if let Some(disks) = disks.as_mut() {
            disks.refresh_specifics(false, DiskRefreshKind::everything());
            selected_disk(disks, &root)
                .map(|disk| match disk.kind() {
                    DiskKind::SSD => DiskMediaKind::Ssd,
                    DiskKind::HDD => DiskMediaKind::Hdd,
                    DiskKind::Unknown(_) => DiskMediaKind::Unknown,
                })
                .unwrap_or(DiskMediaKind::Unknown)
        } else {
            DiskMediaKind::Unknown
        }
    });
    cache.entries.insert(
        cache_key,
        CachedProfile {
            media_kind,
            detected_at_unix_seconds: now,
        },
    );
    while cache.entries.len() > MAX_CACHE_ENTRIES {
        let oldest = cache
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.detected_at_unix_seconds)
            .map(|(key, _)| key.clone());
        let Some(oldest) = oldest else {
            break;
        };
        cache.entries.remove(&oldest);
    }
    if let Err(error) = save_cache(&cache) {
        cache_warning = Some(match cache_warning {
            Some(previous) => format!("{previous} {error}"),
            None => error,
        });
    }
    Ok(DiskScanProfile {
        requested_path: path.trim().to_owned(),
        media_kind,
        workers: media_kind.worker_count(),
        force_refreshed: force_refresh,
        cache_warning,
    })
}

fn selected_disk<'a>(disks: &'a Disks, root: &Path) -> Option<&'a sysinfo::Disk> {
    disks
        .iter()
        .filter(|disk| root.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count())
}

pub fn refresh_profile_for_path(path: &str) -> Result<DiskScanProfile, String> {
    canonical_scan_root(path)?;
    clear_cache()?;
    profile_for_path(path, true)
}

fn canonical_scan_root(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path.trim());
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect the scan folder: {error}"))?;
    if metadata.file_type().is_symlink() {
        return Err("Choose a folder that is not a symbolic link.".to_owned());
    }
    let root = path
        .canonicalize()
        .map_err(|error| format!("Could not open the scan folder: {error}"))?;
    if !root.is_dir() {
        return Err("Choose an existing folder to scan.".to_owned());
    }
    Ok(root)
}

fn cache_path() -> Result<PathBuf, String> {
    let preferences = crate::user_preferences::preferences_path()?;
    let parent = preferences
        .parent()
        .ok_or_else(|| "The disk scan cache directory is unavailable.".to_owned())?;
    Ok(parent.join(CACHE_FILE_NAME))
}

fn load_cache() -> Result<ProfileCache, String> {
    let path = cache_path()?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ProfileCache::default());
        }
        Err(error) => return Err(format!("Could not inspect the disk scan cache: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > MAX_CACHE_BYTES
    {
        return Err("The disk scan cache is not a bounded regular file.".to_owned());
    }
    let bytes =
        fs::read(&path).map_err(|error| format!("Could not read the disk scan cache: {error}"))?;
    let cache: ProfileCache = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Could not parse the disk scan cache: {error}"))?;
    if cache.version != CACHE_VERSION || cache.entries.len() > MAX_CACHE_ENTRIES {
        return Err("The disk scan cache version or entry count is invalid.".to_owned());
    }
    Ok(cache)
}

fn save_cache(cache: &ProfileCache) -> Result<(), String> {
    let path = cache_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "The disk scan cache directory is unavailable.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create the disk scan cache directory: {error}"))?;
    let parent_metadata = fs::symlink_metadata(parent)
        .map_err(|error| format!("Could not inspect the disk scan cache directory: {error}"))?;
    if parent_metadata.file_type().is_symlink() || !parent_metadata.is_dir() {
        return Err("The disk scan cache directory is not a regular directory.".to_owned());
    }
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("The disk scan cache destination is not a regular file.".to_owned());
        }
    }
    let bytes = serde_json::to_vec_pretty(cache)
        .map_err(|error| format!("Could not encode the disk scan cache: {error}"))?;
    if bytes.len() as u64 > MAX_CACHE_BYTES {
        return Err("The disk scan cache exceeds its size limit.".to_owned());
    }
    let mut temporary = Builder::new()
        .prefix(".large-file-scan-cache-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create the disk scan cache: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write the disk scan cache: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("Could not secure the disk scan cache: {error}"))?;
    }
    temporary
        .persist(&path)
        .map_err(|error| format!("Could not replace the disk scan cache: {}", error.error))?;
    Ok(())
}

fn clear_cache() -> Result<(), String> {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let path = cache_path()?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err("The disk scan cache is not a regular file.".to_owned());
            }
            fs::remove_file(path)
                .map_err(|error| format!("Could not clear the disk scan cache: {error}"))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not inspect the disk scan cache: {error}")),
    }
}

fn unix_time_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
