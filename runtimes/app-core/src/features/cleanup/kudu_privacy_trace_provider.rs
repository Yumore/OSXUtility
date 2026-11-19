use crate::cancellation::CancellationToken;
use crate::kudu_privacy_trace_clean_result::KuduPrivacyTraceCleanResult;
use crate::kudu_privacy_trace_scan::KuduPrivacyTraceScan;

pub trait KuduPrivacyTraceProvider: Send + Sync {
    fn is_supported(&self) -> bool;
    fn can_clean(&self) -> bool;
    fn scan(&self, cancellation: &CancellationToken) -> Result<KuduPrivacyTraceScan, String>;
    fn clean_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        explicitly_confirmed: bool,
        cancellation: &CancellationToken,
    ) -> Result<KuduPrivacyTraceCleanResult, String>;
}
