use crate::kudu_privacy_trace_kind::KuduPrivacyTraceKind;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPrivacyTraceSummary {
    pub kind: KuduPrivacyTraceKind,
    pub entry_count: usize,
}
