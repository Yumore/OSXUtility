#[repr(C)]
#[derive(Clone, Copy)]
pub(super) union FieldKey {
    pub(super) bytes: [u8; 4],
    integer: u32,
}

impl FieldKey {
    pub(super) const fn from_bytes(bytes: [u8; 4]) -> Self {
        Self { bytes }
    }
}
