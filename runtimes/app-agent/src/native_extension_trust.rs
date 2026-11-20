use crate::{cli, NativeExtension};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX_PLUGIN_BYTES: u64 = 512 * 1024 * 1024;
const MAX_APPROVALS_BYTES: u64 = 256 * 1024;
const APPROVALS_FILE: &str = "native-extension-approvals.json";
const APPROVALS_LOCK_FILE: &str = "native-extension-approvals.lock";

pub fn installed_native_extensions() -> Result<Vec<NativeExtension>, String> {
    let root = cli::config::agent_dir()
        .map_err(|error| error.to_string())?
        .join("extensions");
    let canonical_root = match fs::canonicalize(&root) {
        Ok(path) if path.is_dir() => path,
        Ok(_) => return Err("native extension store is not a directory".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("could not inspect native extension store: {error}")),
    };
    let packages =
        match cli::install::read_native_package_registry().map_err(|error| error.to_string())? {
            cli::install::NativePackageRegistry::Missing => return Ok(Vec::new()),
            cli::install::NativePackageRegistry::Valid(packages) => packages,
        };
    let approvals = read_approvals()?;
    let mut extensions = Vec::new();
    for package in packages {
        for artifact in package.artifacts {
            let relative = Path::new(&artifact);
            if relative.file_name().and_then(|name| name.to_str()) != Some(artifact.as_str())
                || relative
                    .extension()
                    .and_then(|extension| extension.to_str())
                    != Some(std::env::consts::DLL_EXTENSION)
            {
                continue;
            }
            let path = fs::canonicalize(canonical_root.join(relative)).map_err(|error| {
                format!("could not inspect installed native extension: {error}")
            })?;
            if !path.starts_with(&canonical_root) {
                return Err("native extension artifact escapes its install directory".to_owned());
            }
            let metadata = fs::metadata(&path)
                .map_err(|error| format!("could not inspect native extension: {error}"))?;
            if !metadata.is_file() || metadata.len() > MAX_PLUGIN_BYTES {
                return Err("native extension artifact is not a bounded regular file".to_owned());
            }
            let sha256 = digest_file(&path)?;
            let path_key = path.to_string_lossy().into_owned();
            extensions.push(NativeExtension {
                name: package.name.clone(),
                version: package.version.clone(),
                approved: approvals.get(&path_key) == Some(&sha256),
                path,
                sha256,
            });
        }
    }
    extensions.sort_by(|left, right| left.path.cmp(&right.path));
    extensions.dedup_by(|left, right| left.path == right.path);
    Ok(extensions)
}

pub fn set_native_extension_approval(
    path: &Path,
    expected_sha256: &str,
    approved: bool,
) -> Result<(), String> {
    let canonical = fs::canonicalize(path)
        .map_err(|error| format!("could not verify native extension: {error}"))?;
    let _lock = lock_approvals()?;
    let current = installed_native_extensions()?
        .into_iter()
        .find(|extension| extension.path == canonical)
        .ok_or_else(|| "native extension is no longer installed".to_owned())?;
    if current.sha256 != expected_sha256 {
        return Err(
            "native extension changed; review its current fingerprint before approval".into(),
        );
    }
    let path_key = canonical.to_string_lossy().into_owned();
    let mut approvals = read_approvals()?;
    let had_approval_entry = approvals.contains_key(&path_key);
    if approved {
        approvals.insert(path_key, current.sha256);
    } else {
        approvals.remove(&path_key);
    }
    write_approvals(&approvals)?;
    if had_approval_entry && !approved {
        crate::chat::notify_native_extension_approval_revoked();
    }
    Ok(())
}

pub fn approved_native_extensions() -> Result<Vec<PathBuf>, String> {
    Ok(installed_native_extensions()?
        .into_iter()
        .filter(|extension| extension.approved)
        .map(|extension| extension.path)
        .collect())
}

fn approvals_path() -> Result<PathBuf, String> {
    cli::config::agent_dir()
        .map(|directory| directory.join(APPROVALS_FILE))
        .map_err(|error| error.to_string())
}

fn lock_approvals() -> Result<File, String> {
    let directory = cli::config::agent_dir().map_err(|error| error.to_string())?;
    fs::create_dir_all(&directory).map_err(|error| {
        format!("could not create native extension settings directory: {error}")
    })?;
    let path = directory.join(APPROVALS_LOCK_FILE);
    if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err("native extension approval lock is not a regular file".to_owned());
    }
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(&path)
        .map_err(|error| format!("could not open native extension approval lock: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|error| {
                format!("could not protect native extension approval lock: {error}")
            })?;
    }
    fs2::FileExt::lock_exclusive(&file)
        .map_err(|error| format!("could not lock native extension approvals: {error}"))?;
    Ok(file)
}

fn read_approvals() -> Result<BTreeMap<String, String>, String> {
    let path = approvals_path()?;
    let mut file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => {
            return Err(format!(
                "could not read native extension approvals: {error}"
            ));
        }
    };
    let metadata = file
        .metadata()
        .map_err(|error| format!("could not inspect native extension approvals: {error}"))?;
    if !metadata.is_file() || metadata.len() > MAX_APPROVALS_BYTES {
        return Err("native extension approval file exceeds its size limit".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("native extension approval file permissions are too broad".to_owned());
        }
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    Read::take(&mut file, MAX_APPROVALS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("could not read native extension approvals: {error}"))?;
    if bytes.len() as u64 > MAX_APPROVALS_BYTES {
        return Err("native extension approval file exceeds its size limit".to_owned());
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| "native extension approval file is invalid".to_owned())
}

fn write_approvals(approvals: &BTreeMap<String, String>) -> Result<(), String> {
    let path = approvals_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "native extension approval file has no parent".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| {
        format!("could not create native extension settings directory: {error}")
    })?;
    let contents = serde_json::to_vec_pretty(approvals)
        .map_err(|_| "could not encode native extension approvals".to_owned())?;
    if contents.len() as u64 > MAX_APPROVALS_BYTES {
        return Err("native extension approval list exceeds its size limit".to_owned());
    }
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "system clock is before the Unix epoch".to_owned())?
        .as_nanos();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let (temporary_path, mut file) = (0..16)
        .find_map(|attempt| {
            let temporary_path = parent.join(format!(
                ".native-extension-approvals-{}-{timestamp}-{attempt}.tmp",
                std::process::id()
            ));
            match options.open(&temporary_path) {
                Ok(file) => Some(Ok((temporary_path, file))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(error)),
            }
        })
        .ok_or_else(|| "could not reserve a temporary approval file".to_owned())?
        .map_err(|error| format!("could not save native extension approvals: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|error| {
                let _ = fs::remove_file(&temporary_path);
                format!("could not protect native extension approvals: {error}")
            })?;
    }
    if let Err(error) = file.write_all(&contents).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!(
            "could not save native extension approvals: {error}"
        ));
    }
    drop(file);
    #[cfg(windows)]
    if fs::symlink_metadata(&path).is_ok() {
        fs::remove_file(&path)
            .map_err(|error| format!("could not replace native extension approvals: {error}"))?;
    }
    if let Err(error) = fs::rename(&temporary_path, &path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!(
            "could not save native extension approvals: {error}"
        ));
    }
    #[cfg(unix)]
    File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("could not sync native extension settings directory: {error}"))?;
    Ok(())
}

fn digest_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|error| format!("could not read native extension fingerprint: {error}"))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("could not hash native extension: {error}"))?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        if total > MAX_PLUGIN_BYTES {
            return Err("native extension exceeds its size limit".to_owned());
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
