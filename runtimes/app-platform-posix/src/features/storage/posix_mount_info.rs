use std::path::PathBuf;

pub(super) struct MountInfo {
    pub(super) volume_id: String,
    pub(super) mount_id: String,
    pub(super) root: PathBuf,
}
