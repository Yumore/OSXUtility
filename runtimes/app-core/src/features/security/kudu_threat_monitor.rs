use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

pub const MAX_BLACKLIST_BYTES: usize = 50 * 1024 * 1024;
pub const MAX_BLACKLIST_ENTRIES_PER_KIND: usize = 500_000;
pub const MAX_BLACKLIST_ENTRY_UTF16_UNITS: usize = 500;
pub const MAX_ACCUMULATED_THREATS: usize = 500;
pub const SEEN_ENTRY_TTL_MILLISECONDS: u64 = 4 * 60 * 60 * 1000;
pub const SEEN_ENTRY_MAX_SIZE: usize = 10_000;
pub const THREAT_ALERT_COOLDOWN_MILLISECONDS: u64 = 60_000;
pub const THREAT_ALERT_MAX_PER_HOUR: usize = 30;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreatBlacklist {
    pub version: String,
    pub updated_at: String,
    pub domains: Vec<String>,
    pub ips: Vec<String>,
    pub cidrs: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlaggedConnection {
    pub remote_address: String,
    pub remote_port: u16,
    pub pid: Option<u32>,
    pub matched_rule: String,
    pub match_type: ThreatMatchType,
    pub detected_at: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreatMatchType {
    Ip,
    Cidr,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlaggedDnsEntry {
    pub domain: String,
    pub resolved_address: Option<String>,
    pub matched_rule: String,
    pub detected_at: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreatSnapshot {
    pub flagged_connections: Vec<FlaggedConnection>,
    pub flagged_dns: Vec<FlaggedDnsEntry>,
    pub blacklist_version: Option<String>,
    pub last_connection_scan_at: Option<String>,
    pub last_dns_scan_at: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActiveTcpConnection {
    pub remote_address: String,
    pub remote_port: u16,
    pub local_port: u16,
    pub pid: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DnsCacheEntry {
    pub domain: String,
    pub resolved_address: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NewThreats {
    pub connections: Vec<FlaggedConnection>,
    pub dns: Vec<FlaggedDnsEntry>,
}

/// Batches threat alerts with the same per-category pending cap and Cloud rate limits as Kudu.
/// Time is injected by the caller so unit tests do not depend on wall-clock time.
#[derive(Clone, Debug, Default)]
pub struct ThreatAlertLimiter {
    last_sent_at: u64,
    pending: Option<ThreatSnapshot>,
    hourly_count: usize,
    hourly_reset_at: u64,
}

impl ThreatAlertLimiter {
    pub fn enqueue(
        &mut self,
        snapshot: &ThreatSnapshot,
        now_milliseconds: u64,
    ) -> Option<ThreatSnapshot> {
        let pending = self.pending.get_or_insert_with(|| ThreatSnapshot {
            flagged_connections: Vec::new(),
            flagged_dns: Vec::new(),
            blacklist_version: snapshot.blacklist_version.clone(),
            last_connection_scan_at: snapshot.last_connection_scan_at.clone(),
            last_dns_scan_at: snapshot.last_dns_scan_at.clone(),
        });
        append_bounded(
            &mut pending.flagged_connections,
            &snapshot.flagged_connections,
        );
        append_bounded(&mut pending.flagged_dns, &snapshot.flagged_dns);
        pending.blacklist_version = snapshot.blacklist_version.clone();
        pending.last_connection_scan_at = snapshot.last_connection_scan_at.clone();
        pending.last_dns_scan_at = snapshot.last_dns_scan_at.clone();
        self.flush_ready(now_milliseconds)
    }

    pub fn flush_ready(&mut self, now_milliseconds: u64) -> Option<ThreatSnapshot> {
        self.pending.as_ref()?;
        if now_milliseconds.saturating_sub(self.last_sent_at) < THREAT_ALERT_COOLDOWN_MILLISECONDS {
            return None;
        }
        if now_milliseconds >= self.hourly_reset_at {
            self.hourly_count = 0;
            self.hourly_reset_at = now_milliseconds.saturating_add(60 * 60 * 1000);
        }
        let pending = self.pending.take()?;
        if self.hourly_count >= THREAT_ALERT_MAX_PER_HOUR {
            return None;
        }
        self.last_sent_at = now_milliseconds;
        self.hourly_count += 1;
        Some(pending)
    }

    /// Stops a sharing session without resetting the process-wide rate window.
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }
}

fn append_bounded<T: Clone>(target: &mut Vec<T>, incoming: &[T]) {
    let remaining = MAX_ACCUMULATED_THREATS.saturating_sub(target.len());
    target.extend(incoming.iter().take(remaining).cloned());
}

pub trait ThreatMonitorNetworkProvider: Send + Sync {
    fn established_connections(&self) -> Vec<ActiveTcpConnection>;
    fn listening_ports(&self) -> Vec<u16>;
    fn dns_cache_entries(&self) -> Vec<DnsCacheEntry>;
}

pub fn parse_threat_blacklist(bytes: &[u8]) -> Result<ThreatBlacklist, String> {
    if bytes.len() > MAX_BLACKLIST_BYTES {
        return Err("Threat blacklist exceeds the 50 MiB size limit.".to_owned());
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| "Invalid blacklist format: JSON parse error".to_owned())?;
    validate_threat_blacklist(&value)
}

pub fn validate_threat_blacklist(value: &Value) -> Result<ThreatBlacklist, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Invalid blacklist format: expected an object".to_owned())?;
    let version = required_string(object, "version", 100)?;
    let updated_at = required_string(object, "updatedAt", 100)?;
    let domains = required_string_array(object, "domains")?;
    let ips = required_string_array(object, "ips")?;
    let cidrs = required_string_array(object, "cidrs")?;
    Ok(ThreatBlacklist {
        version,
        updated_at,
        domains,
        ips,
        cidrs,
    })
}

fn required_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
    max_utf16_units: usize,
) -> Result<String, String> {
    let value = object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && value.encode_utf16().count() <= max_utf16_units)
        .ok_or_else(|| format!("Invalid blacklist format: `{key}` is invalid"))?;
    Ok(value.to_owned())
}

fn required_string_array(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Vec<String>, String> {
    let values = object
        .get(key)
        .and_then(Value::as_array)
        .filter(|values| values.len() <= MAX_BLACKLIST_ENTRIES_PER_KIND)
        .ok_or_else(|| format!("Invalid blacklist format: `{key}` is invalid"))?;
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .filter(|entry| {
                    !entry.is_empty()
                        && entry.encode_utf16().count() <= MAX_BLACKLIST_ENTRY_UTF16_UNITS
                })
                .map(str::to_owned)
                .ok_or_else(|| {
                    format!("Invalid blacklist format: `{key}` contains an invalid entry")
                })
        })
        .collect()
}

#[derive(Clone, Debug)]
struct ParsedCidr {
    network: IpAddr,
    prefix: u8,
    raw: String,
}

impl ParsedCidr {
    fn parse(value: &str) -> Option<Self> {
        let (address, prefix) = value.split_once('/')?;
        let network = address.parse::<IpAddr>().ok()?;
        let prefix = prefix.parse::<u8>().ok()?;
        let valid = match network {
            IpAddr::V4(_) => prefix <= 32,
            IpAddr::V6(_) => prefix <= 128,
        };
        valid.then(|| Self {
            network: mask_ip(network, prefix),
            prefix,
            raw: value.to_owned(),
        })
    }

    fn contains(&self, address: IpAddr) -> bool {
        match (self.network, address) {
            (IpAddr::V4(network), IpAddr::V4(address)) => {
                mask_ip(IpAddr::V4(address), self.prefix) == IpAddr::V4(network)
            }
            (IpAddr::V6(network), IpAddr::V6(address)) => {
                mask_ip(IpAddr::V6(address), self.prefix) == IpAddr::V6(network)
            }
            // The upstream matcher parses each address family independently.
            (IpAddr::V6(_), IpAddr::V4(_)) | (IpAddr::V4(_), IpAddr::V6(_)) => false,
        }
    }
}

fn mask_ip(address: IpAddr, prefix: u8) -> IpAddr {
    match address {
        IpAddr::V4(address) => {
            let bits = u32::from(address);
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            IpAddr::V4(bits_to_v4(bits & mask))
        }
        IpAddr::V6(address) => {
            let bits = u128::from(address);
            let mask = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - prefix)
            };
            IpAddr::V6(std::net::Ipv6Addr::from(bits & mask))
        }
    }
}

fn bits_to_v4(bits: u32) -> std::net::Ipv4Addr {
    std::net::Ipv4Addr::from(bits)
}

#[derive(Clone, Debug, Default)]
pub struct ThreatMonitorEngine {
    blacklist: Option<ThreatBlacklist>,
    domains: HashSet<String>,
    ips: HashSet<String>,
    cidrs: Vec<ParsedCidr>,
    flagged_connections: Vec<FlaggedConnection>,
    flagged_dns: Vec<FlaggedDnsEntry>,
    last_connection_scan_at: Option<String>,
    last_dns_scan_at: Option<String>,
    seen_connections: HashMap<String, u64>,
    seen_domains: HashMap<String, u64>,
}

impl ThreatMonitorEngine {
    pub fn new(blacklist: Option<ThreatBlacklist>) -> Self {
        let mut engine = Self::default();
        if let Some(blacklist) = blacklist {
            engine.set_blacklist(blacklist);
        }
        engine
    }

    pub fn is_active(&self) -> bool {
        self.blacklist.is_some()
    }

    pub fn set_blacklist(&mut self, blacklist: ThreatBlacklist) {
        self.domains = blacklist
            .domains
            .iter()
            .map(|domain| domain.to_lowercase())
            .collect();
        self.ips = blacklist.ips.iter().map(|ip| ip.to_lowercase()).collect();
        self.cidrs = blacklist
            .cidrs
            .iter()
            .filter_map(|cidr| ParsedCidr::parse(cidr))
            .collect();
        self.blacklist = Some(blacklist);
        self.clear_for_blacklist_reload();
    }

    pub fn clear_for_blacklist_reload(&mut self) {
        self.flagged_connections.clear();
        self.flagged_dns.clear();
        self.seen_connections.clear();
        self.seen_domains.clear();
    }

    pub fn stop(&mut self) {
        self.flagged_connections.clear();
        self.flagged_dns.clear();
        self.seen_connections.clear();
        self.seen_domains.clear();
        self.last_connection_scan_at = None;
        self.last_dns_scan_at = None;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn snapshot(&self) -> Option<ThreatSnapshot> {
        let blacklist = self.blacklist.as_ref()?;
        Some(ThreatSnapshot {
            flagged_connections: self.flagged_connections.clone(),
            flagged_dns: self.flagged_dns.clone(),
            blacklist_version: Some(blacklist.version.clone()),
            last_connection_scan_at: self.last_connection_scan_at.clone(),
            last_dns_scan_at: self.last_dns_scan_at.clone(),
        })
    }

    pub fn clear_accumulated(&mut self) {
        self.flagged_connections.clear();
        self.flagged_dns.clear();
    }

    pub fn scan_connections(
        &mut self,
        connections: &[ActiveTcpConnection],
        listening_ports: &[u16],
        server_mode: bool,
        now_milliseconds: u64,
        timestamp: &str,
    ) -> Vec<FlaggedConnection> {
        if !self.is_active() {
            return Vec::new();
        }
        self.last_connection_scan_at = Some(timestamp.to_owned());
        Self::evict_expired(&mut self.seen_connections, now_milliseconds);
        let mut new_flags = Vec::new();
        for connection in connections {
            if self.flagged_connections.len() + new_flags.len() >= MAX_ACCUMULATED_THREATS {
                break;
            }
            if server_mode && listening_ports.contains(&connection.local_port) {
                continue;
            }
            let dedup_key = format!("{}:{}", connection.remote_address, connection.remote_port);
            if self.seen_connections.contains_key(&dedup_key) {
                continue;
            }
            if let Some((matched_rule, match_type)) = self.match_ip(&connection.remote_address) {
                self.seen_connections.insert(dedup_key, now_milliseconds);
                new_flags.push(FlaggedConnection {
                    remote_address: connection.remote_address.clone(),
                    remote_port: connection.remote_port,
                    pid: connection.pid,
                    matched_rule,
                    match_type,
                    detected_at: timestamp.to_owned(),
                });
            }
        }
        self.flagged_connections.extend(new_flags.iter().cloned());
        new_flags
    }

    pub fn scan_dns(
        &mut self,
        entries: &[DnsCacheEntry],
        now_milliseconds: u64,
        timestamp: &str,
    ) -> Vec<FlaggedDnsEntry> {
        if !self.is_active() {
            return Vec::new();
        }
        self.last_dns_scan_at = Some(timestamp.to_owned());
        Self::evict_expired(&mut self.seen_domains, now_milliseconds);
        let mut new_flags = Vec::new();
        for entry in entries {
            if self.flagged_dns.len() + new_flags.len() >= MAX_ACCUMULATED_THREATS {
                break;
            }
            let normalized_domain = entry.domain.to_lowercase();
            if self.seen_domains.contains_key(&normalized_domain) {
                continue;
            }
            let matched_rule = if self.domains.contains(&normalized_domain) {
                Some(normalized_domain.clone())
            } else {
                entry
                    .resolved_address
                    .as_deref()
                    .and_then(|address| self.match_ip(address))
                    .map(|(rule, _)| rule)
            };
            if let Some(matched_rule) = matched_rule {
                self.seen_domains
                    .insert(normalized_domain, now_milliseconds);
                new_flags.push(FlaggedDnsEntry {
                    domain: entry.domain.clone(),
                    resolved_address: entry.resolved_address.clone(),
                    matched_rule,
                    detected_at: timestamp.to_owned(),
                });
            }
        }
        self.flagged_dns.extend(new_flags.iter().cloned());
        new_flags
    }

    pub fn scan_connections_from_provider(
        &mut self,
        provider: &dyn ThreatMonitorNetworkProvider,
        server_mode: bool,
        now_milliseconds: u64,
        timestamp: &str,
    ) -> Vec<FlaggedConnection> {
        let connections = provider.established_connections();
        let listening_ports = if server_mode {
            provider.listening_ports()
        } else {
            Vec::new()
        };
        self.scan_connections(
            &connections,
            &listening_ports,
            server_mode,
            now_milliseconds,
            timestamp,
        )
    }

    pub fn scan_dns_from_provider(
        &mut self,
        provider: &dyn ThreatMonitorNetworkProvider,
        now_milliseconds: u64,
        timestamp: &str,
    ) -> Vec<FlaggedDnsEntry> {
        self.scan_dns(&provider.dns_cache_entries(), now_milliseconds, timestamp)
    }

    fn evict_expired(seen: &mut HashMap<String, u64>, now_milliseconds: u64) {
        if seen.len() > SEEN_ENTRY_MAX_SIZE {
            seen.clear();
            return;
        }
        let cutoff = now_milliseconds.saturating_sub(SEEN_ENTRY_TTL_MILLISECONDS);
        seen.retain(|_, timestamp| *timestamp >= cutoff);
    }

    fn match_ip(&self, value: &str) -> Option<(String, ThreatMatchType)> {
        let normalized = value.to_lowercase();
        if self.ips.contains(&normalized) {
            return Some((normalized, ThreatMatchType::Ip));
        }
        let address = value.parse::<IpAddr>().ok()?;
        self.cidrs
            .iter()
            .find(|cidr| cidr.contains(address))
            .map(|cidr| (cidr.raw.clone(), ThreatMatchType::Cidr))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        parse_threat_blacklist, ActiveTcpConnection, DnsCacheEntry, ThreatAlertLimiter,
        ThreatBlacklist, ThreatMatchType, ThreatMonitorEngine, ThreatMonitorNetworkProvider,
        ThreatSnapshot, MAX_ACCUMULATED_THREATS, MAX_BLACKLIST_ENTRIES_PER_KIND,
    };
    use serde_json::json;

    #[derive(Default)]
    struct FakeNetworkProvider {
        connections: Vec<ActiveTcpConnection>,
        listening: Vec<u16>,
        dns: Vec<DnsCacheEntry>,
    }

    impl ThreatMonitorNetworkProvider for FakeNetworkProvider {
        fn established_connections(&self) -> Vec<ActiveTcpConnection> {
            self.connections.clone()
        }

        fn listening_ports(&self) -> Vec<u16> {
            self.listening.clone()
        }

        fn dns_cache_entries(&self) -> Vec<DnsCacheEntry> {
            self.dns.clone()
        }
    }

    fn fixture_blacklist() -> ThreatBlacklist {
        ThreatBlacklist {
            version: "fixture-1".to_owned(),
            updated_at: "2026-10-01T00:00:00Z".to_owned(),
            domains: vec!["bad.example".to_owned()],
            ips: vec!["203.0.113.9".to_owned()],
            cidrs: vec![
                "198.51.100.0/24".to_owned(),
                "2001:db8:abcd::/48".to_owned(),
            ],
        }
    }

    fn fixture_connection(address: &str, local_port: u16, remote_port: u16) -> ActiveTcpConnection {
        ActiveTcpConnection {
            remote_address: address.to_owned(),
            remote_port,
            local_port,
            pid: Some(10),
        }
    }

    #[test]
    fn validates_blacklist_schema_and_caps_sizes_without_network_access() {
        let value = json!({
            "version": "v1",
            "updatedAt": "now",
            "domains": ["bad.example"],
            "ips": ["203.0.113.9"],
            "cidrs": ["198.51.100.0/24"]
        });
        let parsed = parse_threat_blacklist(value.to_string().as_bytes()).unwrap();
        assert_eq!(parsed.version, "v1");
        assert_eq!(parsed.domains, ["bad.example"]);
        assert!(parse_threat_blacklist(
            br#"{"version":"","updatedAt":"x","domains":[],"ips":[],"cidrs":[]}"#
        )
        .is_err());
        assert!(parse_threat_blacklist(
            br#"{"version":"v","updatedAt":"x","domains":[5],"ips":[],"cidrs":[]}"#
        )
        .is_err());
        let too_many = json!({
            "version":"v",
            "updatedAt":"x",
            "domains": vec!["x"; MAX_BLACKLIST_ENTRIES_PER_KIND + 1],
            "ips": [],
            "cidrs": []
        });
        assert!(parse_threat_blacklist(too_many.to_string().as_bytes()).is_err());
    }

    #[test]
    fn matches_exact_ip_ipv4_ipv6_cidr_and_domain_to_dns_ip_with_fake_data() {
        let mut engine = ThreatMonitorEngine::new(Some(fixture_blacklist()));
        let provider = FakeNetworkProvider {
            connections: vec![
                fixture_connection("203.0.113.9", 50_000, 443),
                fixture_connection("198.51.100.52", 50_001, 443),
                fixture_connection("2001:db8:abcd::5", 50_002, 443),
                fixture_connection("192.0.2.2", 50_003, 443),
            ],
            dns: vec![
                DnsCacheEntry {
                    domain: "BAD.EXAMPLE".to_owned(),
                    resolved_address: None,
                },
                DnsCacheEntry {
                    domain: "clean.example".to_owned(),
                    resolved_address: Some("198.51.100.11".to_owned()),
                },
            ],
            ..FakeNetworkProvider::default()
        };
        let connections =
            engine.scan_connections_from_provider(&provider, false, 10_000, "2026-10-26T00:00:00Z");
        assert_eq!(connections.len(), 3);
        assert_eq!(connections[0].match_type, ThreatMatchType::Ip);
        assert_eq!(connections[1].match_type, ThreatMatchType::Cidr);
        assert_eq!(connections[2].matched_rule, "2001:db8:abcd::/48");
        let dns = engine.scan_dns_from_provider(&provider, 10_000, "2026-10-26T00:00:00Z");
        assert_eq!(dns.len(), 2);
        assert_eq!(dns[0].matched_rule, "bad.example");
        assert_eq!(dns[1].matched_rule, "198.51.100.0/24");
    }

    #[test]
    fn server_mode_filters_connections_on_listening_ports_and_deduplicates_for_four_hours() {
        let provider = FakeNetworkProvider {
            connections: vec![
                fixture_connection("203.0.113.9", 443, 50_000),
                fixture_connection("203.0.113.9", 50_001, 50_000),
            ],
            listening: vec![443],
            ..FakeNetworkProvider::default()
        };
        let mut engine = ThreatMonitorEngine::new(Some(fixture_blacklist()));
        assert_eq!(
            engine
                .scan_connections_from_provider(&provider, true, 1_000, "t1")
                .len(),
            1
        );
        assert!(engine
            .scan_connections_from_provider(&provider, true, 1_000 + 60_000, "t2")
            .is_empty());
        assert_eq!(
            engine
                .scan_connections_from_provider(
                    &provider,
                    true,
                    1_000 + 4 * 60 * 60 * 1000 + 1,
                    "t3"
                )
                .len(),
            1
        );
    }

    #[test]
    fn scan_accumulation_is_capped_and_cloud_snapshot_can_be_cleared() {
        let mut engine = ThreatMonitorEngine::new(Some(ThreatBlacklist {
            ips: vec!["203.0.113.9".to_owned()],
            ..fixture_blacklist()
        }));
        let connections = (0..MAX_ACCUMULATED_THREATS + 10)
            .map(|port| fixture_connection("203.0.113.9", 40_000, port as u16))
            .collect::<Vec<_>>();
        let detected = engine.scan_connections(&connections, &[], false, 5, "t1");
        assert_eq!(detected.len(), MAX_ACCUMULATED_THREATS);
        assert_eq!(
            engine.snapshot().unwrap().flagged_connections.len(),
            MAX_ACCUMULATED_THREATS
        );
        engine.clear_accumulated();
        assert!(engine.snapshot().unwrap().flagged_connections.is_empty());
    }

    #[test]
    fn threat_alert_pending_batch_is_capped_and_flushes_after_sixty_seconds() {
        let item = super::FlaggedDnsEntry {
            domain: "bad.example".to_owned(),
            resolved_address: None,
            matched_rule: "bad.example".to_owned(),
            detected_at: "t".to_owned(),
        };
        let mut limiter = ThreatAlertLimiter::default();
        let first = ThreatSnapshot {
            flagged_dns: vec![item.clone()],
            ..ThreatSnapshot::default()
        };
        assert_eq!(
            limiter.enqueue(&first, 100_000).unwrap().flagged_dns.len(),
            1
        );
        assert!(limiter.enqueue(&first, 159_999).is_none());
        let pending = ThreatSnapshot {
            flagged_dns: vec![item; MAX_ACCUMULATED_THREATS + 20],
            ..ThreatSnapshot::default()
        };
        assert!(limiter.enqueue(&pending, 159_999).is_none());
        let flushed = limiter.flush_ready(160_000).unwrap();
        assert_eq!(flushed.flagged_dns.len(), MAX_ACCUMULATED_THREATS);
    }

    #[test]
    fn threat_alert_hourly_cap_is_thirty_and_pending_can_be_cleared_on_stop() {
        let sample = ThreatSnapshot {
            flagged_connections: vec![super::FlaggedConnection {
                remote_address: "203.0.113.9".to_owned(),
                remote_port: 443,
                pid: None,
                matched_rule: "203.0.113.9".to_owned(),
                match_type: ThreatMatchType::Ip,
                detected_at: "t".to_owned(),
            }],
            ..ThreatSnapshot::default()
        };
        let mut limiter = ThreatAlertLimiter::default();
        for index in 0..30u64 {
            let now = 100_000 + index * super::THREAT_ALERT_COOLDOWN_MILLISECONDS;
            assert!(limiter.enqueue(&sample, now).is_some());
        }
        let capped_at = 100_000 + 30 * super::THREAT_ALERT_COOLDOWN_MILLISECONDS;
        assert!(limiter.enqueue(&sample, capped_at).is_none());
        limiter.clear_pending();
        assert!(limiter
            .flush_ready(capped_at + super::THREAT_ALERT_COOLDOWN_MILLISECONDS)
            .is_none());
    }
}
