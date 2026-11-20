use std::ffi::CString;
use std::fs::File;
use std::path::PathBuf;

pub(super) struct ScanDirectory {
    pub(super) file: File,
    pub(super) parent: Option<File>,
    pub(super) name_in_parent: Option<CString>,
    pub(super) relative: PathBuf,
    pub(super) depth: usize,
    pub(super) device: u64,
    pub(super) inode: u64,
}
