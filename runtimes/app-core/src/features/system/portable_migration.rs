use crate::installed_applications::PortableMigrationCandidate;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortableMigrationResult {
    pub name: String,
    pub source_path: String,
    pub target_path: String,
    pub quarantine_path: Option<String>,
    pub manifest_path: Option<String>,
    pub file_count: usize,
    pub byte_count: u64,
    pub succeeded: bool,
    pub message: String,
}

pub trait PortableMigrationExecutor: Send + Sync {
    fn apply(
        &self,
        candidate: &PortableMigrationCandidate,
        run_id: &str,
    ) -> PortableMigrationResult;

    fn restore(&self, manifest_path: &str) -> PortableMigrationResult;

    fn restore_with_config_directory(
        &self,
        manifest_path: &str,
        _config_directory: Option<&std::path::Path>,
    ) -> PortableMigrationResult {
        self.restore(manifest_path)
    }
}
