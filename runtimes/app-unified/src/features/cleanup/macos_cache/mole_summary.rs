use std::path::PathBuf;

pub(super) struct MoleSummary {
    pub(super) version: String,
    pub(super) executable: PathBuf,
    pub(super) preview_paths: usize,
    pub(super) files_added: usize,
}
