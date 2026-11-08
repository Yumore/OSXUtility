use std::path::Path;
#[cfg(windows)]
use std::path::{Component, PathBuf};

pub(crate) fn path_is_under_local_drive(path: &str, root: &str) -> bool {
    let path = path.trim();
    if !has_local_drive_prefix(path, root) {
        return false;
    }

    !path_has_reparse_or_unreadable_component(Path::new(path), false)
}

pub(crate) fn existing_directory_is_under_local_drive(path: &str, root: &str) -> bool {
    let path = path.trim();
    if !has_local_drive_prefix(path, root) {
        return false;
    }

    !path_has_reparse_or_unreadable_component(Path::new(path), true)
}

fn has_local_drive_prefix(path: &str, root: &str) -> bool {
    if path.starts_with("\\\\") || path.starts_with("//") {
        return false;
    }

    let bytes = path.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return false;
    }

    let root = root.trim().trim_end_matches(['\\', '/']);
    if root.len() != 2 || !root.eq_ignore_ascii_case(&path[..2]) {
        return false;
    }

    true
}

#[cfg(windows)]
fn path_has_reparse_or_unreadable_component(path: &Path, require_existing_directory: bool) -> bool {
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return true;
    }

    let path_text = path.to_string_lossy();
    let Some(volume_root) = path_text.get(..3) else {
        return true;
    };
    let mut current = PathBuf::from(volume_root);
    let mut last_metadata = match path_component_metadata(&current) {
        Ok(Some(metadata)) if !is_reparse_point(&metadata) => metadata,
        _ => return true,
    };

    for component in path.components().skip(2) {
        match component {
            Component::CurDir => {}
            // Automatic checks fail closed on ambiguous traversal. Manual actions keep their
            // existing path handling and remain available to the user.
            Component::ParentDir => return true,
            Component::Normal(_) => {
                current.push(component.as_os_str());
                last_metadata = match path_component_metadata(&current) {
                    Ok(Some(metadata)) if !is_reparse_point(&metadata) => metadata,
                    Ok(None) if !require_existing_directory => return false,
                    _ => return true,
                };
            }
            Component::Prefix(_) | Component::RootDir => return true,
        }
    }

    require_existing_directory && !last_metadata.is_dir()
}

#[cfg(windows)]
fn path_component_metadata(path: &Path) -> std::io::Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }

    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn path_has_reparse_or_unreadable_component(
    _path: &Path,
    _require_existing_directory: bool,
) -> bool {
    true
}
