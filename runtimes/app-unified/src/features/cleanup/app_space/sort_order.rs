#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum SortOrder {
    #[default]
    CacheSize,
    InstalledSize,
    Name,
}
