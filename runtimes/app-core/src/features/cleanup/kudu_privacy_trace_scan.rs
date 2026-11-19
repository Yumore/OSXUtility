use crate::kudu_privacy_trace_candidate::KuduPrivacyTraceCandidate;
use crate::kudu_privacy_trace_summary::KuduPrivacyTraceSummary;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduPrivacyTraceScan {
    pub scan_id: String,
    pub candidates: Vec<KuduPrivacyTraceCandidate>,
    pub read_only_summaries: Vec<KuduPrivacyTraceSummary>,
}
