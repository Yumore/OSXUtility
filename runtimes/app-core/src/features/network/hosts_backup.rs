//! Hosts snapshots. Names are identifiers within a platform-owned directory, never paths.
use crate::hosts_update::MAX_SOURCE_BYTES;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

const WRITTEN_START: &str = "# AntiDefender Hosts begin";
const WRITTEN_END: &str = "# AntiDefender Hosts end";
pub const BLOCK_START: &str = "# fetch-github-hosts begin";
pub const BLOCK_END: &str = "# fetch-github-hosts end";

/// Use the same marker rules for rollback eligibility and integrity tracking.
pub fn managed_block(content: &str) -> Result<Option<String>, String> {
    let normalized = content
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines = normalized.split('\n').collect::<Vec<_>>();
    let starts = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| matches!(*line, BLOCK_START | WRITTEN_START).then_some(index))
        .collect::<Vec<_>>();
    let ends = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| matches!(*line, BLOCK_END | WRITTEN_END).then_some(index))
        .collect::<Vec<_>>();
    if starts.is_empty() && ends.is_empty() {
        return Ok(None);
    }
    if starts.len() != 1
        || ends.len() != 1
        || starts[0] >= ends[0]
        || !matches!(
            (lines[starts[0]], lines[ends[0]]),
            (BLOCK_START, BLOCK_END) | (WRITTEN_START, WRITTEN_END)
        )
    {
        return Err("Invalid managed block markers".into());
    }
    let block = lines[starts[0]..=ends[0]].join("\n");
    Ok(Some(block))
}

pub fn validate(text: &str) -> Result<(), String> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty()
        || text.contains([
            '\u{202e}', '\u{202d}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
        ])
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
    {
        return Err("Empty Hosts backup or invalid control characters".into());
    }
    managed_block(text)?;
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let mut parts = line.split('#').next().unwrap_or("").split_whitespace();
        let Some(address) = parts.next() else {
            continue;
        };
        let mut names = parts.peekable();
        if address.parse::<std::net::IpAddr>().is_err()
            || names.peek().is_none()
            || names.any(|name| {
                let name = name.strip_suffix('.').unwrap_or(name);
                name.len() > 253
                    || name.split('.').any(|label| {
                        label.is_empty()
                            || label.len() > 63
                            || label.starts_with('-')
                            || label.ends_with('-')
                            || !label
                                .chars()
                                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
                    })
            })
        {
            return Err(format!("Invalid Hosts mapping on line {}", i + 1));
        }
    }
    Ok(())
}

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
