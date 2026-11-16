#[cfg(target_os = "macos")]
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_STATE_BYTES: u64 = 32 * 1024 * 1024;
#[cfg(target_os = "macos")]
const MAX_LEGACY_AUTOMATION_BYTES: usize = 16 * 1024 * 1024;
const MAX_MEMORY_POINTS: usize = 21_600;
const MAX_PROCESS_POINTS: usize = 20_000;
const MAX_ALERTS: usize = 100;
const MAX_ACTIONS: usize = 200;
const HISTORY_WINDOW_MILLIS: u64 = 24 * 60 * 60 * 1_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThresholdSettings {
    pub warning_percent: f32,
    pub critical_percent: f32,
    pub emergency_percent: f32,
    pub warning_hold_seconds: u16,
    pub critical_hold_seconds: u16,
    pub emergency_hold_seconds: u16,
    pub auto_purge_enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityScanSchedule {
    #[default]
    Off,
    Daily,
    Weekly,
}

impl SecurityScanSchedule {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
        }
    }

    pub fn interval_millis(self) -> Option<u64> {
        match self {
            Self::Off => None,
            Self::Daily => Some(24 * 60 * 60 * 1_000),
            Self::Weekly => Some(7 * 24 * 60 * 60 * 1_000),
        }
    }
}

impl Default for ThresholdSettings {
    fn default() -> Self {
        Self {
            warning_percent: 80.0,
            critical_percent: 92.0,
            emergency_percent: 97.0,
            warning_hold_seconds: 60,
            critical_hold_seconds: 30,
            emergency_hold_seconds: 10,
            auto_purge_enabled: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryPoint {
    pub captured_at_millis: u64,
    pub used_percent: f32,
    pub free_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap_out_bytes_per_second: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcessPoint {
    pub captured_at_millis: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<i32>,
    pub name: String,
    pub memory_bytes: u64,
    pub cpu_percent: f32,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AlertLevel {
    Warning,
    Critical,
    Emergency,
}

impl AlertLevel {
    fn rank(self) -> u8 {
        match self {
            Self::Warning => 0,
            Self::Critical => 1,
            Self::Emergency => 2,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AlertEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub captured_at_millis: u64,
    pub level: AlertLevel,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActionEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub captured_at_millis: u64,
    pub action: String,
    pub target: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub settings: ThresholdSettings,
    pub security_scan_schedule: SecurityScanSchedule,
    pub security_scan_target: String,
    pub last_security_scan_at_millis: Option<u64>,
    pub beaglex_scan_schedule: SecurityScanSchedule,
    pub last_beaglex_scan_at_millis: Option<u64>,
    pub beaglex_legacy_schedule_migrated: bool,
    pub beaglex_legacy_state_migrated: bool,
    pub memory_history: Vec<MemoryPoint>,
    pub process_history: Vec<ProcessPoint>,
    pub alerts: Vec<AlertEvent>,
    pub actions: Vec<ActionEvent>,
    pub last_purge_at_millis: Option<u64>,
    #[serde(skip)]
    runtime: RuntimeState,
}

impl Default for State {
    fn default() -> Self {
        Self {
            settings: ThresholdSettings::default(),
            security_scan_schedule: SecurityScanSchedule::Off,
            security_scan_target: String::new(),
            last_security_scan_at_millis: None,
            beaglex_scan_schedule: SecurityScanSchedule::Off,
            last_beaglex_scan_at_millis: None,
            beaglex_legacy_schedule_migrated: false,
            beaglex_legacy_state_migrated: false,
            memory_history: Vec::new(),
            process_history: Vec::new(),
            alerts: Vec::new(),
            actions: Vec::new(),
            last_purge_at_millis: None,
            runtime: RuntimeState::default(),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct RuntimeState {
    warning_since_millis: Option<u64>,
    critical_since_millis: Option<u64>,
    emergency_since_millis: Option<u64>,
    last_alert_at_millis: Option<u64>,
    last_alert_level: Option<AlertLevel>,
    last_memory_record_at_millis: Option<u64>,
    last_process_record_at_millis: Option<u64>,
    previous_swap: Option<(u64, u64)>,
}

#[derive(Default)]
pub struct Observation {
    pub alert: Option<AlertEvent>,
    pub should_auto_purge: bool,
}

impl State {
    pub fn observe(&mut self, snapshot: &crate::monitoring::Snapshot, now: u64) -> Observation {
        self.normalise();
        if snapshot.total_memory == 0 {
            return Observation::default();
        }

        let free_bytes = snapshot
            .memory_free_bytes
            .unwrap_or_else(|| snapshot.total_memory.saturating_sub(snapshot.used_memory))
            .min(snapshot.total_memory);
        let used_bytes = snapshot.total_memory.saturating_sub(free_bytes);
        let used_percent =
            (used_bytes as f64 / snapshot.total_memory as f64 * 100.0).clamp(0.0, 100.0) as f32;
        if self
            .runtime
            .last_memory_record_at_millis
            .is_none_or(|last| now.saturating_sub(last) >= 4_000)
        {
            self.memory_history.push(MemoryPoint {
                captured_at_millis: now,
                used_percent,
                free_bytes,
                swap_out_bytes_per_second: snapshot.swap_out_bytes_per_second,
            });
            self.runtime.last_memory_record_at_millis = Some(now);
        }

        if self
            .runtime
            .last_process_record_at_millis
            .is_none_or(|last| now.saturating_sub(last) >= 60_000)
        {
            self.process_history
                .extend(
                    snapshot
                        .processes_by_memory
                        .iter()
                        .take(10)
                        .map(|process| ProcessPoint {
                            captured_at_millis: now,
                            pid: process.pid.parse::<i32>().ok(),
                            name: bounded_text(&process.name, 256),
                            memory_bytes: process.memory,
                            cpu_percent: process.cpu_percent.clamp(0.0, 100.0),
                        }),
                );
            self.runtime.last_process_record_at_millis = Some(now);
        }
        self.trim_history(now);

        let swap_pressure = snapshot
            .swap_out_bytes_per_second
            .map(|rate| rate > 32.0 * 1_024.0 * 1_024.0)
            .unwrap_or_else(|| {
                self.swap_growth_bytes_per_second(snapshot.used_swap, now)
                    > 32.0 * 1_024.0 * 1_024.0
            });
        update_hold(
            &mut self.runtime.warning_since_millis,
            used_percent >= self.settings.warning_percent,
            now,
        );
        update_hold(
            &mut self.runtime.critical_since_millis,
            used_percent >= self.settings.critical_percent,
            now,
        );
        update_hold(
            &mut self.runtime.emergency_since_millis,
            used_percent >= self.settings.emergency_percent || swap_pressure,
            now,
        );

        let level = if held(
            self.runtime.emergency_since_millis,
            self.settings.emergency_hold_seconds,
            now,
        ) {
            Some(AlertLevel::Emergency)
        } else if held(
            self.runtime.critical_since_millis,
            self.settings.critical_hold_seconds,
            now,
        ) {
            Some(AlertLevel::Critical)
        } else if held(
            self.runtime.warning_since_millis,
            self.settings.warning_hold_seconds,
            now,
        ) {
            Some(AlertLevel::Warning)
        } else {
            None
        };
        let Some(level) = level else {
            return Observation::default();
        };

        let cooldown_elapsed = self
            .runtime
            .last_alert_at_millis
            .is_none_or(|last| now.saturating_sub(last) > 300_000);
        let escalated = self
            .runtime
            .last_alert_level
            .is_none_or(|last| level.rank() > last.rank());
        if !cooldown_elapsed && !escalated {
            return Observation::default();
        }

        let event = AlertEvent {
            id: None,
            captured_at_millis: now,
            level,
            message: format!("Memory use is {:.0}%.", used_percent),
        };
        self.alerts.insert(0, event.clone());
        self.alerts.truncate(MAX_ALERTS);
        self.runtime.last_alert_at_millis = Some(now);
        self.runtime.last_alert_level = Some(level);
        let should_auto_purge = self.settings.auto_purge_enabled
            && level != AlertLevel::Warning
            && !self.purge_cooling_down(now);
        Observation {
            alert: Some(event),
            should_auto_purge,
        }
    }

    pub fn record_action(
        &mut self,
        captured_at_millis: u64,
        action: &str,
        target: &str,
        detail: &str,
    ) {
        self.actions.insert(
            0,
            ActionEvent {
                id: None,
                captured_at_millis,
                action: bounded_text(action, 128),
                target: bounded_text(target, 512),
                detail: bounded_text(detail, 2_048),
            },
        );
        self.actions.truncate(MAX_ACTIONS);
    }

    pub fn clear_alerts(&mut self) {
        self.alerts.clear();
    }

    pub fn reserve_purge(&mut self, now: u64) {
        self.last_purge_at_millis = Some(now);
    }

    pub fn purge_cooling_down(&self, now: u64) -> bool {
        self.last_purge_at_millis
            .is_some_and(|last| now.saturating_sub(last) <= 300_000)
    }

    pub fn process_names(&self) -> Vec<String> {
        let mut names = self
            .process_history
            .iter()
            .map(|point| point.name.clone())
            .collect::<Vec<_>>();
        names.sort();
        names.dedup();
        names
    }

    pub fn process_history_for(&self, name: &str) -> Vec<&ProcessPoint> {
        self.process_history
            .iter()
            .filter(|point| point.name == name)
            .collect()
    }

    pub fn normalise(&mut self) {
        if self.security_scan_target.len() > 32_768 {
            self.security_scan_target.clear();
        }
        let settings = &mut self.settings;
        settings.warning_percent = finite_clamp(settings.warning_percent, 80.0, 50.0, 95.0);
        settings.critical_percent = finite_clamp(
            settings.critical_percent,
            92.0,
            (settings.warning_percent + 1.0).max(60.0),
            99.0,
        );
        settings.emergency_percent = finite_clamp(
            settings.emergency_percent,
            97.0,
            (settings.critical_percent + 1.0).max(70.0),
            100.0,
        );
        settings.warning_hold_seconds = settings.warning_hold_seconds.clamp(5, 300);
        settings.critical_hold_seconds = settings.critical_hold_seconds.clamp(5, 180);
        settings.emergency_hold_seconds = settings.emergency_hold_seconds.clamp(5, 60);
        #[cfg(not(target_os = "macos"))]
        {
            settings.auto_purge_enabled = false;
        }
        if self.memory_history.len() > MAX_MEMORY_POINTS {
            self.memory_history
                .drain(..self.memory_history.len() - MAX_MEMORY_POINTS);
        }
        if self.process_history.len() > MAX_PROCESS_POINTS {
            self.process_history
                .drain(..self.process_history.len() - MAX_PROCESS_POINTS);
        }
        self.alerts.truncate(MAX_ALERTS);
        self.actions.truncate(MAX_ACTIONS);
    }

    fn trim_history(&mut self, now: u64) {
        let cutoff = now.saturating_sub(HISTORY_WINDOW_MILLIS);
        self.memory_history
            .retain(|point| point.captured_at_millis >= cutoff);
        self.process_history
            .retain(|point| point.captured_at_millis >= cutoff);
        if self.memory_history.len() > MAX_MEMORY_POINTS {
            self.memory_history
                .drain(..self.memory_history.len() - MAX_MEMORY_POINTS);
        }
        if self.process_history.len() > MAX_PROCESS_POINTS {
            self.process_history
                .drain(..self.process_history.len() - MAX_PROCESS_POINTS);
        }
    }

    fn swap_growth_bytes_per_second(&mut self, current: u64, now: u64) -> f64 {
        let previous = self.runtime.previous_swap.replace((current, now));
        let Some((previous_bytes, previous_at)) = previous else {
            return 0.0;
        };
        let elapsed = now.saturating_sub(previous_at);
        if !(1_000..=15_000).contains(&elapsed) {
            return 0.0;
        }
        current
            .checked_sub(previous_bytes)
            .map(|delta| delta as f64 * 1_000.0 / elapsed as f64)
            .unwrap_or(0.0)
    }
}

pub fn load() -> Result<State, String> {
    let path = state_path()?;
    let mut state = match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err("Automation state must be a regular file.".to_owned());
            }
            if metadata.len() > MAX_STATE_BYTES {
                return Err("Automation state exceeds the size limit.".to_owned());
            }
            let file = fs::File::open(path)
                .map_err(|error| format!("Could not open automation state: {error}"))?;
            let mut bytes = Vec::with_capacity(metadata.len() as usize);
            file.take(MAX_STATE_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("Could not read automation state: {error}"))?;
            if bytes.len() as u64 > MAX_STATE_BYTES {
                return Err("Automation state exceeds the size limit.".to_owned());
            }
            serde_json::from_slice(&bytes)
                .map_err(|error| format!("Could not parse automation state: {error}"))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => State::default(),
        Err(error) => return Err(format!("Could not inspect automation state: {error}")),
    };
    #[cfg(target_os = "macos")]
    {
        let mut migration_changed_state = false;
        if !state.beaglex_legacy_state_migrated {
            let issues = import_legacy_automation_state(&mut state);
            state.beaglex_legacy_state_migrated = true;
            if !issues.is_empty() {
                state.record_action(
                    now_millis(),
                    "Some legacy BeagleX data could not be imported",
                    "macOS app preferences",
                    &issues.join(", "),
                );
            }
            migration_changed_state = true;
        }
        if !state.beaglex_legacy_schedule_migrated {
            let (schedule, last_run) = legacy_beaglex_schedule();
            if let Some(schedule) = schedule {
                state.beaglex_scan_schedule = schedule;
            }
            if let Some(last_run) = last_run {
                state.last_beaglex_scan_at_millis = Some(last_run);
            }
            state.beaglex_legacy_schedule_migrated = true;
            if schedule.is_some() || last_run.is_some() {
                state.record_action(
                    now_millis(),
                    "Imported BeagleX scan schedule",
                    "macOS app preferences",
                    "Available legacy BeagleX schedule values were imported into Rust automation settings.",
                );
            }
            migration_changed_state = true;
        }
        if migration_changed_state {
            let now = now_millis();
            state.normalise();
            state.trim_history(now);
            save(&state)?;
            return Ok(state);
        }
    }
    state.normalise();
    Ok(state)
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct LegacyThresholdSettings {
    warning_percent: Option<f64>,
    critical_percent: Option<f64>,
    emergency_percent: Option<f64>,
    warning_hold_seconds: Option<f64>,
    critical_hold_seconds: Option<f64>,
    emergency_hold_seconds: Option<f64>,
    auto_purge_enabled: Option<bool>,
}

#[cfg(target_os = "macos")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyMemoryPoint {
    date: f64,
    used_percent: f64,
    free_bytes: u64,
    swap_out_bytes_per_second: Option<f64>,
}

#[cfg(target_os = "macos")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyProcessPoint {
    date: f64,
    pid: i32,
    name: String,
    memory_bytes: u64,
    cpu_percent: f64,
}

#[cfg(target_os = "macos")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyAlertEvent {
    id: String,
    date: f64,
    level: AlertLevel,
    message: String,
}

#[cfg(target_os = "macos")]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyActionEvent {
    id: String,
    date: f64,
    action: String,
    target: String,
    detail: String,
}

#[cfg(target_os = "macos")]
fn import_legacy_automation_state(state: &mut State) -> Vec<&'static str> {
    use core_foundation::base::TCFType;
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::CFPreferencesAppSynchronize;

    const DOMAIN: &str = "com.yumore.OSXUtility";
    let domain = CFString::new(DOMAIN);
    unsafe {
        CFPreferencesAppSynchronize(domain.as_concrete_TypeRef());
    }

    let mut issues = Vec::new();
    let mut imported_any = false;
    match read_legacy_threshold_settings(&domain) {
        Ok(Some(settings)) => {
            apply_legacy_threshold_settings(&mut state.settings, settings);
            imported_any = true;
        }
        Ok(None) => {}
        Err(()) => issues.push("BeagleX.automationSettings"),
    }

    let mut remaining_bytes = MAX_LEGACY_AUTOMATION_BYTES;
    if let Some(points) = read_legacy_json::<Vec<LegacyMemoryPoint>>(
        "BeagleX.memoryHistory",
        &domain,
        &mut remaining_bytes,
    )
    .unwrap_or_else(|()| {
        issues.push("BeagleX.memoryHistory");
        None
    }) {
        let imported = points.len();
        let converted = points
            .into_iter()
            .filter_map(|point| {
                Some(MemoryPoint {
                    captured_at_millis: legacy_date_millis(point.date)?,
                    used_percent: legacy_percent(point.used_percent)?,
                    free_bytes: point.free_bytes,
                    swap_out_bytes_per_second: point
                        .swap_out_bytes_per_second
                        .filter(|value| value.is_finite() && *value >= 0.0),
                })
            })
            .collect::<Vec<_>>();
        if converted.len() < imported {
            issues.push("BeagleX.memoryHistory contained invalid points");
        }
        imported_any |= !converted.is_empty();
        state.memory_history.extend(converted);
        state
            .memory_history
            .sort_by_key(|point| point.captured_at_millis);
        state.memory_history.dedup_by_key(|point| {
            (
                point.captured_at_millis,
                point.used_percent.to_bits(),
                point.free_bytes,
            )
        });
    }

    if let Some(points) = read_legacy_json::<Vec<LegacyProcessPoint>>(
        "BeagleX.processHistory",
        &domain,
        &mut remaining_bytes,
    )
    .unwrap_or_else(|()| {
        issues.push("BeagleX.processHistory");
        None
    }) {
        let imported = points.len();
        let converted = points
            .into_iter()
            .filter_map(|point| {
                Some(ProcessPoint {
                    captured_at_millis: legacy_date_millis(point.date)?,
                    pid: Some(point.pid),
                    name: bounded_text(&point.name, 256),
                    memory_bytes: point.memory_bytes,
                    cpu_percent: legacy_percent(point.cpu_percent)?,
                })
            })
            .collect::<Vec<_>>();
        if converted.len() < imported {
            issues.push("BeagleX.processHistory contained invalid points");
        }
        imported_any |= !converted.is_empty();
        state.process_history.extend(converted);
        state
            .process_history
            .sort_by_key(|point| (point.captured_at_millis, point.pid, point.name.clone()));
        state
            .process_history
            .dedup_by_key(|point| (point.captured_at_millis, point.pid, point.name.clone()));
    }

    if let Some(events) = read_legacy_json::<Vec<LegacyAlertEvent>>(
        "BeagleX.alertHistory",
        &domain,
        &mut remaining_bytes,
    )
    .unwrap_or_else(|()| {
        issues.push("BeagleX.alertHistory");
        None
    }) {
        imported_any |= !events.is_empty();
        state.alerts.extend(events.into_iter().filter_map(|event| {
            Some(AlertEvent {
                id: bounded_optional_id(event.id),
                captured_at_millis: legacy_date_millis(event.date)?,
                level: event.level,
                message: bounded_text(&event.message, 2_048),
            })
        }));
        state
            .alerts
            .sort_by_key(|event| std::cmp::Reverse(event.captured_at_millis));
        let mut seen = std::collections::HashSet::new();
        state.alerts.retain(|event| {
            seen.insert((
                event.id.clone(),
                event.captured_at_millis,
                event.level,
                event.message.clone(),
            ))
        });
    }

    if let Some(events) = read_legacy_json::<Vec<LegacyActionEvent>>(
        "BeagleX.actionHistory",
        &domain,
        &mut remaining_bytes,
    )
    .unwrap_or_else(|()| {
        issues.push("BeagleX.actionHistory");
        None
    }) {
        imported_any |= !events.is_empty();
        state.actions.extend(events.into_iter().filter_map(|event| {
            Some(ActionEvent {
                id: bounded_optional_id(event.id),
                captured_at_millis: legacy_date_millis(event.date)?,
                action: bounded_text(&event.action, 128),
                target: bounded_text(&event.target, 512),
                detail: bounded_text(&event.detail, 2_048),
            })
        }));
        state
            .actions
            .sort_by_key(|event| std::cmp::Reverse(event.captured_at_millis));
        let mut seen = std::collections::HashSet::new();
        state.actions.retain(|event| {
            seen.insert((
                event.id.clone(),
                event.captured_at_millis,
                event.action.clone(),
                event.target.clone(),
                event.detail.clone(),
            ))
        });
    }

    if imported_any {
        state.record_action(
            now_millis(),
            "Imported BeagleX automation history",
            "macOS app preferences",
            "Available legacy thresholds, memory/process history, alerts, and actions were imported into Rust automation settings.",
        );
    }

    if state.memory_history.len() > MAX_MEMORY_POINTS {
        state
            .memory_history
            .drain(..state.memory_history.len() - MAX_MEMORY_POINTS);
    }
    if state.process_history.len() > MAX_PROCESS_POINTS {
        state
            .process_history
            .drain(..state.process_history.len() - MAX_PROCESS_POINTS);
    }
    issues
}

#[cfg(target_os = "macos")]
fn apply_legacy_threshold_settings(
    current: &mut ThresholdSettings,
    legacy: LegacyThresholdSettings,
) {
    if current.warning_percent == 80.0 {
        if let Some(value) = legacy.warning_percent {
            current.warning_percent = value as f32;
        }
    }
    if current.critical_percent == 92.0 {
        if let Some(value) = legacy.critical_percent {
            current.critical_percent = value as f32;
        }
    }
    if current.emergency_percent == 97.0 {
        if let Some(value) = legacy.emergency_percent {
            current.emergency_percent = value as f32;
        }
    }
    if current.warning_hold_seconds == 60 {
        if let Some(value) = legacy.warning_hold_seconds {
            if let Some(seconds) = legacy_hold_seconds(value) {
                current.warning_hold_seconds = seconds;
            }
        }
    }
    if current.critical_hold_seconds == 30 {
        if let Some(value) = legacy.critical_hold_seconds {
            if let Some(seconds) = legacy_hold_seconds(value) {
                current.critical_hold_seconds = seconds;
            }
        }
    }
    if current.emergency_hold_seconds == 10 {
        if let Some(value) = legacy.emergency_hold_seconds {
            if let Some(seconds) = legacy_hold_seconds(value) {
                current.emergency_hold_seconds = seconds;
            }
        }
    }
    if !current.auto_purge_enabled {
        if let Some(value) = legacy.auto_purge_enabled {
            current.auto_purge_enabled = value;
        }
    }
}

#[cfg(target_os = "macos")]
fn legacy_hold_seconds(value: f64) -> Option<u16> {
    value
        .is_finite()
        .then(|| value.round().clamp(0.0, u16::MAX as f64) as u16)
}

#[cfg(target_os = "macos")]
fn legacy_percent(value: f64) -> Option<f32> {
    let value = value as f32;
    value.is_finite().then(|| value.clamp(0.0, 100.0))
}

#[cfg(target_os = "macos")]
fn bounded_optional_id(value: String) -> Option<String> {
    (value.len() <= 128 && !value.is_empty()).then_some(value)
}

#[cfg(target_os = "macos")]
fn legacy_date_millis(seconds_since_reference_date: f64) -> Option<u64> {
    const APPLE_REFERENCE_DATE_UNIX_SECONDS: f64 = 978_307_200.0;
    let unix_millis = (seconds_since_reference_date + APPLE_REFERENCE_DATE_UNIX_SECONDS) * 1_000.0;
    let now = now_millis() as f64;
    (unix_millis.is_finite()
        && (0.0..=u64::MAX as f64).contains(&unix_millis)
        && unix_millis <= now + 300_000.0)
        .then_some(unix_millis.round() as u64)
}

#[cfg(target_os = "macos")]
fn read_legacy_json<T: DeserializeOwned>(
    key: &str,
    domain: &core_foundation::string::CFString,
    remaining_bytes: &mut usize,
) -> Result<Option<T>, ()> {
    use core_foundation::base::TCFType;
    use core_foundation::data::CFData;

    let Some(value) = copy_legacy_preference(key, domain) else {
        return Ok(None);
    };
    let data = value.downcast::<CFData>().map_err(|_| ())?;
    let length = usize::try_from(data.len()).map_err(|_| ())?;
    if length > *remaining_bytes {
        return Err(());
    }
    *remaining_bytes -= length;
    serde_json::from_slice(data.bytes())
        .map(Some)
        .map_err(|_| ())
}

#[cfg(target_os = "macos")]
fn read_legacy_threshold_settings(
    domain: &core_foundation::string::CFString,
) -> Result<Option<LegacyThresholdSettings>, ()> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use core_foundation_sys::dictionary::CFDictionaryGetValue;

    let Some(value) = copy_legacy_preference("BeagleX.automationSettings", domain) else {
        return Ok(None);
    };
    let dictionary = value.downcast::<CFDictionary>().map_err(|_| ())?;
    if dictionary.len() > 32 {
        return Err(());
    }
    let mut settings = LegacyThresholdSettings::default();
    let mut any_value = false;
    for (key, slot) in [
        ("warningThreshold", &mut settings.warning_percent),
        ("criticalThreshold", &mut settings.critical_percent),
        ("emergencyThreshold", &mut settings.emergency_percent),
        ("warningHoldSeconds", &mut settings.warning_hold_seconds),
        ("criticalHoldSeconds", &mut settings.critical_hold_seconds),
        ("emergencyHoldSeconds", &mut settings.emergency_hold_seconds),
    ] {
        let cf_key = CFString::new(key);
        let raw = unsafe {
            CFDictionaryGetValue(
                dictionary.as_concrete_TypeRef(),
                cf_key.as_concrete_TypeRef().cast(),
            )
        };
        if raw.is_null() {
            continue;
        }
        let number = unsafe { CFType::wrap_under_get_rule(raw.cast()) }
            .downcast::<CFNumber>()
            .map_err(|_| ())?;
        let value = number.to_f64().ok_or(())?;
        *slot = Some(value);
        any_value = true;
    }
    let auto_purge_key = CFString::new("autoPurgeEnabled");
    let raw = unsafe {
        CFDictionaryGetValue(
            dictionary.as_concrete_TypeRef(),
            auto_purge_key.as_concrete_TypeRef().cast(),
        )
    };
    if !raw.is_null() {
        let number = unsafe { CFType::wrap_under_get_rule(raw.cast()) }
            .downcast::<CFNumber>()
            .map_err(|_| ())?;
        settings.auto_purge_enabled = Some(number.to_f64().ok_or(())? == 1.0);
        any_value = true;
    }
    Ok(any_value.then_some(settings))
}

#[cfg(target_os = "macos")]
fn copy_legacy_preference(
    key: &str,
    domain: &core_foundation::string::CFString,
) -> Option<core_foundation::base::CFType> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::CFPreferencesCopyAppValue;

    let key = CFString::new(key);
    let value = unsafe {
        CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef())
    };
    (!value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
}

#[cfg(target_os = "macos")]
fn legacy_beaglex_schedule() -> (Option<SecurityScanSchedule>, Option<u64>) {
    const DOMAIN: &str = "com.yumore.OSXUtility";
    let schedule = Command::new("/usr/bin/defaults")
        .args(["read", DOMAIN, "BeagleX.scanSchedule"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(
            |output| match String::from_utf8_lossy(&output.stdout).trim() {
                "Daily" => Some(SecurityScanSchedule::Daily),
                "Weekly" => Some(SecurityScanSchedule::Weekly),
                "Off" => Some(SecurityScanSchedule::Off),
                _ => None,
            },
        );
    let last_run = Command::new("/usr/bin/defaults")
        .args(["read", DOMAIN, "BeagleX.lastScheduledScan"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse::<f64>()
                .ok()
        })
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .map(|seconds| (seconds * 1_000.0).min(u64::MAX as f64) as u64);
    (schedule, last_run)
}

pub fn save(state: &State) -> Result<(), String> {
    let path = state_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "Automation state directory is unavailable.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create automation state directory: {error}"))?;
    let bytes = serde_json::to_vec(state)
        .map_err(|error| format!("Could not encode automation state: {error}"))?;
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err("Automation state exceeds the size limit.".to_owned());
    }
    let mut temporary = tempfile::Builder::new()
        .prefix(".automation-state-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create automation state file: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write automation state: {error}"))?;
    temporary
        .persist(&path)
        .map_err(|error| format!("Could not replace automation state: {}", error.error))?;
    Ok(())
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

pub fn format_timestamp(millis: u64) -> String {
    let seconds = (millis / 1_000) as i64;
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        day_seconds / 3_600,
        (day_seconds % 3_600) / 60
    )
}

fn state_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").ok_or("The user home directory is unavailable.")?;
        return Ok(PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("OSXUtility")
            .join("automation-state.json"));
    }
    #[cfg(target_os = "windows")]
    {
        let root =
            std::env::var_os("APPDATA").ok_or("The user config directory is unavailable.")?;
        return Ok(PathBuf::from(root)
            .join("OSXUtility")
            .join("automation-state.json"));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
            if PathBuf::from(&path).is_absolute() {
                return Ok(PathBuf::from(path)
                    .join("osxutility")
                    .join("automation-state.json"));
            }
        }
        let home = std::env::var_os("HOME").ok_or("The user home directory is unavailable.")?;
        return Ok(PathBuf::from(home)
            .join(".config")
            .join("osxutility")
            .join("automation-state.json"));
    }
    #[allow(unreachable_code)]
    Err("Automation state storage is not supported on this platform.".to_owned())
}

fn update_hold(started_at: &mut Option<u64>, active: bool, now: u64) {
    if active {
        started_at.get_or_insert(now);
    } else {
        *started_at = None;
    }
}

fn held(started_at: Option<u64>, seconds: u16, now: u64) -> bool {
    started_at.is_some_and(|started| now.saturating_sub(started) >= u64::from(seconds) * 1_000)
}

fn finite_clamp(value: f32, fallback: f32, minimum: f32, maximum: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        fallback
    }
}

fn bounded_text(value: &str, maximum: usize) -> String {
    value.chars().take(maximum).collect()
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}
