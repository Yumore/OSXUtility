use crate::cancellation::CancellationToken;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDiskDrive {
    pub root: String,
    pub label: String,
    pub is_system: bool,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDiskNode {
    pub name: String,
    pub path: String,
    pub is_directory: bool,
    pub size_bytes: u64,
    pub children: Vec<KuduDiskNode>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDiskFileType {
    pub extension: String,
    pub total_bytes: u64,
    pub file_count: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDiskProgress {
    pub phase: String,
    pub current_path: String,
    pub items_found: usize,
    pub size_bytes: u64,
}

pub trait KuduDiskAnalyzerProvider: Send + Sync {
    fn drives(&self) -> Result<Vec<KuduDiskDrive>, String>;

    fn analyze(
        &self,
        drive: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduDiskProgress),
    ) -> Result<KuduDiskNode, String>;

    fn file_types(
        &self,
        drive: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduDiskProgress),
    ) -> Result<Vec<KuduDiskFileType>, String>;
}
