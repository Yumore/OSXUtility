#[cfg(target_os = "linux")]
pub(super) struct LinuxMount {
    pub(super) id: Vec<u8>,
    pub(super) device: Vec<u8>,
    pub(super) fs_root: Vec<u8>,
    pub(super) mountpoint: Vec<u8>,
    pub(super) filesystem: Vec<u8>,
}
