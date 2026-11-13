#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidBackupSummary {
    pub backup_id: String,
    pub model: String,
    pub android_release: String,
    pub created_at_unix_ms: u64,
    pub entry_count: usize,
}
