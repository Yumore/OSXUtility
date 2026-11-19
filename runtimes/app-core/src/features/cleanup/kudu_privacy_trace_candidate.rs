use crate::kudu_privacy_trace_kind::KuduPrivacyTraceKind;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPrivacyTraceCandidate {
    pub id: String,
    pub kind: KuduPrivacyTraceKind,
    pub size_bytes: u64,
    pub entry_count: Option<usize>,
}
