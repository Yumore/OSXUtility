use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const MAX_KUDU_SCHEDULES: usize = 10;
pub const MAX_KUDU_SCHEDULE_TASKS: usize = 20;
pub const MAX_KUDU_SCHEDULE_NAME_CHARS: usize = 100;
pub const MAX_KUDU_SCHEDULE_ID_CHARS: usize = 100;
pub const MAX_KUDU_SCHEDULE_SUBCATEGORIES: usize = 100;
pub const MAX_KUDU_SCHEDULE_SUBCATEGORY_CHARS: usize = 200;

/// Local settings contract shared by the UI and the Windows config-store adapter.
pub trait KuduScheduleStore: Send + Sync {
    fn list(&self) -> Result<Vec<KuduScheduleEntry>, String>;
    fn save(&self, entries: &[KuduScheduleEntry]) -> Result<Vec<KuduScheduleEntry>, String>;

    /// Applies a bookkeeping update only while the user's schedule definition is unchanged.
    /// Windows stores override this with a serialized read/modify/write operation.
    fn update_entry(
        &self,
        schedule_id: &str,
        expected_definition: &str,
        update: &mut dyn FnMut(&mut KuduScheduleEntry) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let mut entries = self.list()?;
        let Some(entry) = entries.iter_mut().find(|entry| entry.id == schedule_id) else {
            return Ok(false);
        };
        if entry.definition()? != expected_definition || !update(entry)? {
            return Ok(false);
        }
        self.save(&entries)?;
        Ok(true)
    }

    /// Atomically claims a due/manual occurrence before dispatch so process restart cannot replay it.
    fn claim_occurrence(&self, snapshot: &KuduScheduleEntry, due_at: &str) -> Result<bool, String> {
        let definition = snapshot.definition()?;
        let due_epoch = parse_rfc3339_epoch_millis(due_at)
            .ok_or_else(|| "计划消费时间戳格式无效。".to_owned())?;
        let mut update = |current: &mut KuduScheduleEntry| {
            if !current.enabled {
                return Ok(false);
            }
            let consumed = current
                .last_due_at
                .as_deref()
                .and_then(parse_rfc3339_epoch_millis)
                .into_iter()
                .chain(
                    current
                        .last_run_at
                        .as_deref()
                        .and_then(parse_rfc3339_epoch_millis),
                )
                .max();
            if consumed.is_some_and(|consumed| consumed >= due_epoch) {
                return Ok(false);
            }
            current.last_due_at = Some(due_at.to_owned());
            Ok(true)
        };
        self.update_entry(&snapshot.id, &definition, &mut update)
    }
}

/// Runtime IPC contract. Scheduling and dispatch remain separate from settings persistence.
pub trait KuduScheduleRuntimeProvider: Send + Sync {
    fn runtime(&self) -> Result<Vec<KuduScheduleRuntime>, String>;
    fn run_now(&self, schedule_id: &str) -> Result<Option<KuduScheduleRuntime>, String>;
    /// Delivers scheduled workflows to the host UI. The host acknowledges each returned trigger.
    fn take_pending_triggers(&self) -> Result<Vec<KuduScheduleRunTrigger>, String>;
    fn acknowledge(&self, schedule_id: &str, run_id: &str) -> Result<bool, String>;
    fn authorize_step(
        &self,
        schedule_id: &str,
        run_id: &str,
    ) -> Result<KuduScheduleAuthorization, String>;
    fn complete(
        &self,
        schedule_id: &str,
        run_id: &str,
        status: KuduScheduleCompletionStatus,
    ) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum KuduScheduleTaskType {
    #[serde(rename = "cleaner:system")]
    CleanerSystem,
    #[serde(rename = "cleaner:browsers")]
    CleanerBrowsers,
    #[serde(rename = "cleaner:apps")]
    CleanerApps,
    #[serde(rename = "cleaner:gaming")]
    CleanerGaming,
    #[serde(rename = "cleaner:recycleBin")]
    CleanerRecycleBin,
    #[serde(rename = "cleaner:databases")]
    CleanerDatabases,
    #[serde(rename = "registry")]
    Registry,
    #[serde(rename = "drivers")]
    Drivers,
    #[serde(rename = "software-update")]
    SoftwareUpdate,
    #[serde(rename = "cve-scan")]
    CveScan,
}

impl KuduScheduleTaskType {
    pub const ALL: [Self; 10] = [
        Self::CleanerSystem,
        Self::CleanerBrowsers,
        Self::CleanerApps,
        Self::CleanerGaming,
        Self::CleanerRecycleBin,
        Self::CleanerDatabases,
        Self::Registry,
        Self::Drivers,
        Self::SoftwareUpdate,
        Self::CveScan,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::CleanerSystem => "cleaner:system",
            Self::CleanerBrowsers => "cleaner:browsers",
            Self::CleanerApps => "cleaner:apps",
            Self::CleanerGaming => "cleaner:gaming",
            Self::CleanerRecycleBin => "cleaner:recycleBin",
            Self::CleanerDatabases => "cleaner:databases",
            Self::Registry => "registry",
            Self::Drivers => "drivers",
            Self::SoftwareUpdate => "software-update",
            Self::CveScan => "cve-scan",
        }
    }

    pub fn is_cleaner(self) -> bool {
        self.key().starts_with("cleaner:")
    }

    pub fn supports_subcategories(self) -> bool {
        self.is_cleaner() && self != Self::CleanerRecycleBin
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KuduScheduleFrequency {
    Daily,
    Weekly,
    Monthly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KuduScheduleRunStatus {
    Success,
    Partial,
    Failed,
    Never,
    Skipped,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KuduScheduleCompletionStatus {
    Success,
    Partial,
    Failed,
    Skipped,
    Deferred,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduScheduleAuthorization {
    pub allowed: bool,
    pub reason: Option<KuduScheduleWaitingReason>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KuduScheduleWaitingReason {
    Idle,
    Power,
    GameMode,
    Window,
    Disk,
    Unknown,
    Busy,
    Disabled,
    Changed,
    Unavailable,
    Interrupted,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct KuduScheduleConditions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_minutes: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ac_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_for_game_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_start: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_end: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_below_percent: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduScheduleEntry {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub frequency: KuduScheduleFrequency,
    pub day: u8,
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
    pub tasks: Vec<KuduScheduleTaskType>,
    pub auto_apply: bool,
    pub last_run_at: Option<String>,
    pub last_run_status: KuduScheduleRunStatus,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conditions: Option<KuduScheduleConditions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missed_run: Option<KuduScheduleMissedRunPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleaner_subcategories: Option<BTreeMap<KuduScheduleTaskType, Vec<String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_due_at: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KuduScheduleMissedRunPolicy {
    #[default]
    Skip,
    Once,
}

impl KuduScheduleEntry {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.chars().count() > MAX_KUDU_SCHEDULE_ID_CHARS {
            return Err("计划 ID 不能超过 100 个字符。".to_owned());
        }
        if self.name.chars().count() > MAX_KUDU_SCHEDULE_NAME_CHARS {
            return Err("计划名称不能超过 100 个字符。".to_owned());
        }
        let max_day = match self.frequency {
            KuduScheduleFrequency::Daily => 31,
            KuduScheduleFrequency::Weekly => 6,
            KuduScheduleFrequency::Monthly => 31,
        };
        let min_day = u8::from(self.frequency == KuduScheduleFrequency::Monthly);
        if !(min_day..=max_day).contains(&self.day) {
            return Err("计划日期超出当前频率支持范围。".to_owned());
        }
        if self.hour > 23 || self.minute > 59 {
            return Err("计划时间必须在 00:00 到 23:59 之间。".to_owned());
        }
        if self.tasks.len() > MAX_KUDU_SCHEDULE_TASKS {
            return Err("每个计划最多可包含 20 个任务。".to_owned());
        }
        if let Some(conditions) = &self.conditions {
            validate_schedule_conditions(conditions)?;
        }
        if let Some(subcategories) = &self.cleaner_subcategories {
            for (task, values) in subcategories {
                if !task.supports_subcategories() {
                    return Err("回收站或非清理任务不支持清理子类别范围。".to_owned());
                }
                if values.len() > MAX_KUDU_SCHEDULE_SUBCATEGORIES
                    || values.iter().any(|value| {
                        value.is_empty()
                            || value.chars().count() > MAX_KUDU_SCHEDULE_SUBCATEGORY_CHARS
                    })
                {
                    return Err("清理子类别最多 100 项，且每项长度不得超过 200 个字符。".to_owned());
                }
            }
        }
        if self
            .last_run_at
            .as_deref()
            .is_some_and(|timestamp| timestamp.len() > 50)
        {
            return Err("计划上次运行时间不能超过 50 个字符。".to_owned());
        }
        if self.last_due_at.as_deref().is_some_and(|timestamp| {
            timestamp.len() > 50 || parse_rfc3339_epoch_millis(timestamp).is_none()
        }) {
            return Err("计划消费时间戳格式无效。".to_owned());
        }
        if self.created_at.len() > 50 {
            return Err("计划创建时间不能超过 50 个字符。".to_owned());
        }
        Ok(())
    }

    /// Canonical definition fingerprint; scheduler bookkeeping fields are excluded.
    pub fn definition(&self) -> Result<String, String> {
        serde_json::to_string(&(
            &self.name,
            self.enabled,
            &self.tasks,
            self.auto_apply,
            &self.conditions,
            &self.cleaner_subcategories,
            self.frequency,
            self.day,
            self.hour,
            self.minute,
            self.missed_run,
        ))
        .map_err(|error| format!("生成计划定义摘要失败：{error}"))
    }
}

pub fn validate_schedule_list(entries: &[KuduScheduleEntry]) -> Result<(), String> {
    if entries.len() > MAX_KUDU_SCHEDULES {
        return Err("最多只能保存 10 个计划。".to_owned());
    }
    for entry in entries {
        entry.validate()?;
    }
    Ok(())
}

pub fn validate_schedule_conditions(conditions: &KuduScheduleConditions) -> Result<(), String> {
    if conditions.idle_minutes.is_some_and(|minutes| minutes > 120) {
        return Err("空闲时间必须在 0 到 120 分钟之间。".to_owned());
    }
    if conditions
        .free_below_percent
        .is_some_and(|percent| !(1..=100).contains(&percent))
    {
        return Err("磁盘剩余空间阈值必须在 1 到 100 之间。".to_owned());
    }
    if conditions.window_start.is_some() != conditions.window_end.is_some() {
        return Err("运行时间窗口必须同时设置开始和结束时间。".to_owned());
    }
    if conditions
        .window_start
        .into_iter()
        .chain(conditions.window_end)
        .any(|minute| minute > 1439)
    {
        return Err("运行时间窗口必须在 00:00 到 23:59 之间。".to_owned());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KuduScheduleEnvironment {
    pub idle_seconds: Option<u64>,
    pub on_battery: Option<bool>,
    pub game_mode: Option<bool>,
    pub free_percent: Option<u8>,
}

pub fn schedule_waiting_reason(
    conditions: &KuduScheduleConditions,
    environment: KuduScheduleEnvironment,
    minute_of_day: u16,
) -> Option<KuduScheduleWaitingReason> {
    if conditions.pause_for_game_mode != Some(false) {
        match environment.game_mode {
            None => return Some(KuduScheduleWaitingReason::Unknown),
            Some(true) => return Some(KuduScheduleWaitingReason::GameMode),
            Some(false) => {}
        }
    }
    if conditions.ac_only == Some(true) {
        match environment.on_battery {
            None => return Some(KuduScheduleWaitingReason::Unknown),
            Some(true) => return Some(KuduScheduleWaitingReason::Power),
            Some(false) => {}
        }
    }
    if let Some(required_minutes) = conditions.idle_minutes.filter(|minutes| *minutes > 0) {
        match environment.idle_seconds {
            None => return Some(KuduScheduleWaitingReason::Unknown),
            Some(seconds) if seconds < u64::from(required_minutes) * 60 => {
                return Some(KuduScheduleWaitingReason::Idle);
            }
            Some(_) => {}
        }
    }
    if let (Some(start), Some(end)) = (conditions.window_start, conditions.window_end) {
        if start != end {
            let in_window = if start < end {
                (start..end).contains(&minute_of_day)
            } else {
                minute_of_day >= start || minute_of_day < end
            };
            if !in_window {
                return Some(KuduScheduleWaitingReason::Window);
            }
        }
    }
    if let Some(required_free) = conditions.free_below_percent.filter(|percent| *percent > 0) {
        match environment.free_percent {
            None => return Some(KuduScheduleWaitingReason::Unknown),
            Some(free) if free >= required_free => return Some(KuduScheduleWaitingReason::Disk),
            Some(_) => {}
        }
    }
    None
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct KuduLocalDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl KuduLocalDateTime {
    pub fn validate(self) -> Result<(), String> {
        if !(1..=12).contains(&self.month)
            || self.day == 0
            || self.day > days_in_month(self.year, self.month)
            || self.hour > 23
            || self.minute > 59
        {
            return Err("本地日期时间字段无效。".to_owned());
        }
        Ok(())
    }

    pub fn minute_index(self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 1440
            + i64::from(self.hour) * 60
            + i64::from(self.minute)
    }

    fn from_minute_index(value: i64) -> Self {
        let days = value.div_euclid(1440);
        let minute_of_day = value.rem_euclid(1440);
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month,
            day,
            hour: (minute_of_day / 60) as u8,
            minute: (minute_of_day % 60) as u8,
        }
    }

    pub fn weekday(self) -> u8 {
        (days_from_civil(self.year, self.month, self.day) + 4).rem_euclid(7) as u8
    }
}

/// Returns the next occurrence in the machine's local calendar, matching Kudu's UI/scheduler.
pub fn next_schedule_occurrence(
    entry: &KuduScheduleEntry,
    now: KuduLocalDateTime,
) -> Option<KuduLocalDateTime> {
    if !entry.enabled || now.validate().is_err() {
        return None;
    }
    let mut candidate = KuduLocalDateTime {
        hour: entry.hour,
        minute: entry.minute,
        ..now
    };
    match entry.frequency {
        KuduScheduleFrequency::Daily => {}
        KuduScheduleFrequency::Weekly => {
            let delta = (i16::from(entry.day) - i16::from(now.weekday()) + 7) % 7;
            candidate = add_local_days(candidate, i64::from(delta as u8));
        }
        KuduScheduleFrequency::Monthly => {
            candidate.day = entry
                .day
                .min(days_in_month(candidate.year, candidate.month));
        }
    }
    if candidate <= now {
        candidate = match entry.frequency {
            KuduScheduleFrequency::Daily => add_local_days(candidate, 1),
            KuduScheduleFrequency::Weekly => add_local_days(candidate, 7),
            KuduScheduleFrequency::Monthly => next_month_occurrence(candidate, entry.day),
        };
    }
    Some(candidate)
}

/// Returns the most recent local calendar occurrence, coalescing any backlog to one run.
pub fn previous_schedule_occurrence(
    entry: &KuduScheduleEntry,
    now: KuduLocalDateTime,
) -> Option<KuduLocalDateTime> {
    if !entry.enabled || now.validate().is_err() {
        return None;
    }
    let mut candidate = KuduLocalDateTime {
        hour: entry.hour,
        minute: entry.minute,
        ..now
    };
    match entry.frequency {
        KuduScheduleFrequency::Daily => {}
        KuduScheduleFrequency::Weekly => {
            let delta = (i16::from(now.weekday()) - i16::from(entry.day) + 7) % 7;
            candidate = add_local_days(candidate, -i64::from(delta as u8));
        }
        KuduScheduleFrequency::Monthly => {
            candidate.day = entry
                .day
                .min(days_in_month(candidate.year, candidate.month));
        }
    }
    if candidate > now {
        candidate = match entry.frequency {
            KuduScheduleFrequency::Daily => add_local_days(candidate, -1),
            KuduScheduleFrequency::Weekly => add_local_days(candidate, -7),
            KuduScheduleFrequency::Monthly => previous_month_occurrence(candidate, entry.day),
        };
    }
    Some(candidate)
}

pub fn due_schedule_occurrence(
    entry: &KuduScheduleEntry,
    now: KuduLocalDateTime,
    created_at: Option<KuduLocalDateTime>,
    consumed_at: Option<KuduLocalDateTime>,
    waiting_for_run: bool,
) -> Option<KuduLocalDateTime> {
    let due = previous_schedule_occurrence(entry, now)?;
    let due_index = due.minute_index();
    if created_at.is_some_and(|created| due_index < created.minute_index())
        || consumed_at.is_some_and(|consumed| due_index <= consumed.minute_index())
    {
        return None;
    }
    if entry.missed_run.unwrap_or_default() != KuduScheduleMissedRunPolicy::Once
        && !waiting_for_run
        && now.minute_index() - due_index > 2
    {
        return None;
    }
    Some(due)
}

fn add_local_days(value: KuduLocalDateTime, days: i64) -> KuduLocalDateTime {
    KuduLocalDateTime::from_minute_index(value.minute_index() + days * 1440)
}

fn next_month_occurrence(value: KuduLocalDateTime, requested_day: u8) -> KuduLocalDateTime {
    let (year, month) = if value.month == 12 {
        (value.year + 1, 1)
    } else {
        (value.year, value.month + 1)
    };
    KuduLocalDateTime {
        year,
        month,
        day: requested_day.min(days_in_month(year, month)),
        ..value
    }
}

fn previous_month_occurrence(value: KuduLocalDateTime, requested_day: u8) -> KuduLocalDateTime {
    let (year, month) = if value.month == 1 {
        (value.year - 1, 12)
    } else {
        (value.year, value.month - 1)
    };
    KuduLocalDateTime {
        year,
        month,
        day: requested_day.min(days_in_month(year, month)),
        ..value
    }
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

// Howard Hinnant's civil calendar conversions; day zero is 1970-01-01.
fn days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let year = year - (month <= 2) as i32;
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i32::from(month);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i32::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    i64::from(era * 146097 + day_of_era - 719468)
}

fn civil_from_days(days: i64) -> (i32, u8, u8) {
    let days = days + 719468;
    let era = days.div_euclid(146097);
    let day_of_era = days - era * 146097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + (month <= 2) as i64;
    (year as i32, month as u8, day as u8)
}

/// Parse the ISO-8601 timestamp subset emitted by JavaScript's `toISOString`.
pub fn parse_rfc3339_epoch_millis(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 20
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || bytes.get(10) != Some(&b'T')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }
    let number = |start: usize, end: usize| -> Option<i32> {
        let text = std::str::from_utf8(bytes.get(start..end)?).ok()?;
        if !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()
    };
    let year = number(0, 4)?;
    let month = number(5, 7)? as u8;
    let day = number(8, 10)? as u8;
    let hour = number(11, 13)? as u8;
    let minute = number(14, 16)? as u8;
    let second = number(17, 19)? as u8;
    let mut millis = 0_i64;
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let fraction_start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        let fraction = std::str::from_utf8(bytes.get(fraction_start..index)?).ok()?;
        if fraction.is_empty() {
            return None;
        }
        let mut padded = fraction.chars().take(3).collect::<String>();
        while padded.len() < 3 {
            padded.push('0');
        }
        millis = padded.parse::<i64>().ok()?;
    }
    let offset_seconds = if bytes.get(index) == Some(&b'Z') && index + 1 == bytes.len() {
        0_i64
    } else if matches!(bytes.get(index), Some(b'+') | Some(b'-'))
        && bytes.get(index + 3) == Some(&b':')
        && index + 6 == bytes.len()
    {
        let sign = if bytes[index] == b'+' { 1_i64 } else { -1_i64 };
        let offset_hour = number(index + 1, index + 3)?;
        let offset_minute = number(index + 4, index + 6)?;
        if offset_hour > 23 || offset_minute > 59 {
            return None;
        }
        sign * i64::from(offset_hour * 3600 + offset_minute * 60)
    } else {
        return None;
    };
    KuduLocalDateTime {
        year,
        month,
        day,
        hour,
        minute,
    }
    .validate()
    .ok()?;
    if second > 59 {
        return None;
    }
    Some(
        days_from_civil(year, month, day) * 86_400_000
            + i64::from(hour) * 3_600_000
            + i64::from(minute) * 60_000
            + i64::from(second) * 1000
            + millis
            - offset_seconds * 1000,
    )
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduScheduleRuntime {
    pub id: String,
    pub reason: Option<KuduScheduleWaitingReason>,
    pub running: bool,
    pub evaluated_at: String,
    pub next_evaluation_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduScheduleRunTrigger {
    pub schedule_id: String,
    pub run_id: String,
    pub schedule_name: String,
    #[serde(default = "default_scheduled_trigger")]
    pub scheduled: bool,
    pub tasks: Vec<KuduScheduleTaskType>,
    pub auto_apply: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleaner_subcategories: Option<BTreeMap<KuduScheduleTaskType, Vec<String>>>,
}

fn default_scheduled_trigger() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(frequency: KuduScheduleFrequency, day: u8) -> KuduScheduleEntry {
        KuduScheduleEntry {
            id: "schedule-1".to_owned(),
            name: "Nightly".to_owned(),
            enabled: true,
            frequency,
            day,
            hour: 9,
            minute: 30,
            tasks: vec![KuduScheduleTaskType::CleanerSystem],
            auto_apply: false,
            last_run_at: None,
            last_run_status: KuduScheduleRunStatus::Never,
            created_at: "2026-01-01T00:00:00.000Z".to_owned(),
            conditions: None,
            missed_run: None,
            cleaner_subcategories: None,
            last_due_at: None,
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn serde_contract_matches_kudu_camel_case_fields_and_task_names() {
        let value = serde_json::to_value(entry(KuduScheduleFrequency::Daily, 0)).unwrap();
        assert_eq!(value["frequency"], "daily");
        assert_eq!(value["tasks"][0], "cleaner:system");
        assert!(value.get("autoApply").is_some());
        assert!(value.get("auto_apply").is_none());
        assert!(value["lastRunAt"].is_null());
        assert_eq!(value["minute"], 30);
        let parsed: KuduScheduleEntry = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.tasks, [KuduScheduleTaskType::CleanerSystem]);
    }

    #[test]
    fn preserves_forward_compatible_fields_and_legacy_optional_defaults() {
        let mut value = serde_json::to_value(entry(KuduScheduleFrequency::Daily, 0)).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("futureField".to_owned(), Value::Bool(true));
        value.as_object_mut().unwrap().remove("minute");
        let parsed: KuduScheduleEntry = serde_json::from_value(value).unwrap();
        assert_eq!(parsed.minute, 0);
        assert_eq!(parsed.extra.get("futureField"), Some(&Value::Bool(true)));
        let saved = serde_json::to_value(parsed).unwrap();
        assert_eq!(saved["futureField"], true);
    }

    #[test]
    fn rejects_missing_required_schedule_fields_but_accepts_optional_minute() {
        let mut value = serde_json::to_value(entry(KuduScheduleFrequency::Daily, 0)).unwrap();
        value.as_object_mut().unwrap().remove("minute");
        assert!(serde_json::from_value::<KuduScheduleEntry>(value.clone()).is_ok());
        value.as_object_mut().unwrap().remove("tasks");
        assert!(serde_json::from_value::<KuduScheduleEntry>(value).is_err());
    }

    #[test]
    fn validates_upstream_limits_conditions_and_subcategory_rules() {
        let mut value = entry(KuduScheduleFrequency::Weekly, 6);
        value.validate().unwrap();
        value.conditions = Some(KuduScheduleConditions {
            idle_minutes: Some(121),
            ..Default::default()
        });
        assert!(value.validate().unwrap_err().contains("空闲时间"));
        value.conditions = Some(KuduScheduleConditions {
            window_start: Some(100),
            ..Default::default()
        });
        assert!(value.validate().unwrap_err().contains("同时设置"));
        value.conditions = None;
        value.cleaner_subcategories = Some(BTreeMap::from([(
            KuduScheduleTaskType::CleanerRecycleBin,
            vec!["Files".to_owned()],
        )]));
        assert!(value.validate().unwrap_err().contains("不支持"));
    }

    #[test]
    fn validates_maximum_schedule_count_and_calendar_ranges() {
        let entries = (0..=MAX_KUDU_SCHEDULES)
            .map(|index| {
                let mut value = entry(KuduScheduleFrequency::Daily, 0);
                value.id = index.to_string();
                value
            })
            .collect::<Vec<_>>();
        assert!(validate_schedule_list(&entries)
            .unwrap_err()
            .contains("10 个"));
        let mut monthly = entry(KuduScheduleFrequency::Monthly, 0);
        assert!(monthly.validate().is_err());
        monthly.day = 31;
        monthly.validate().unwrap();
        monthly.hour = 24;
        assert!(monthly.validate().is_err());
    }

    #[test]
    fn calculates_daily_weekly_and_monthly_occurrences_in_local_calendar_time() {
        let now = KuduLocalDateTime {
            year: 2026,
            month: 10,
            day: 23,
            hour: 9,
            minute: 30,
        };
        let daily = entry(KuduScheduleFrequency::Daily, 0);
        assert_eq!(
            next_schedule_occurrence(&daily, now).unwrap(),
            KuduLocalDateTime {
                year: 2026,
                month: 10,
                day: 24,
                hour: 9,
                minute: 30
            }
        );
        let monday = entry(KuduScheduleFrequency::Weekly, 1);
        assert_eq!(
            next_schedule_occurrence(&monday, now).unwrap(),
            KuduLocalDateTime {
                year: 2026,
                month: 10,
                day: 26,
                hour: 9,
                minute: 30
            }
        );
        let month_end = entry(KuduScheduleFrequency::Monthly, 31);
        assert_eq!(
            next_schedule_occurrence(
                &month_end,
                KuduLocalDateTime {
                    year: 2026,
                    month: 2,
                    day: 28,
                    hour: 10,
                    minute: 0
                }
            )
            .unwrap(),
            KuduLocalDateTime {
                year: 2026,
                month: 3,
                day: 31,
                hour: 9,
                minute: 30
            }
        );
        assert_eq!(
            previous_schedule_occurrence(
                &month_end,
                KuduLocalDateTime {
                    year: 2024,
                    month: 3,
                    day: 1,
                    hour: 8,
                    minute: 0
                }
            )
            .unwrap(),
            KuduLocalDateTime {
                year: 2024,
                month: 2,
                day: 29,
                hour: 9,
                minute: 30
            }
        );
    }

    #[test]
    fn missed_occurrences_follow_skip_once_and_waiting_lock_semantics() {
        let now = KuduLocalDateTime {
            year: 2026,
            month: 10,
            day: 23,
            hour: 12,
            minute: 0,
        };
        let mut daily = entry(KuduScheduleFrequency::Daily, 0);
        assert_eq!(
            due_schedule_occurrence(&daily, now, None, None, false),
            None
        );
        daily.missed_run = Some(KuduScheduleMissedRunPolicy::Once);
        assert_eq!(
            due_schedule_occurrence(&daily, now, None, None, false),
            Some(KuduLocalDateTime {
                year: 2026,
                month: 10,
                day: 23,
                hour: 9,
                minute: 30
            })
        );
        daily.missed_run = Some(KuduScheduleMissedRunPolicy::Skip);
        assert!(due_schedule_occurrence(&daily, now, None, None, true).is_some());
        assert_eq!(
            due_schedule_occurrence(
                &daily,
                now,
                None,
                Some(KuduLocalDateTime {
                    year: 2026,
                    month: 10,
                    day: 23,
                    hour: 9,
                    minute: 30
                }),
                true
            ),
            None
        );
    }

    #[test]
    fn evaluates_conditions_in_upstream_order_and_handles_unknown_inputs() {
        let conditions = KuduScheduleConditions {
            pause_for_game_mode: Some(true),
            ac_only: Some(true),
            idle_minutes: Some(5),
            window_start: Some(480),
            window_end: Some(1020),
            free_below_percent: Some(15),
        };
        assert_eq!(
            schedule_waiting_reason(
                &conditions,
                KuduScheduleEnvironment {
                    idle_seconds: Some(500),
                    on_battery: Some(false),
                    game_mode: Some(true),
                    free_percent: Some(5)
                },
                600
            ),
            Some(KuduScheduleWaitingReason::GameMode)
        );
        assert_eq!(
            schedule_waiting_reason(
                &conditions,
                KuduScheduleEnvironment {
                    idle_seconds: Some(500),
                    on_battery: Some(true),
                    game_mode: Some(false),
                    free_percent: Some(5)
                },
                600
            ),
            Some(KuduScheduleWaitingReason::Power)
        );
        assert_eq!(
            schedule_waiting_reason(
                &conditions,
                KuduScheduleEnvironment {
                    idle_seconds: None,
                    on_battery: Some(false),
                    game_mode: Some(false),
                    free_percent: Some(5)
                },
                600
            ),
            Some(KuduScheduleWaitingReason::Unknown)
        );
        assert_eq!(
            schedule_waiting_reason(
                &conditions,
                KuduScheduleEnvironment {
                    idle_seconds: Some(500),
                    on_battery: Some(false),
                    game_mode: Some(false),
                    free_percent: Some(20)
                },
                1200
            ),
            Some(KuduScheduleWaitingReason::Window)
        );
    }

    #[test]
    fn timestamp_parser_accepts_iso_offsets_and_rejects_invalid_calendar_values() {
        assert_eq!(
            parse_rfc3339_epoch_millis("2026-01-01T00:00:00.007Z"),
            Some(1_767_225_600_007)
        );
        assert_eq!(
            parse_rfc3339_epoch_millis("2026-01-01T08:00:00+08:00"),
            Some(1_767_225_600_000)
        );
        assert!(parse_rfc3339_epoch_millis("2026-02-30T00:00:00.000Z").is_none());
        assert!(parse_rfc3339_epoch_millis("2026-01-01 00:00:00Z").is_none());
    }
}
