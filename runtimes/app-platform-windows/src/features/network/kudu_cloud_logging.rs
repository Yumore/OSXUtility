use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const MAX_LOG_MESSAGE_CHARS: usize = 2_000;

fn log_write_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub(crate) fn append_cloud_log(
    user_data_directory: &Path,
    timestamp: &str,
    level: &str,
    message: &str,
) -> io::Result<()> {
    let _guard = log_write_lock()
        .lock()
        .map_err(|_| io::Error::other("Kudu Cloud log lock is poisoned"))?;
    let log_directory = user_data_directory.join("logs");
    ensure_directory(&log_directory)?;
    let message = sanitize_message(message);
    let line = format!("[{timestamp}] {level}: {message}\n");
    let mut first_error = append_rotating_line(
        &log_directory.join("cloud-agent.log"),
        &log_directory.join("cloud-agent.old.log"),
        &line,
    )
    .err();
    if matches!(level, "INFO" | "ERROR") {
        if let Err(error) = append_rotating_line(
            &log_directory.join("kudu.log"),
            &log_directory.join("kudu.old.log"),
            &line,
        ) {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    Ok(())
}

fn ensure_directory(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Kudu log directory is not a regular directory",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(path)?;
            let metadata = fs::symlink_metadata(path)?;
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                Ok(())
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Kudu log directory changed during creation",
                ))
            }
        }
        Err(error) => Err(error),
    }
}

fn append_rotating_line(path: &Path, old_path: &Path, line: &str) -> io::Result<()> {
    let current_size = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata.len(),
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Kudu log destination is not a regular file",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    if current_size.saturating_add(line.len() as u64) > MAX_LOG_BYTES {
        rotate_log(path, old_path)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_LOG_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Kudu log grew beyond its size limit",
        ));
    }
    file.write_all(line.as_bytes())
}

fn rotate_log(path: &Path, old_path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(old_path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            fs::remove_file(old_path)?;
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Kudu rotated log destination is not a regular file",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            fs::rename(path, old_path)
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Kudu log destination changed before rotation",
        )),
        Err(error) => Err(error),
    }
}

fn sanitize_message(message: &str) -> String {
    message
        .chars()
        .filter(|character| !character.is_control() || *character == '\t')
        .take(MAX_LOG_MESSAGE_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::append_cloud_log;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("antidefender-kudu-log-{nonce}"));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn debug_telemetry_logs_only_to_cloud_file_and_errors_mirror_to_main_log() {
        let temp = TempDirectory::new();
        append_cloud_log(temp.path(), "2026-10-26T00:00:00.000Z", "DEBUG", "sent").unwrap();
        append_cloud_log(temp.path(), "2026-10-26T00:00:01.000Z", "ERROR", "failed").unwrap();

        let cloud = fs::read_to_string(temp.path().join("logs/cloud-agent.log")).unwrap();
        let main = fs::read_to_string(temp.path().join("logs/kudu.log")).unwrap();
        assert!(cloud.contains("DEBUG: sent"));
        assert!(cloud.contains("ERROR: failed"));
        assert!(!main.contains("DEBUG: sent"));
        assert!(main.contains("ERROR: failed"));
    }

    #[test]
    fn log_lines_are_sanitized_and_rotated_at_five_mib() {
        let temp = TempDirectory::new();
        let log_directory = temp.path().join("logs");
        fs::create_dir(&log_directory).unwrap();
        fs::write(
            log_directory.join("cloud-agent.log"),
            vec![b'x'; 5 * 1024 * 1024],
        )
        .unwrap();

        append_cloud_log(
            temp.path(),
            "2026-10-26T00:00:00.000Z",
            "DEBUG",
            "first\nsecond\u{1b}",
        )
        .unwrap();
        let rotated = fs::read_to_string(log_directory.join("cloud-agent.old.log")).unwrap();
        let current = fs::read_to_string(log_directory.join("cloud-agent.log")).unwrap();
        assert_eq!(rotated.len(), 5 * 1024 * 1024);
        assert!(current.ends_with("DEBUG: firstsecond\n"));
        assert!(
            fs::metadata(log_directory.join("cloud-agent.log"))
                .unwrap()
                .len()
                < 5 * 1024 * 1024
        );
    }

    #[test]
    fn error_is_mirrored_even_when_cloud_log_cannot_be_written() {
        let temp = TempDirectory::new();
        let log_directory = temp.path().join("logs");
        fs::create_dir(&log_directory).unwrap();
        fs::create_dir(log_directory.join("cloud-agent.log")).unwrap();

        assert!(
            append_cloud_log(temp.path(), "2026-10-26T00:00:00.000Z", "ERROR", "failed").is_err()
        );
        let main = fs::read_to_string(log_directory.join("kudu.log")).unwrap();
        assert!(main.contains("ERROR: failed"));
    }
}
