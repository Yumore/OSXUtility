//! Hosts snapshots. Names are identifiers within a platform-owned directory, never paths.
use crate::hosts_update::MAX_SOURCE_BYTES;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^hosts-[0-9]{16,22}-(manual|update|restore)-([0-9a-f]{64})\.bak$").unwrap()
});
static LEGACY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:hosts-[0-9]{1,10}-[0-9]{16,22}|[Hh]osts-[0-9]{17}-(?:[0-9a-fA-F]{32}|[0-9a-f]{1,8}-[0-9]{16,22}))\.bak$").unwrap()
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Manual,
    Update,
    Restore,
    Legacy,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub name: String,
    pub modified_ms: u64,
    pub size: u64,
    pub kind: Kind,
}

fn parse(name: &str) -> Option<(Kind, Option<&str>)> {
    if let Some(groups) = NAME.captures(name) {
        let kind = match &groups[1] {
            "manual" => Kind::Manual,
            "update" => Kind::Update,
            _ => Kind::Restore,
        };
        Some((kind, Some(groups.get(2)?.as_str())))
    } else {
        LEGACY.is_match(name).then_some((Kind::Legacy, None))
    }
}

fn redirected(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

fn directory(dir: &Path, create: bool) -> Result<bool, String> {
    if !dir.is_absolute() || dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Invalid Hosts backup directory".into());
    }
    for part in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = match fs::symlink_metadata(part) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if !create {
                    return Ok(false);
                }
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(part).map_err(|e| e.to_string())?;
                fs::symlink_metadata(part).map_err(|e| e.to_string())?
            }
            other => other.map_err(|e| e.to_string())?,
        };
        if !meta.is_dir() || redirected(&meta) {
            return Err("Unsafe Hosts backup directory".into());
        }
    }
    Ok(true)
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return false;
        }
    }
    meta.is_file() && !redirected(meta) && meta.len() <= MAX_SOURCE_BYTES as u64
}

pub fn list(dir: &Path) -> Result<Vec<Entry>, String> {
    if !directory(dir, false)? {
        return Ok(vec![]);
    }
    let mut entries = Vec::new();
    for file in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let file = file.map_err(|e| e.to_string())?;
        let Ok(name) = file.file_name().into_string() else {
            continue;
        };
        let Some((kind, _)) = parse(&name) else {
            continue;
        };
        let meta = fs::symlink_metadata(file.path()).map_err(|e| e.to_string())?;
        if !regular(&meta) {
            continue;
        }
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64);
        entries.push(Entry {
            name,
            modified_ms,
            size: meta.len(),
            kind,
        });
    }
    entries.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| b.name.cmp(&a.name))
    });
    Ok(entries)
}

pub fn load(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let (_, expected) = parse(name).ok_or("Invalid Hosts backup name")?;
    if !directory(dir, false)? {
        return Err("Missing Hosts backup directory".into());
    }
    let path = dir.join(name);
    if !regular(&fs::symlink_metadata(&path).map_err(|e| e.to_string())?) {
        return Err("Unsafe or oversized Hosts backup".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !regular(&meta) {
        return Err("Invalid Hosts backup".into());
    }
    let mut bytes = vec![];
    file.take(MAX_SOURCE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != meta.len()
        || expected.is_some_and(|digest| digest != format!("{:x}", Sha256::digest(&bytes)))
    {
        return Err("Hosts backup changed or failed SHA-256 verification".into());
    }
    Ok(bytes)
}

pub fn save(dir: &Path, kind: Kind, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err("Hosts exceeds 1 MiB".into());
    }
    let tag = match kind {
        Kind::Update => "update",
        Kind::Manual => "manual",
        Kind::Restore => "restore",
        Kind::Legacy => return Err("Cannot create legacy backups".into()),
    };
    directory(dir, true)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let name = format!("hosts-{stamp}-{tag}-{:x}.bak", Sha256::digest(bytes));
    let path = dir.join(&name);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    if load(dir, &name)? != bytes {
        return Err("Hosts backup verification failed".into());
    }
    Ok(path)
}

pub fn delete(dir: &Path, name: &str, expected: &[u8]) -> Result<(), String> {
    if load(dir, name)? != expected {
        return Err("Backup changed since preview".into());
    }
    fs::remove_file(dir.join(name)).map_err(|e| e.to_string())
}
