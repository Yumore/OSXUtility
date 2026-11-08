use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ServiceSafety {
    Safe,
    Caution,
    Unsafe,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceCategory {
    Telemetry,
    Xbox,
    Print,
    Fax,
    Media,
    Network,
    Bluetooth,
    Remote,
    HyperV,
    Developer,
    Misc,
    Core,
    Security,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct ServiceSafetyEntry {
    pub safety: ServiceSafety,
    pub category: ServiceCategory,
    pub note: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub enum ServiceStatus {
    Running,
    Stopped,
    StartPending,
    StopPending,
    Paused,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceStatusFilter {
    Running,
    Stopped,
    Disabled,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub enum ServiceStartType {
    Automatic,
    AutomaticDelayed,
    Manual,
    Disabled,
    Boot,
    System,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsService {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub status: ServiceStatus,
    pub start_type: ServiceStartType,
    pub safety: ServiceSafety,
    pub category: ServiceCategory,
    pub safety_note: String,
    pub is_microsoft: bool,
    pub read_restricted: bool,
    pub depends_on: Vec<String>,
    pub dependents: Vec<String>,
}

pub fn matches_service_status_filter(
    service: &WindowsService,
    filter: Option<ServiceStatusFilter>,
) -> bool {
    match filter {
        None => true,
        Some(ServiceStatusFilter::Running) => service.status == ServiceStatus::Running,
        Some(ServiceStatusFilter::Stopped) => service.status == ServiceStatus::Stopped,
        Some(ServiceStatusFilter::Disabled) => service.start_type == ServiceStartType::Disabled,
    }
}

pub fn select_recommended_services(
    snapshot: &ServiceScanReport,
    selected_names: &mut BTreeSet<String>,
) {
    selected_names.clear();
    selected_names.extend(
        snapshot
            .services
            .iter()
            .filter(|service| {
                service.safety == ServiceSafety::Safe
                    && service.start_type != ServiceStartType::Disabled
            })
            .map(|service| service.name.clone()),
    );
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ServiceScanReport {
    pub services: Vec<WindowsService>,
    pub total_count: usize,
    pub running_count: usize,
    pub disabled_count: usize,
    pub safe_to_disable_count: usize,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

pub trait KuduServiceManagerProvider: Send + Sync {
    fn scan(&self) -> Result<ServiceScanReport, String>;
    fn apply(
        &self,
        snapshot: &ServiceScanReport,
        name: &str,
        target: ServiceStartType,
    ) -> Result<ServiceChangeResult, String>;
    fn apply_batch(
        &self,
        snapshot: &ServiceScanReport,
        names: &[String],
        target: ServiceStartType,
    ) -> Result<ServiceBatchResult, String> {
        validate_service_batch(snapshot, names, target)?;
        let mut result = ServiceBatchResult::default();
        for name in names {
            match self.apply(snapshot, name, target) {
                Ok(change) => result.succeeded.push(change),
                Err(error) => result.failed.push((name.clone(), error)),
            }
        }
        Ok(result)
    }
    fn list_recovery(&self) -> Result<ServiceRecoveryListing, String>;
    fn restore(&self, id: &str) -> Result<ServiceChangeResult, String>;
    fn remove_recovery(&self, id: &str) -> Result<ServiceChangeResult, String>;
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ServiceRecoveryState {
    pub start_type: ServiceStartType,
    pub delayed_auto_start: bool,
    pub running: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct ServiceRecoveryEntry {
    pub id: String,
    pub name: String,
    pub before: ServiceRecoveryState,
    pub after: ServiceRecoveryState,
    pub status: ServiceRecoveryStatus,
    pub created_unix_ms: u128,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ServiceRecoveryListing {
    pub entries: Vec<ServiceRecoveryEntry>,
    pub unreadable_count: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub enum ServiceRecoveryStatus {
    Pending,
    Ready,
    Failed,
    Restored,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceChangeResult {
    pub name: String,
    pub recovery_id: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ServiceBatchResult {
    pub succeeded: Vec<ServiceChangeResult>,
    pub failed: Vec<(String, String)>,
}

pub fn validate_service_batch(
    snapshot: &ServiceScanReport,
    names: &[String],
    target: ServiceStartType,
) -> Result<(), String> {
    if names.is_empty() {
        return Err("每批必须至少选择一个服务。".to_owned());
    }
    if names.len() > snapshot.services.len() {
        return Err("批量请求的服务数量不能超过本次扫描结果。".to_owned());
    }
    let mut unique = std::collections::BTreeSet::new();
    for name in names {
        if !unique.insert(name.to_ascii_lowercase()) {
            return Err("批量请求包含重复服务。".to_owned());
        }
        validate_service_change(snapshot, name, target)?;
    }
    Ok(())
}

pub fn validate_service_change<'a>(
    snapshot: &'a ServiceScanReport,
    name: &str,
    target: ServiceStartType,
) -> Result<&'a WindowsService, String> {
    validate_service_change_policy(snapshot, name, target, false)
}

pub fn validate_service_restore<'a>(
    snapshot: &'a ServiceScanReport,
    name: &str,
    target: ServiceStartType,
) -> Result<&'a WindowsService, String> {
    validate_service_change_policy(snapshot, name, target, true)
}

fn validate_service_change_policy<'a>(
    snapshot: &'a ServiceScanReport,
    name: &str,
    target: ServiceStartType,
    restoring_original: bool,
) -> Result<&'a WindowsService, String> {
    if snapshot.truncated {
        return Err("服务扫描不完整，拒绝修改。".to_owned());
    }
    if name.is_empty()
        || name.len() > 256
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    {
        return Err("服务名称无效。".to_owned());
    }
    if !matches!(
        target,
        ServiceStartType::Manual
            | ServiceStartType::Disabled
            | ServiceStartType::Automatic
            | ServiceStartType::AutomaticDelayed
    ) {
        return Err("不支持的目标启动类型。".to_owned());
    }
    let mut matches = snapshot
        .services
        .iter()
        .filter(|service| service.name.eq_ignore_ascii_case(name));
    let service = matches
        .next()
        .ok_or_else(|| "服务不在扫描结果中。".to_owned())?;
    if matches.next().is_some() {
        return Err("扫描结果包含重名服务。".to_owned());
    }
    if service.read_restricted
        || matches!(
            service.start_type,
            ServiceStartType::Boot | ServiceStartType::System | ServiceStartType::Unknown
        )
    {
        return Err("该服务配置受限或启动类型未知，拒绝修改。".to_owned());
    }
    if !matches!(
        service.status,
        ServiceStatus::Running | ServiceStatus::Stopped
    ) {
        return Err("该服务未处于稳定运行状态，拒绝修改。".to_owned());
    }
    if target == ServiceStartType::Disabled
        && service.safety == ServiceSafety::Unsafe
        && !restoring_original
    {
        return Err("核心服务禁止禁用。".to_owned());
    }
    if target == ServiceStartType::Disabled && !service.dependents.is_empty() {
        return Err("该服务存在依赖它的服务，请先处理依赖关系。".to_owned());
    }
    if target == service.start_type {
        return Err("服务已经是目标启动类型。".to_owned());
    }
    Ok(service)
}

pub fn lookup_service_safety(name: &str) -> ServiceSafetyEntry {
    let normalized = name.to_ascii_lowercase();
    let key = normalized
        .rsplit_once('_')
        .map_or(normalized.as_str(), |(head, tail)| {
            if !tail.is_empty() && tail.chars().all(|character| character.is_ascii_hexdigit()) {
                head
            } else {
                normalized.as_str()
            }
        });
    safety_catalog()
        .get(key)
        .cloned()
        .unwrap_or(ServiceSafetyEntry {
            safety: ServiceSafety::Caution,
            category: ServiceCategory::Unknown,
            note: String::new(),
        })
}

pub fn summarize_service_scan(
    services: Vec<WindowsService>,
    truncated: bool,
    warnings: Vec<String>,
) -> ServiceScanReport {
    let running_count = services
        .iter()
        .filter(|service| service.status == ServiceStatus::Running)
        .count();
    let disabled_count = services
        .iter()
        .filter(|service| service.start_type == ServiceStartType::Disabled)
        .count();
    let safe_to_disable_count = services
        .iter()
        .filter(|service| {
            service.safety == ServiceSafety::Safe
                && service.start_type != ServiceStartType::Disabled
        })
        .count();
    ServiceScanReport {
        total_count: services.len(),
        services,
        running_count,
        disabled_count,
        safe_to_disable_count,
        truncated,
        warnings,
    }
}

fn safety_catalog() -> &'static BTreeMap<String, ServiceSafetyEntry> {
    static CATALOG: OnceLock<BTreeMap<String, ServiceSafetyEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../../resources/kudu_service_safety.json"))
            .expect("内置 Kudu 服务安全清单必须是有效 JSON")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_safety_catalog_matches_source_and_critical_services() {
        assert_eq!(safety_catalog().len(), 71);
        assert_eq!(
            lookup_service_safety("diagtrack").safety,
            ServiceSafety::Safe
        );
        assert_eq!(lookup_service_safety("RpcSs").safety, ServiceSafety::Unsafe);
        assert_eq!(
            lookup_service_safety("mpssvc").category,
            ServiceCategory::Security
        );
    }

    #[test]
    fn per_user_suffix_normalization_matches_only_hex_suffixes() {
        assert_eq!(
            lookup_service_safety("CDPUserSvc_abc12").safety,
            ServiceSafety::Caution
        );
        assert_eq!(
            lookup_service_safety("DiagTrack_ab12").safety,
            ServiceSafety::Safe
        );
        assert_eq!(
            lookup_service_safety("DiagTrack_live").category,
            ServiceCategory::Unknown
        );
        assert_eq!(
            lookup_service_safety("unknown-service").safety,
            ServiceSafety::Caution
        );
    }

    #[test]
    fn summary_counts_only_explicit_statuses_and_known_safe_entries() {
        let mut service = WindowsService {
            name: "DiagTrack".to_owned(),
            display_name: "Telemetry".to_owned(),
            description: String::new(),
            status: ServiceStatus::Running,
            start_type: ServiceStartType::Automatic,
            safety: ServiceSafety::Safe,
            category: ServiceCategory::Telemetry,
            safety_note: String::new(),
            is_microsoft: true,
            read_restricted: false,
            depends_on: Vec::new(),
            dependents: Vec::new(),
        };
        let disabled = WindowsService {
            status: ServiceStatus::Stopped,
            start_type: ServiceStartType::Disabled,
            ..service.clone()
        };
        service.safety = ServiceSafety::Caution;
        let report = summarize_service_scan(vec![service, disabled], false, Vec::new());
        assert_eq!(
            (
                report.total_count,
                report.running_count,
                report.disabled_count,
                report.safe_to_disable_count
            ),
            (2, 1, 1, 0)
        );
    }

    #[test]
    fn status_filters_match_runtime_state_and_disabled_start_type() {
        let running = WindowsService {
            name: "Running".to_owned(),
            display_name: "Running".to_owned(),
            description: String::new(),
            status: ServiceStatus::Running,
            start_type: ServiceStartType::Manual,
            safety: ServiceSafety::Safe,
            category: ServiceCategory::Misc,
            safety_note: String::new(),
            is_microsoft: false,
            read_restricted: false,
            depends_on: Vec::new(),
            dependents: Vec::new(),
        };
        let stopped_but_enabled = WindowsService {
            name: "Stopped".to_owned(),
            status: ServiceStatus::Stopped,
            start_type: ServiceStartType::Automatic,
            ..running.clone()
        };
        let disabled_but_stopped = WindowsService {
            name: "Disabled".to_owned(),
            status: ServiceStatus::Stopped,
            start_type: ServiceStartType::Disabled,
            ..running.clone()
        };

        assert!(matches_service_status_filter(&running, None));
        assert!(matches_service_status_filter(
            &running,
            Some(ServiceStatusFilter::Running)
        ));
        assert!(!matches_service_status_filter(
            &running,
            Some(ServiceStatusFilter::Stopped)
        ));
        assert!(matches_service_status_filter(
            &stopped_but_enabled,
            Some(ServiceStatusFilter::Stopped)
        ));
        assert!(!matches_service_status_filter(
            &stopped_but_enabled,
            Some(ServiceStatusFilter::Disabled)
        ));
        assert!(matches_service_status_filter(
            &disabled_but_stopped,
            Some(ServiceStatusFilter::Disabled)
        ));
    }

    #[test]
    fn recommended_selection_uses_all_scanned_services_and_replaces_other_choices() {
        let safe_hidden_by_filters = WindowsService {
            name: "SafeHidden".to_owned(),
            display_name: "Safe but hidden by current filters".to_owned(),
            description: "Does not match the current search".to_owned(),
            status: ServiceStatus::Stopped,
            start_type: ServiceStartType::Manual,
            safety: ServiceSafety::Safe,
            category: ServiceCategory::Print,
            safety_note: String::new(),
            is_microsoft: true,
            read_restricted: false,
            depends_on: Vec::new(),
            dependents: Vec::new(),
        };
        let safe_but_disabled = WindowsService {
            name: "SafeDisabled".to_owned(),
            start_type: ServiceStartType::Disabled,
            ..safe_hidden_by_filters.clone()
        };
        let unsafe_running = WindowsService {
            name: "UnsafeRunning".to_owned(),
            safety: ServiceSafety::Unsafe,
            start_type: ServiceStartType::Automatic,
            status: ServiceStatus::Running,
            ..safe_hidden_by_filters.clone()
        };
        let unsafe_disabled = WindowsService {
            name: "UnsafeDisabled".to_owned(),
            safety: ServiceSafety::Unsafe,
            start_type: ServiceStartType::Disabled,
            ..safe_hidden_by_filters.clone()
        };
        let snapshot = summarize_service_scan(
            vec![
                safe_hidden_by_filters,
                safe_but_disabled,
                unsafe_running,
                unsafe_disabled,
            ],
            false,
            Vec::new(),
        );

        let mut selected = ["UnsafeRunning".to_owned(), "SafeDisabled".to_owned()]
            .into_iter()
            .collect::<BTreeSet<_>>();
        select_recommended_services(&snapshot, &mut selected);
        assert_eq!(selected, ["SafeHidden".to_owned()].into_iter().collect());
        let disabled_unsafe = snapshot
            .services
            .iter()
            .find(|service| service.name == "UnsafeDisabled")
            .unwrap();
        assert!(matches_service_status_filter(
            disabled_unsafe,
            Some(ServiceStatusFilter::Disabled)
        ));
        assert!(
            validate_service_change(&snapshot, "UnsafeDisabled", ServiceStartType::Manual).is_ok()
        );
    }

    #[test]
    fn service_change_rejects_stale_or_dangerous_targets() {
        let service = WindowsService {
            name: "DiagTrack".to_owned(),
            display_name: "Telemetry".to_owned(),
            description: String::new(),
            status: ServiceStatus::Running,
            start_type: ServiceStartType::Automatic,
            safety: ServiceSafety::Safe,
            category: ServiceCategory::Telemetry,
            safety_note: String::new(),
            is_microsoft: true,
            read_restricted: false,
            depends_on: Vec::new(),
            dependents: Vec::new(),
        };
        let mut report = summarize_service_scan(vec![service], false, Vec::new());
        assert!(validate_service_change(&report, "DiagTrack", ServiceStartType::Disabled).is_ok());
        assert!(
            validate_service_change(&report, "DiagTrack", ServiceStartType::Automatic).is_err()
        );
        assert!(validate_service_change(&report, "bad/name", ServiceStartType::Disabled).is_err());
        report.services[0].safety = ServiceSafety::Unsafe;
        assert!(validate_service_change(&report, "DiagTrack", ServiceStartType::Disabled).is_err());
        assert!(validate_service_restore(&report, "DiagTrack", ServiceStartType::Disabled).is_ok());
        assert!(validate_service_change(&report, "DiagTrack", ServiceStartType::Manual).is_ok());
        report.services[0].dependents.push("Dependent".to_owned());
        report.services[0].safety = ServiceSafety::Safe;
        assert!(validate_service_change(&report, "DiagTrack", ServiceStartType::Disabled).is_err());
        report.truncated = true;
        assert!(validate_service_change(&report, "DiagTrack", ServiceStartType::Manual).is_err());
    }

    #[test]
    fn batch_preflight_bounds_and_deduplicates_before_any_change() {
        let report = summarize_service_scan(
            vec![WindowsService {
                name: "DiagTrack".to_owned(),
                display_name: "Telemetry".to_owned(),
                description: String::new(),
                status: ServiceStatus::Stopped,
                start_type: ServiceStartType::Automatic,
                safety: ServiceSafety::Safe,
                category: ServiceCategory::Telemetry,
                safety_note: String::new(),
                is_microsoft: true,
                read_restricted: false,
                depends_on: Vec::new(),
                dependents: Vec::new(),
            }],
            false,
            Vec::new(),
        );
        assert!(validate_service_batch(
            &report,
            &["DiagTrack".to_owned()],
            ServiceStartType::Manual
        )
        .is_ok());
        assert!(validate_service_batch(&report, &[], ServiceStartType::Manual).is_err());
        assert!(validate_service_batch(
            &report,
            &["DiagTrack".to_owned(), "diagtrack".to_owned()],
            ServiceStartType::Manual
        )
        .is_err());
    }

    #[test]
    fn recommended_service_batch_accepts_over_one_hundred_scanned_items() {
        let services = (0..101)
            .map(|index| WindowsService {
                name: format!("SafeService{index:03}"),
                display_name: format!("Safe service {index}"),
                description: String::new(),
                status: ServiceStatus::Stopped,
                start_type: ServiceStartType::Automatic,
                safety: ServiceSafety::Safe,
                category: ServiceCategory::Misc,
                safety_note: String::new(),
                is_microsoft: true,
                read_restricted: false,
                depends_on: Vec::new(),
                dependents: Vec::new(),
            })
            .collect::<Vec<_>>();
        let report = summarize_service_scan(services, false, Vec::new());
        let mut selected = BTreeSet::from(["PreviouslySelected".to_owned()]);
        select_recommended_services(&report, &mut selected);
        let names = selected.into_iter().collect::<Vec<_>>();

        assert_eq!(names.len(), 101);
        assert!(validate_service_batch(&report, &names, ServiceStartType::Disabled).is_ok());

        let mut too_many = names;
        too_many.push("OutsideScan".to_owned());
        assert!(validate_service_batch(&report, &too_many, ServiceStartType::Disabled).is_err());
    }

    #[test]
    fn batch_rejects_invalid_set_before_calls_and_reports_each_failure() {
        struct FakeProvider(std::sync::Mutex<Vec<String>>);
        impl KuduServiceManagerProvider for FakeProvider {
            fn scan(&self) -> Result<ServiceScanReport, String> {
                unreachable!()
            }
            fn apply(
                &self,
                _: &ServiceScanReport,
                name: &str,
                _: ServiceStartType,
            ) -> Result<ServiceChangeResult, String> {
                self.0.lock().unwrap().push(name.to_owned());
                if name == "Second" {
                    Err("write refused".to_owned())
                } else {
                    Ok(ServiceChangeResult {
                        name: name.to_owned(),
                        recovery_id: "saved".to_owned(),
                        message: String::new(),
                    })
                }
            }
            fn list_recovery(&self) -> Result<ServiceRecoveryListing, String> {
                unreachable!()
            }
            fn restore(&self, _: &str) -> Result<ServiceChangeResult, String> {
                unreachable!()
            }
            fn remove_recovery(&self, _: &str) -> Result<ServiceChangeResult, String> {
                unreachable!()
            }
        }
        let service = WindowsService {
            name: "First".to_owned(),
            display_name: "First".to_owned(),
            description: String::new(),
            status: ServiceStatus::Stopped,
            start_type: ServiceStartType::Automatic,
            safety: ServiceSafety::Safe,
            category: ServiceCategory::Misc,
            safety_note: String::new(),
            is_microsoft: false,
            read_restricted: false,
            depends_on: Vec::new(),
            dependents: Vec::new(),
        };
        let report = summarize_service_scan(
            vec![
                service.clone(),
                WindowsService {
                    name: "Second".to_owned(),
                    ..service
                },
            ],
            false,
            Vec::new(),
        );
        let provider = FakeProvider(std::sync::Mutex::new(Vec::new()));
        assert!(provider
            .apply_batch(
                &report,
                &["First".to_owned(), "Absent".to_owned()],
                ServiceStartType::Manual
            )
            .is_err());
        assert!(provider.0.lock().unwrap().is_empty());
        let result = provider
            .apply_batch(
                &report,
                &["First".to_owned(), "Second".to_owned()],
                ServiceStartType::Manual,
            )
            .unwrap();
        assert_eq!(result.succeeded.len(), 1);
        assert_eq!(
            result.failed,
            vec![("Second".to_owned(), "write refused".to_owned())]
        );
        assert_eq!(*provider.0.lock().unwrap(), vec!["First", "Second"]);
    }
}
