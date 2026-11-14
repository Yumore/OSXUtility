use std::path::PathBuf;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Entry {
    pub(super) path: PathBuf,
    pub(super) hash: Option<[u8; 20]>,
    pub(super) bytes: u64,
    pub(super) directory: bool,
}
