//! The E2E entry point installs the fixture once, before any worker starts.
//! Ordinary startup never consults the test environment variable.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

static ROOT: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn install() -> Result<(), String> {
    let root = std::env::var_os("OSXUTILITY_E2E_DIR").ok_or("missing isolated test directory")?;
    let root = Path::new(&root).canonicalize().map_err(|e| e.to_string())?;
    if root.parent().is_none() || Path::new(".").canonicalize().as_ref().ok() != Some(&root) {
        return Err("unexpected E2E working directory".into());
    }
    for name in [
        "case",
        "case/empty",
        "case/keep",
        "case/large.bin",
        "file",
        "isolated",
        "isolated/hosts",
        "isolated/trash",
    ] {
        let path = root.join(name);
        if path.canonicalize().as_ref().ok() != Some(&path) || path.is_symlink() {
            return Err(format!("missing or redirected E2E fixture: {name}"));
        }
    }
    for name in [
        "file.zip",
        "file (1)",
        "isolated/original.bak",
        "isolated/updated.bak",
        "isolated/trash/empty",
        "isolated/trash/large.bin",
        "isolated/fingerprint",
    ] {
        if !matches!(fs::symlink_metadata(root.join(name)), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(format!("expected fresh E2E fixture: {name}"));
        }
    }
    ROOT.set(root)
        .map_err(|_| "E2E fixture already installed".to_owned())
}

pub(crate) fn root() -> Option<&'static Path> {
    ROOT.get().map(PathBuf::as_path)
}

pub(crate) fn directory(root: &Path) -> Result<PathBuf, String> {
    let dir = root.join("isolated");
    if !dir.is_dir() || dir.is_symlink() || dir.canonicalize().as_ref().ok() != Some(&dir) {
        return Err("invalid E2E storage directory".into());
    }
    Ok(dir)
}

pub(crate) fn trash(root: &Path, path: &Path) -> Result<(), String> {
    let trash = directory(root)?.join("trash");
    let name = if path == root.join("case/empty") && path.is_dir() {
        "empty"
    } else if path == root.join("case/large.bin") && path.is_file() {
        "large.bin"
    } else {
        return Err("refusing unexpected E2E trash target".into());
    };
    let dest = trash.join(name);
    if trash.canonicalize().as_ref().ok() != Some(&trash)
        || path.canonicalize().as_deref().ok() != Some(path)
        || !matches!(fs::symlink_metadata(&dest), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        return Err("refusing unexpected E2E trash move".into());
    }
    fs::rename(path, dest).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_rejects_unlisted_paths_and_existing_destinations() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("isolated/trash/empty")).unwrap();
        fs::create_dir_all(root.join("case/empty")).unwrap();
        fs::write(root.join("case/keep"), b"keep").unwrap();
        assert!(trash(&root, &root.join("case/keep")).is_err());
        assert!(trash(&root, &root.join("case/empty")).is_err());
        assert!(root.join("case/empty").exists());
        assert!(root.join("case/keep").exists());
    }
}
