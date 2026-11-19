#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduPrivacyTraceCleanResult {
    pub removed_count: usize,
    pub skipped_count: usize,
    pub cancelled: bool,
    pub removed_ids: Vec<String>,
}
