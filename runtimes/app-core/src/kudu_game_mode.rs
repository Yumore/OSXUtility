use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const KUDU_GAME_MODE_MAX_PROCESS_NAMES: usize = 50;
pub const KUDU_GAME_MODE_MAX_PROCESS_NAME_LENGTH: usize = 100;
pub const KUDU_GAME_MODE_MAX_SNAPSHOT_ITEMS: usize = 10_000;

const VALID_SERVICES: &[&str] = &["WSearch", "SysMain", "wuauserv", "Spooler", "DiagTrack"];
const VALID_REGISTRY_PATHS: &[&str] = &[
    "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\GameDVR",
    "HKCU:\\System\\GameConfigStore",
    "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
];
const VALID_REGISTRY_VALUES: &[&str] = &[
    "AppCaptureEnabled",
    "GameDVR_Enabled",
    "GameDVR_FSEBehaviorMode",
    "GameDVR_HonorUserFSEBehaviorMode",
    "GameDVR_DXGIHonorFSEWindowsCompatible",
    "GameDVR_EFSEFeatureFlags",
    "EnableTransparency",
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum KuduGameModeOptimization {
    #[serde(rename = "svc-wsearch")]
    ServiceWsearch,
    #[serde(rename = "svc-sysmain")]
    ServiceSysmain,
    #[serde(rename = "svc-wuauserv")]
    ServiceWuauserv,
    #[serde(rename = "svc-spooler")]
    ServiceSpooler,
    #[serde(rename = "svc-diagtrack")]
    ServiceDiagtrack,
    #[serde(rename = "proc-kill-browsers")]
    ProcessKillBrowsers,
    #[serde(rename = "proc-kill-chat")]
    ProcessKillChat,
    #[serde(rename = "proc-kill-updaters")]
    ProcessKillUpdaters,
    #[serde(rename = "proc-kill-custom")]
    ProcessKillCustom,
    #[serde(rename = "mem-clear-standby")]
    MemoryClearStandby,
    #[serde(rename = "sys-focus-assist")]
    SystemFocusAssist,
    #[serde(rename = "sys-power-plan")]
    SystemPowerPlan,
    #[serde(rename = "sys-prevent-sleep")]
    SystemPreventSleep,
    #[serde(rename = "sys-disable-game-bar")]
    SystemDisableGameBar,
    #[serde(rename = "sys-disable-fse-opt")]
    SystemDisableFseOpt,
    #[serde(rename = "sys-disable-transparency")]
    SystemDisableTransparency,
    #[serde(rename = "net-flush-dns")]
    NetworkFlushDns,
    #[serde(rename = "net-disable-nagle")]
    NetworkDisableNagle,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeConfig {
    pub enabled_optimizations: Vec<KuduGameModeOptimization>,
    pub custom_process_kill_list: Vec<String>,
    pub auto_detect: bool,
    pub auto_deactivate: bool,
    pub custom_game_processes: Vec<String>,
}

impl Default for KuduGameModeConfig {
    fn default() -> Self {
        Self {
            enabled_optimizations: vec![
                KuduGameModeOptimization::ServiceWsearch,
                KuduGameModeOptimization::ServiceSysmain,
                KuduGameModeOptimization::ProcessKillUpdaters,
                KuduGameModeOptimization::MemoryClearStandby,
                KuduGameModeOptimization::SystemFocusAssist,
                KuduGameModeOptimization::SystemPowerPlan,
                KuduGameModeOptimization::SystemPreventSleep,
                KuduGameModeOptimization::SystemDisableGameBar,
                KuduGameModeOptimization::SystemDisableFseOpt,
                KuduGameModeOptimization::NetworkFlushDns,
            ],
            custom_process_kill_list: Vec::new(),
            auto_detect: false,
            auto_deactivate: true,
            custom_game_processes: Vec::new(),
        }
    }
}

impl KuduGameModeConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.enabled_optimizations.len() > 30 {
            return Err("最多允许配置 30 项游戏模式优化。");
        }
        if self
            .enabled_optimizations
            .iter()
            .copied()
            .collect::<HashSet<_>>()
            .len()
            != self.enabled_optimizations.len()
        {
            return Err("游戏模式优化列表不能包含重复项目。");
        }
        validate_process_names(&self.custom_process_kill_list)?;
        validate_process_names(&self.custom_game_processes)?;
        Ok(())
    }
}

fn validate_process_names(names: &[String]) -> Result<(), &'static str> {
    if names.len() > KUDU_GAME_MODE_MAX_PROCESS_NAMES {
        return Err("自定义进程列表最多允许 50 项。");
    }
    if names.iter().any(|name| {
        name.is_empty()
            || name.encode_utf16().count() > KUDU_GAME_MODE_MAX_PROCESS_NAME_LENGTH
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._- ".contains(&byte))
    }) {
        return Err("进程名称只能包含字母、数字、空格、点、下划线和连字符，长度为 1–100。");
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeSnapshot {
    pub activated_at: String,
    #[serde(default = "snapshot_active_by_default")]
    pub active: bool,
    pub services: Vec<KuduGameModeServiceSnapshot>,
    pub killed_processes: Vec<KuduGameModeKilledProcess>,
    pub original_power_plan_guid: Option<String>,
    pub original_focus_assist_state: Option<u32>,
    pub power_save_blocker_id: Option<i64>,
    pub nagle_interfaces: Vec<KuduGameModeNagleSnapshot>,
    pub registry_tweaks: Vec<KuduGameModeRegistrySnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_errors: Option<Vec<KuduGameModeRestoreError>>,
}

fn snapshot_active_by_default() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeServiceSnapshot {
    pub name: String,
    pub original_start_type: String,
    pub was_running: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeKilledProcess {
    pub pid: u32,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct KuduGameModeNagleSnapshot {
    pub path: String,
    #[serde(rename = "originalTcpNoDelay")]
    pub original_tcp_no_delay: Option<u32>,
    #[serde(rename = "originalTcpAckFrequency")]
    pub original_tcp_ack_frequency: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct KuduGameModeRegistrySnapshot {
    pub path: String,
    pub name: String,
    #[serde(rename = "originalValue")]
    pub original_value: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeRestoreError {
    pub optimization_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeStatus {
    pub active: bool,
    pub activated_at: Option<String>,
    pub pending_restore: bool,
    pub pending_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeRestoreErrorItem {
    pub optimization_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeRestoreResult {
    pub restored: usize,
    pub failed: usize,
    pub errors: Vec<KuduGameModeRestoreErrorItem>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduGameModeActivationResult {
    pub succeeded: usize,
    pub failed: usize,
    pub errors: Vec<KuduGameModeRestoreErrorItem>,
    pub snapshot: Option<KuduGameModeSnapshot>,
}

pub trait KuduGameModeProvider: Send + Sync {
    fn status(&self) -> Result<KuduGameModeStatus, String>;
    fn detect_running_game(&self, custom_processes: &[String]) -> Result<Option<String>, String>;
    fn activate(&self, config: &KuduGameModeConfig)
        -> Result<KuduGameModeActivationResult, String>;
    fn deactivate(&self) -> Result<KuduGameModeRestoreResult, String>;
    fn discard_pending_restore(&self) -> Result<(), String>;
}

impl KuduGameModeSnapshot {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.activated_at.is_empty() || self.activated_at.len() > 50 {
            return Err("游戏模式快照时间戳无效。");
        }
        if self.services.len() > KUDU_GAME_MODE_MAX_SNAPSHOT_ITEMS
            || self.killed_processes.len() > KUDU_GAME_MODE_MAX_SNAPSHOT_ITEMS
            || self.nagle_interfaces.len() > KUDU_GAME_MODE_MAX_SNAPSHOT_ITEMS
            || self.registry_tweaks.len() > KUDU_GAME_MODE_MAX_SNAPSHOT_ITEMS
        {
            return Err("游戏模式快照项目数超出上限。");
        }
        if self.services.iter().any(|service| {
            !VALID_SERVICES.contains(&service.name.as_str())
                || service.original_start_type.is_empty()
                || service.original_start_type.len() > 20
                || !service
                    .original_start_type
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric())
        }) {
            return Err("游戏模式快照包含不允许的服务状态。");
        }
        if self
            .killed_processes
            .iter()
            .any(|process| process.pid <= 4 || process.name.encode_utf16().count() > 260)
        {
            return Err("游戏模式快照包含无效的进程记录。");
        }
        if self
            .original_power_plan_guid
            .as_deref()
            .is_some_and(|guid| !is_guid(guid))
        {
            return Err("游戏模式快照的电源计划标识无效。");
        }
        if self
            .original_focus_assist_state
            .is_some_and(|state| state > 1)
        {
            return Err("游戏模式快照的专注助手状态无效。");
        }
        if self.nagle_interfaces.iter().any(|interface| {
            !is_nagle_registry_path(&interface.path)
                || interface
                    .original_tcp_no_delay
                    .is_some_and(|value| value > 1)
                || interface
                    .original_tcp_ack_frequency
                    .is_some_and(|value| value > 255)
        }) {
            return Err("游戏模式快照包含不允许的网络接口状态。");
        }
        if self.registry_tweaks.iter().any(|tweak| {
            !VALID_REGISTRY_PATHS.contains(&tweak.path.as_str())
                || !VALID_REGISTRY_VALUES.contains(&tweak.name.as_str())
                || tweak
                    .original_value
                    .is_some_and(|value| value < i32::MIN as i64 || value > u32::MAX as i64)
        }) {
            return Err("游戏模式快照包含不允许的注册表状态。");
        }
        if self.restore_errors.as_ref().is_some_and(|errors| {
            errors.len() > 20
                || errors.iter().any(|error| {
                    error.optimization_id.encode_utf16().count() > 100
                        || error.reason.encode_utf16().count() > 500
                })
        }) {
            return Err("游戏模式快照中的恢复错误超出允许范围。");
        }
        Ok(())
    }

    pub fn status(&self) -> KuduGameModeStatus {
        KuduGameModeStatus {
            active: self.active,
            activated_at: Some(self.activated_at.clone()),
            pending_restore: !self.active,
            pending_reason: self
                .restore_errors
                .as_ref()
                .and_then(|errors| errors.first())
                .map(|error| error.reason.clone()),
        }
    }
}

fn is_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23]
            .into_iter()
            .all(|index| bytes[index] == b'-')
        && bytes.iter().enumerate().all(|(index, byte)| {
            [8, 13, 18, 23].contains(&index)
                || byte.is_ascii_digit()
                || (b'a'..=b'f').contains(byte)
                || (b'A'..=b'F').contains(byte)
        })
}

fn is_nagle_registry_path(path: &str) -> bool {
    const PREFIX: &str = "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\{";
    path.strip_prefix(PREFIX)
        .and_then(|suffix| suffix.strip_suffix('}'))
        .is_some_and(is_guid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn valid_snapshot() -> KuduGameModeSnapshot {
        KuduGameModeSnapshot {
            activated_at: "2026-10-23T12:00:00.000Z".to_owned(),
            active: true,
            services: vec![KuduGameModeServiceSnapshot {
                name: "WSearch".to_owned(),
                original_start_type: "Automatic".to_owned(),
                was_running: true,
            }],
            killed_processes: vec![KuduGameModeKilledProcess {
                pid: 2345,
                name: "browser.exe".to_owned(),
            }],
            original_power_plan_guid: Some("381b4222-f694-41f0-9685-ff5bb260df2e".to_owned()),
            original_focus_assist_state: Some(1),
            power_save_blocker_id: None,
            nagle_interfaces: vec![KuduGameModeNagleSnapshot {
                path: "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\{00112233-4455-6677-8899-AABBCCDDEEFF}".to_owned(),
                original_tcp_no_delay: Some(0),
                original_tcp_ack_frequency: Some(2),
            }],
            registry_tweaks: vec![KuduGameModeRegistrySnapshot {
                path: "HKCU:\\System\\GameConfigStore".to_owned(),
                name: "GameDVR_Enabled".to_owned(),
                original_value: Some(1),
            }],
            restore_errors: None,
        }
    }

    #[test]
    fn default_configuration_matches_upstream_enabled_optimizations() {
        let config = KuduGameModeConfig::default();
        assert_eq!(config.enabled_optimizations.len(), 10);
        assert!(config.auto_deactivate);
        assert!(!config.auto_detect);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn config_serializes_with_upstream_field_names() {
        let value = serde_json::to_value(KuduGameModeConfig::default()).expect("serialize config");
        assert_eq!(value["enabledOptimizations"][0], json!("svc-wsearch"));
        assert_eq!(value["customProcessKillList"], json!([]));
        assert_eq!(value["customGameProcesses"], json!([]));
    }

    #[test]
    fn partially_populated_legacy_config_uses_upstream_defaults_for_missing_fields() {
        let config: KuduGameModeConfig = serde_json::from_value(json!({
            "enabledOptimizations": ["net-flush-dns"],
            "customProcessKillList": []
        }))
        .expect("deserialize partial config");
        assert_eq!(
            config.enabled_optimizations,
            vec![KuduGameModeOptimization::NetworkFlushDns]
        );
        assert!(config.auto_deactivate);
        assert!(!config.auto_detect);
        assert!(config.custom_game_processes.is_empty());
    }

    #[test]
    fn config_rejects_shell_metacharacters_and_oversized_lists() {
        let mut config = KuduGameModeConfig::default();
        config
            .custom_game_processes
            .push("game.exe; whoami".to_owned());
        assert!(config.validate().is_err());
        config.custom_game_processes = vec!["a".to_owned(); KUDU_GAME_MODE_MAX_PROCESS_NAMES + 1];
        assert!(config.validate().is_err());
    }

    #[test]
    fn config_rejects_duplicate_optimization_ids_to_keep_restore_targets_unique() {
        let mut config = KuduGameModeConfig::default();
        config
            .enabled_optimizations
            .push(KuduGameModeOptimization::ServiceWsearch);
        assert!(config.validate().is_err());
    }

    #[test]
    fn snapshot_accepts_only_known_service_registry_and_nagle_targets() {
        assert!(valid_snapshot().validate().is_ok());
        let mut snapshot = valid_snapshot();
        snapshot.services[0].name = "UntrustedService".to_owned();
        assert!(snapshot.validate().is_err());

        let mut snapshot = valid_snapshot();
        snapshot.registry_tweaks[0].path = "HKCU:\\Software\\Untrusted".to_owned();
        assert!(snapshot.validate().is_err());

        let mut snapshot = valid_snapshot();
        snapshot.nagle_interfaces[0].path.push_str(";Remove-Item");
        assert!(snapshot.validate().is_err());
    }

    #[test]
    fn snapshot_accepts_missing_active_as_legacy_active_snapshot() {
        let mut value = serde_json::to_value(valid_snapshot()).expect("serialize snapshot");
        value
            .as_object_mut()
            .expect("snapshot object")
            .remove("active");
        let snapshot: KuduGameModeSnapshot =
            serde_json::from_value(value).expect("deserialize legacy snapshot");
        assert!(snapshot.active);
        assert!(snapshot.validate().is_ok());
    }

    #[test]
    fn inactive_snapshot_reports_pending_restore_reason() {
        let mut snapshot = valid_snapshot();
        snapshot.active = false;
        snapshot.restore_errors = Some(vec![KuduGameModeRestoreError {
            optimization_id: "svc-restore-WSearch".to_owned(),
            reason: "Access denied".to_owned(),
        }]);
        let status = snapshot.status();
        assert!(!status.active);
        assert!(status.pending_restore);
        assert_eq!(status.pending_reason.as_deref(), Some("Access denied"));
    }
}
