#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AndroidLegacyBackupDiscovery {
    pub legacy_root_present: bool,
    pub recognized_backup_directories: usize,
    pub recognized_regular_files: usize,
    pub scan_limited: bool,
}
