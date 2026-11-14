use super::entry::Entry;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub(super) entries: Vec<Entry>,
    pub(super) declared_bytes: u64,
}
