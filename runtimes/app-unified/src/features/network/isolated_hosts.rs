//! File transport for the packaged E2E session. No network, elevation or DNS operations.
use super::{create_private, hash, preview_bytes, read_hosts};
use app_core::hosts_update::HostsUpdatePreview;
use std::{fs, path::Path};

const ORIGINAL: &[u8] = b"# isolated fixture\r\n127.0.0.1 keep.test\r\n";
const SOURCE: &[u8] = b"# fetch-github-hosts begin\n192.0.2.42 fixture.test\n192.0.2.43 keep.test\n# fetch-github-hosts end\n";

pub(super) fn preview(dir: &Path) -> Result<HostsUpdatePreview, String> {
    let path = dir.join("hosts");
    let current = read_hosts(&path)?;
    let backup = dir.join("original.bak");
    let update = preview_bytes(&path, ORIGINAL, SOURCE)?;
    if !backup.try_exists().map_err(|e| e.to_string())? {
        if current != ORIGINAL {
            return Err("unexpected initial Hosts contents".into());
        }
        return Ok(update);
    }
    // Restore only the verified backup from this transaction. Refuse intervening edits.
    let bytes = read_hosts(&backup)?;
    if hash(&bytes) != update.original_hash || current != update.result_bytes {
        return Err("backup or current Hosts changed before restore".into());
    }
    Ok(HostsUpdatePreview {
        source_label: "Restore isolated backup".into(),
        hosts_path: update.hosts_path,
        original_hash: update.result_hash,
        source_hash: hash(&bytes),
        result_hash: update.original_hash,
        result_bytes: bytes,
        source_entries: vec![],
        applied: vec![],
        conflicts: vec![],
        replaced: update
            .applied
            .iter()
            .map(|m| format!("{} {}", m.address, m.hostname))
            .collect(),
    })
}

pub(super) fn apply(dir: &Path, expected: &HostsUpdatePreview) -> Result<Vec<u8>, String> {
    if preview(dir)? != *expected {
        return Err("isolated Hosts preview changed".into());
    }
    let path = dir.join("hosts");
    let current = read_hosts(&path)?;
    if hash(&current) != expected.original_hash {
        return Err("isolated Hosts changed".into());
    }
    let backup = dir.join(if expected.source_entries.is_empty() {
        "updated.bak"
    } else {
        "original.bak"
    });
    create_private(&backup, &current)?;
    let stage = dir.join("hosts.stage");
    create_private(&stage, &expected.result_bytes)?;
    if read_hosts(&backup)? != current
        || read_hosts(&path)? != current
        || hash(&read_hosts(&stage)?) != expected.result_hash
    {
        return Err("isolated Hosts transaction changed".into());
    }
    fs::rename(stage, &path).map_err(|e| e.to_string())?;
    let actual = read_hosts(&path)?;
    if actual != expected.result_bytes {
        return Err("isolated Hosts verification failed".into());
    }
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_stale_preview_and_corrupt_backup() {
        let fixture = tempfile::tempdir().unwrap();
        let dir = fixture.path();
        let hosts = dir.join("hosts");
        fs::write(&hosts, ORIGINAL).unwrap();
        let update = preview(dir).unwrap();
        fs::write(&hosts, b"edited").unwrap();
        assert!(apply(dir, &update).is_err());
        assert!(!dir.join("original.bak").exists());
        fs::write(&hosts, &update.result_bytes).unwrap();
        fs::write(dir.join("original.bak"), ORIGINAL).unwrap();
        let restore = preview(dir).unwrap();
        fs::write(dir.join("original.bak"), b"wrong").unwrap();
        assert!(apply(dir, &restore).is_err());
        assert_eq!(fs::read(hosts).unwrap(), update.result_bytes);
        assert!(!dir.join("updated.bak").exists());
    }
}
