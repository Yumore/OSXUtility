use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NetworkCleanupKind {
    DnsCache,
    WifiProfile,
    ArpCache,
    NetworkHistory,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkCleanupItem {
    pub id: String,
    pub kind: NetworkCleanupKind,
    pub label: String,
    pub detail: String,
    pub selected_by_default: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkCleanupScan {
    pub items: Vec<NetworkCleanupItem>,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub dns_configuration: Vec<DnsAdapterConfiguration>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsAdapterConfiguration {
    pub interface_name: String,
    pub servers: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DnsProbeOutcome {
    Connected,
    TimedOut,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsProbeResult {
    pub provider: String,
    pub server: String,
    pub outcome: DnsProbeOutcome,
    #[serde(default)]
    pub connect_time_ms: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsBenchmarkResult {
    pub probes: Vec<DnsProbeResult>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkCleanupResult {
    pub cleaned: usize,
    pub failed: usize,
    pub details: Vec<String>,
}

pub trait KuduNetworkCleanupProvider: Send + Sync {
    fn scan(&self) -> Result<NetworkCleanupScan, String>;
    fn clean(&self, item_ids: &[String]) -> Result<NetworkCleanupResult, String>;

    /// Compares TCP port 53 connection times to a fixed pair of public resolvers.
    ///
    /// This is a read-only network probe; it does not query DNS, change adapter configuration,
    /// or persist results. Providers without a supported implementation may keep the default.
    fn benchmark_dns(&self) -> Result<DnsBenchmarkResult, String> {
        Err("当前平台不支持 DNS 连接延迟测试。".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_cleanup_items_round_trip_as_camel_case() {
        let item = NetworkCleanupItem {
            id: "dns-cache-1".to_owned(),
            kind: NetworkCleanupKind::DnsCache,
            label: "DNS Resolver Cache".to_owned(),
            detail: "3 cached entries".to_owned(),
            selected_by_default: true,
        };
        let value = serde_json::to_value(&item).unwrap();
        assert_eq!(value["kind"], "dns-cache");
        assert_eq!(value["selectedByDefault"], true);
        assert_eq!(
            serde_json::from_value::<NetworkCleanupItem>(value).unwrap(),
            item
        );
    }

    #[test]
    fn result_distinguishes_partial_failure() {
        let result = NetworkCleanupResult {
            cleaned: 1,
            failed: 1,
            details: vec!["DNS flushed".to_owned(), "ARP failed".to_owned()],
        };
        assert_eq!(result.cleaned + result.failed, result.details.len());
    }
}
