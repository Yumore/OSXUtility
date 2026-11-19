use crate::kudu_privacy_trace_candidate::KuduPrivacyTraceCandidate;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduPrivacyTraceScan {
    pub scan_id: String,
    pub candidates: Vec<KuduPrivacyTraceCandidate>,
}
