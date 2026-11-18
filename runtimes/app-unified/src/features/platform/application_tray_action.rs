#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Restore,
    ToggleVisibility,
    Quit,
}
