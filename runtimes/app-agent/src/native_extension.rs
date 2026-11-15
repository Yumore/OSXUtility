use std::path::PathBuf;

/// Installed native plugin metadata and its per-file approval fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeExtension {
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    pub sha256: String,
    pub approved: bool,
}
