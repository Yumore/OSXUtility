use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_ENTRY_BYTES: usize = 64 * 1024;
static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(crate) fn record(message: &str) {
    let lock = LOG_LOCK.get_or_init(|| Mutex::new(()));
    let Ok(_guard) = lock.lock() else {
        eprintln!("Could not acquire the OSXUtility operation log lock.");
        return;
    };
    if let Err(error) = append_record(message) {
        eprintln!("Could not write the OSXUtility operation log: {error}");
    }
}

fn append_record(message: &str) -> io::Result<()> {
    let directory = log_directory()?;
    fs::create_dir_all(&directory)?;
    validate_directory(&directory)?;
    let path = directory.join("operations.log");
    let backup = directory.join("operations.1.log");
    let line = record_line(message);

    let current_size = match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            validate_file(&metadata)?;
            metadata.len()
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    if current_size.saturating_add(line.len() as u64) > MAX_FILE_BYTES {
        match fs::symlink_metadata(&backup) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(io::Error::other("operation log backup is a symbolic link"));
            }
            Ok(metadata) => {
                validate_file(&metadata)?;
                fs::remove_file(&backup)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if current_size > 0 {
            fs::rename(&path, &backup)?;
        }
    }

    let mut options = OpenOptions::new();
    options
        .create(true)
        .append(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW);
    let mut file = options.open(&path)?;
    validate_file(&file.metadata()?)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(line.as_bytes())?;
    file.sync_data()
}

fn record_line(message: &str) -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let normalized = message.replace('\r', " ").replace('\n', " ");
    let prefix = format!("[{timestamp}] ");
    let mut line = prefix.clone();
    for character in normalized.chars() {
        if line.len() + character.len_utf8() + 1 > MAX_ENTRY_BYTES {
            break;
        }
        line.push(character);
    }
    line.push('\n');
    line
}

fn log_directory() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::other("the current user's home directory is unavailable"))?
        .canonicalize()?;
    Ok(home.join("Library/Logs/OSXUtility"))
}

fn validate_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() || metadata.uid() != current_uid()? {
        return Err(io::Error::other(
            "operation log directory is not a regular directory owned by the current user",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("operation log directory has no parent"))?;
    let parent_metadata = fs::symlink_metadata(parent)?;
    if parent_metadata.file_type().is_symlink()
        || !parent_metadata.is_dir()
        || parent_metadata.uid() != current_uid()?
    {
        return Err(io::Error::other(
            "operation log parent is not a regular directory owned by the current user",
        ));
    }
    let canonical = path.canonicalize()?;
    let expected_parent = parent.canonicalize()?;
    if canonical.parent() != Some(expected_parent.as_path()) {
        return Err(io::Error::other(
            "operation log directory resolved unexpectedly",
        ));
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
}

fn validate_file(metadata: &fs::Metadata) -> io::Result<()> {
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.uid() != current_uid()?
    {
        return Err(io::Error::other(
            "operation log is not a regular file owned by the current user",
        ));
    }
    Ok(())
}

fn current_uid() -> io::Result<u32> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| io::Error::other("the current user's home directory is unavailable"))?
        .canonicalize()?;
    fs::metadata(home).map(|metadata| metadata.uid())
}
