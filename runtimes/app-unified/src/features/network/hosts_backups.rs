//! Restore plans bind the selected file, system target and both byte snapshots.
use super::{hash, managed_block_fingerprint, read_hosts, sandbox, ManagedBlockFingerprint};
use app_core::hosts_backup::{self, Entry, Kind};
use std::path::{Path, PathBuf};

pub(crate) fn directory() -> Result<PathBuf, String> {
    if let Some(root) = sandbox::root() {
        return Ok(sandbox::directory(root)?.join("backups"));
    }
    #[cfg(windows)]
    {
        app_platform_windows::hosts_backup_directory().map_err(|e| e.to_string())
    }
    #[cfg(unix)]
    {
        let home = PathBuf::from(std::env::var_os("HOME").ok_or("Home directory unavailable.")?);
        #[cfg(target_os = "macos")]
        {
            Ok(home.join("Library/Application Support/OSXUtility/backups/hosts"))
        }
        #[cfg(target_os = "linux")]
        {
            Ok(std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(".local/share"))
                .join("osxutility/backups/hosts"))
        }
    }
}

fn target() -> Result<PathBuf, String> {
    if let Some(root) = sandbox::root() {
        return Ok(sandbox::directory(root)?.join("hosts"));
    }
    #[cfg(windows)]
    {
        app_platform_windows::hosts_system_file().map_err(|e| e.to_string())
    }
    #[cfg(unix)]
    {
        Ok(PathBuf::from("/etc/hosts"))
    }
}

pub(crate) fn list() -> Result<Vec<Entry>, String> {
    hosts_backup::list(&directory()?)
}

pub(crate) fn create() -> Result<(), String> {
    let bytes = read_hosts(&target()?)?;
    hosts_backup::save(&directory()?, Kind::Manual, &bytes)?;
    Ok(())
}

fn decode(bytes: &[u8]) -> Result<String, String> {
    #[cfg(windows)]
    {
        app_platform_windows::decode_hosts_backup(bytes).map_err(|e| e.to_string())
    }
    #[cfg(unix)]
    {
        String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())
    }
}

fn validate(text: &str) -> Result<(), String> {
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
    if matches!(
        managed_block_fingerprint(text.as_bytes())?,
        ManagedBlockFingerprint::Invalid
    ) {
        return Err("Invalid managed block markers".into());
    }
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

#[derive(Clone)]
pub(crate) struct Preview {
    pub entry: Entry,
    pub target: PathBuf,
    directory: PathBuf,
    current: Vec<u8>,
    bytes: Vec<u8>,
    pub current_hash: String,
    pub backup_hash: String,
    pub text: String,
    pub invalid: Option<String>,
}

impl Preview {
    pub fn load(entry: Entry) -> Result<Self, String> {
        Self::read(&directory()?, &target()?, entry)
    }

    fn read(dir: &Path, path: &Path, entry: Entry) -> Result<Self, String> {
        let bytes = hosts_backup::load(dir, &entry.name)?;
        let current = read_hosts(path)?;
        let (text, invalid) = match decode(&bytes) {
            Ok(text) => {
                let error = validate(&text).err();
                (text, error)
            }
            Err(e) => (String::new(), Some(e)),
        };
        Ok(Self {
            entry,
            target: path.to_owned(),
            directory: dir.to_owned(),
            current_hash: hash(&current),
            backup_hash: hash(&bytes),
            current,
            bytes,
            text,
            invalid,
        })
    }

    pub fn delete(&self) -> Result<(), String> {
        if self.directory != directory()? {
            return Err("Backup directory changed".into());
        }
        hosts_backup::delete(&self.directory, &self.entry.name, &self.bytes)
    }

    fn recheck(&self, dir: &Path, path: &Path) -> Result<(), String> {
        if self.directory != dir
            || self.target != path
            || self.bytes == self.current
            || self.current != read_hosts(path)?
            || self.bytes != hosts_backup::load(dir, &self.entry.name)?
        {
            return Err("Hosts or selected backup changed. Refresh the preview.".into());
        }
        validate(&decode(&self.bytes)?)
    }

    pub fn restore(&self) -> Result<String, String> {
        self.recheck(&directory()?, &target()?)?;
        #[cfg(windows)]
        if sandbox::root().is_none() {
            let result = app_platform_windows::restore_hosts_backup(
                &self.entry.name,
                &self.current,
                &self.bytes,
            )
            .map_err(|e| e.to_string())?;
            let warning = super::persist_managed_block_fingerprint(decode(&self.bytes)?.as_bytes())
                .err()
                .map(|e| format!(" Fingerprint: {e}"))
                .unwrap_or_default();
            return Ok(format!("{result}{warning}"));
        }
        super::commit(&self.current, &self.bytes, Kind::Restore)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const OLD: &[u8] = b"# example\r\n127.0.0.1 one.test two.test\r\n::1 localhost\r\n";
    const CURRENT: &[u8] = b"192.0.2.1 new.test\n";
    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let current = root.join("hosts");
        fs::write(&current, CURRENT).unwrap();
        (temp, root.join("backups"), current)
    }

    // A child owns the process-wide sandbox. No test in the parent changes HOME or cwd.
    #[test]
    fn isolated_backup_round_trip() {
        if std::env::var_os("OSXUTILITY_BACKUP_TEST_CHILD").is_some() {
            sandbox::install().unwrap();
            assert!(sandbox::root().is_some());
            let update = crate::hosts::preview().unwrap();
            crate::hosts::apply(&update).unwrap();
            assert!(crate::hosts::apply(&update).is_err());
            let entry = list().unwrap().pop().unwrap();
            assert_eq!(entry.kind, Kind::Update);
            let plan = Preview::load(entry).unwrap();
            plan.restore().unwrap();
            assert!(plan.restore().is_err());
            assert_eq!(read_hosts(&target().unwrap()).unwrap(), OLD);
            let rollback = list()
                .unwrap()
                .into_iter()
                .find(|e| e.kind == Kind::Restore)
                .unwrap();
            assert_eq!(
                hosts_backup::load(&directory().unwrap(), &rollback.name).unwrap(),
                update.result_bytes
            );
            create().unwrap();
            let manual = list()
                .unwrap()
                .into_iter()
                .find(|e| e.kind == Kind::Manual)
                .unwrap();
            Preview::load(manual).unwrap().delete().unwrap();
            assert_eq!(list().unwrap().len(), 2);
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        fs::create_dir_all(dir.join("case/empty")).unwrap();
        fs::create_dir_all(dir.join("isolated/trash")).unwrap();
        for name in ["case/keep", "case/large.bin", "file"] {
            fs::write(dir.join(name), CURRENT).unwrap();
        }
        fs::write(dir.join("isolated/hosts"), OLD).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "hosts::backups::tests::isolated_backup_round_trip",
            ])
            .env("OSXUTILITY_BACKUP_TEST_CHILD", "1")
            .env("OSXUTILITY_E2E_DIR", &dir)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(
            hosts_backup::list(&dir.join("isolated/backups"))
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn preview_binds_both_snapshots_and_target() {
        let (_tmp, dir, path) = fixture();
        let saved = hosts_backup::save(&dir, Kind::Update, OLD).unwrap();
        let entry = hosts_backup::list(&dir).unwrap().pop().unwrap();
        let preview = Preview::read(&dir, &path, entry.clone()).unwrap();
        assert!(preview.recheck(&dir, &path).is_ok());
        assert!(preview.recheck(&dir, &saved).is_err());
        fs::write(&path, OLD).unwrap();
        assert!(preview.recheck(&dir, &path).is_err());
        assert!(Preview::read(&dir, &path, entry)
            .unwrap()
            .recheck(&dir, &path)
            .is_err());
        fs::write(&path, CURRENT).unwrap();
        fs::write(&saved, CURRENT).unwrap();
        assert!(preview.recheck(&dir, &path).is_err());
        assert!(hosts_backup::delete(&dir, &preview.entry.name, OLD).is_err());
        assert_eq!(fs::read(path).unwrap(), CURRENT);
    }

    #[test]
    fn legacy_snapshots_need_fresh_content_and_exact_names() {
        let (_tmp, dir, _) = fixture();
        fs::create_dir(&dir).unwrap();
        for name in [
            "hosts-123-1712345678901234567.bak",
            "Hosts-20261111111111111-0123456789abcdef0123456789abcdef.bak",
            "hosts-20261111111111111-1ab-1712345678901234567.bak",
        ] {
            fs::write(dir.join(name), OLD).unwrap();
        }
        fs::write(dir.join("unrelated.bak"), OLD).unwrap();
        let entries = hosts_backup::list(&dir).unwrap();
        assert_eq!(entries.len(), 3);
        for entry in entries {
            assert_eq!(entry.kind, Kind::Legacy);
            assert_eq!(hosts_backup::load(&dir, &entry.name).unwrap(), OLD);
            assert!(hosts_backup::delete(&dir, &entry.name, CURRENT).is_err());
            hosts_backup::delete(&dir, &entry.name, OLD).unwrap();
        }
        for name in [
            "../hosts",
            "unrelated.bak",
            "/etc/hosts",
            "..\\hosts-123-1712345678901234567.bak",
        ] {
            assert!(hosts_backup::load(&dir, name).is_err());
            assert!(hosts_backup::delete(&dir, name, OLD).is_err());
        }
        assert!(dir.join("unrelated.bak").is_file());
    }

    #[test]
    fn invalid_backups_cannot_replace_hosts() {
        assert!(validate(std::str::from_utf8(OLD).unwrap()).is_ok());
        for bad in [
            "",
            "1.2.3.4",
            "bad.ip x",
            "127.0.0.1 x\0",
            "127.0.0.1 x ../bad",
            "# AntiDefender Hosts begin\n127.0.0.1 test",
        ] {
            assert!(validate(bad).is_err());
        }
        let (_tmp, dir, _) = fixture();
        assert!(hosts_backup::save(
            &dir,
            Kind::Manual,
            &vec![0; app_core::hosts_update::MAX_SOURCE_BYTES + 1]
        )
        .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_redirected_directories_links_and_hardlinks() {
        use std::os::unix::fs::symlink;
        let (_tmp, dir, path) = fixture();
        let saved = hosts_backup::save(&dir, Kind::Restore, OLD).unwrap();
        let name = saved.file_name().unwrap().to_str().unwrap();
        let link = dir.with_file_name("redirected");
        symlink(&dir, &link).unwrap();
        assert!(hosts_backup::list(&link).is_err());
        assert!(hosts_backup::save(&link, Kind::Manual, OLD).is_err());
        fs::hard_link(&saved, dir.join("extra")).unwrap();
        assert!(hosts_backup::load(&dir, name).is_err());
        fs::remove_file(&saved).unwrap();
        symlink(&path, &saved).unwrap();
        assert!(hosts_backup::load(&dir, name).is_err());
        assert!(hosts_backup::list(&dir).unwrap().is_empty());
    }
}
