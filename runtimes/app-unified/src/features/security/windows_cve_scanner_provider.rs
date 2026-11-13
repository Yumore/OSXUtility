use app_core::kudu_cve_scanner::{KuduCvePageResult, KuduCveQuery, KuduCveScannerProvider};
use app_platform_windows::{WindowsKuduCveScanner, WindowsKuduSettingsStore};

/// Reads existing Cloud credentials only after the user starts a query.
pub(super) struct ReadOnlySavedKuduCveScannerProvider;

impl KuduCveScannerProvider for ReadOnlySavedKuduCveScannerProvider {
    fn fetch(&self, query: &KuduCveQuery) -> Result<KuduCvePageResult, String> {
        let credentials = WindowsKuduSettingsStore.read_cloud_credentials_readonly()?;
        WindowsKuduCveScanner::from_saved_credentials(credentials)?.fetch(query)
    }
}
