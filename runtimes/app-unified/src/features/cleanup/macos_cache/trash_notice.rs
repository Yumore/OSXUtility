pub(super) struct TrashNotice {
    pub(super) moved: usize,
    pub(super) bytes_moved: u64,
    pub(super) failures: Vec<String>,
}
