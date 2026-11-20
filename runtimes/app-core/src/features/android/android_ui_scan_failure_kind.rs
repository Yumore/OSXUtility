/// Coarse failure classes for the read-only Android page scanner.
/// The raw ADB error and accessibility-service identifiers are deliberately excluded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidUiScanFailureKind {
    DeviceLocked,
    DeviceLockUnverified,
    PageOwnerUnverified,
    PageChanged,
    UnsafeScrollRegion,
    InputInjectionBlocked,
    ScreenReaderUnavailable,
    Cancelled,
    Other,
}
