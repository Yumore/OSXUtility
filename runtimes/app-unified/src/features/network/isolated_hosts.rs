//! Only the network and privileged file replacement are substituted in the GUI test.
use super::{create_private, preview_bytes, read_hosts};
use app_core::hosts_update::HostsUpdatePreview;
use std::{fs, path::Path};

const SOURCE: &[u8] = b"# fetch-github-hosts begin\n192.0.2.42 fixture.test\n192.0.2.43 keep.test\n# fetch-github-hosts end\n";

pub(super) fn preview(dir: &Path) -> Result<HostsUpdatePreview, String> {
    let path = dir.join("hosts");
    preview_bytes(&path, &read_hosts(&path)?, SOURCE)
}

pub(super) fn replace(dir: &Path, original: &[u8], result: &[u8]) -> Result<(), String> {
    let path = dir.join("hosts");
    let stage = dir.join("hosts.stage");
    create_private(&stage, result)?;
    if read_hosts(&path)? != original || read_hosts(&stage)? != result {
        return Err("isolated Hosts transaction changed".into());
    }
    fs::rename(stage, &path).map_err(|e| e.to_string())?;
    if read_hosts(&path)? != result {
        return Err("isolated Hosts verification failed".into());
    }
    Ok(())
}
