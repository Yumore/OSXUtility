use crate::error::AppError;
use crate::scheduled_cleanup_preset::ScheduledCleanupTaskPreset;
use std::path::PathBuf;

pub trait ScheduledCleanupTaskProvider: Send + Sync {
    fn create(&self, task: &ScheduledCleanupTask) -> Result<(), AppError>;
    fn convert_legacy(&self, task: &ScheduledCleanupTask) -> Result<(), AppError>;
    fn delete(&self, name: &str) -> Result<(), AppError>;
    fn run(&self, name: &str) -> Result<(), AppError>;
    fn list(&self) -> Result<Vec<ScheduledCleanupTaskInfo>, AppError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledCleanupTaskInfo {
    pub name: String,
    pub state: String,
    pub next_run: String,
    pub last_run: String,
    pub last_result: String,
    pub schedule: String,
    pub command: String,
    pub preset: Option<ScheduledCleanupTaskPreset>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledCleanupLogInfo {
    pub filename: String,
    pub size_bytes: u64,
    pub source: ScheduledCleanupLogSource,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ScheduledCleanupLogSource {
    Current,
    LegacyConfig { directory: PathBuf },
}

impl ScheduledCleanupTaskInfo {
    pub fn has_not_run(&self) -> bool {
        let value = self.last_result.trim();
        let code = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .or_else(|| value.parse::<u32>().ok());
        code == Some(0x0004_1303)
    }

    pub fn last_run_text(&self) -> &str {
        if self.has_not_run() {
            "尚未运行"
        } else if self.last_run.trim().is_empty() {
            "未知"
        } else {
            &self.last_run
        }
    }
}

pub const SCHEDULED_CLEANUP_TASK_PREFIX: &str = "C盘强力清理工具 - ";
pub const DEFAULT_SCHEDULED_CLEANUP_TASK_NAME: &str = "自动常规清理";
pub const SCHEDULED_CLEANUP_TASK_CONFIRMATION: &str = "SCHEDULED-CLEANUP-TASK";
pub const SCHEDULED_CLEANUP_CONVERT_CONFIRMATION: &str = "SCHEDULED-CLEANUP-CONVERT";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScheduledCleanupWeekday {
    Sunday,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
}

impl ScheduledCleanupWeekday {
    pub fn schtasks_code(self) -> &'static str {
        match self {
            Self::Sunday => "SUN",
            Self::Monday => "MON",
            Self::Tuesday => "TUE",
            Self::Wednesday => "WED",
            Self::Thursday => "THU",
            Self::Friday => "FRI",
            Self::Saturday => "SAT",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScheduledCleanupSchedule {
    Daily {
        interval: u16,
        time: String,
    },
    Weekly {
        interval: u16,
        weekday: ScheduledCleanupWeekday,
        time: String,
    },
    Hourly {
        interval: u16,
        start_time: String,
    },
    Minute {
        interval: u16,
        start_time: String,
    },
    Logon,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledCleanupTask {
    pub name: String,
    pub schedule: ScheduledCleanupSchedule,
    pub features: std::collections::BTreeSet<&'static str>,
    pub deletion_mode: ScheduledCleanupDeletionMode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScheduledCleanupDeletionMode {
    /// Retains the behavior of existing Rust tasks created before mode flags
    /// were added: regular files/shortcuts enter the managed quarantine.
    RustQuarantine,
    /// Mirrors the legacy C Cleaner Plus default checkbox.
    PermanentDelete,
    RecycleBin,
}

impl ScheduledCleanupSchedule {
    pub fn schtasks_arguments(&self) -> Result<Vec<String>, AppError> {
        match self {
            Self::Daily { interval, time } => {
                validate_interval(*interval, 365)?;
                let time = normalize_time(time)?;
                Ok(vec![
                    "/SC".to_owned(),
                    "DAILY".to_owned(),
                    "/MO".to_owned(),
                    interval.to_string(),
                    "/ST".to_owned(),
                    time,
                ])
            }
            Self::Weekly {
                interval,
                weekday,
                time,
            } => {
                validate_interval(*interval, 52)?;
                let time = normalize_time(time)?;
                Ok(vec![
                    "/SC".to_owned(),
                    "WEEKLY".to_owned(),
                    "/MO".to_owned(),
                    interval.to_string(),
                    "/D".to_owned(),
                    weekday.schtasks_code().to_owned(),
                    "/ST".to_owned(),
                    time,
                ])
            }
            Self::Hourly {
                interval,
                start_time,
            } => {
                validate_interval(*interval, 23)?;
                let start_time = normalize_time(start_time)?;
                Ok(vec![
                    "/SC".to_owned(),
                    "HOURLY".to_owned(),
                    "/MO".to_owned(),
                    interval.to_string(),
                    "/ST".to_owned(),
                    start_time,
                ])
            }
            Self::Minute {
                interval,
                start_time,
            } => {
                validate_interval(*interval, 1439)?;
                let start_time = normalize_time(start_time)?;
                Ok(vec![
                    "/SC".to_owned(),
                    "MINUTE".to_owned(),
                    "/MO".to_owned(),
                    interval.to_string(),
                    "/ST".to_owned(),
                    start_time,
                ])
            }
            Self::Logon => Ok(vec!["/SC".to_owned(), "ONLOGON".to_owned()]),
        }
    }
}

pub fn normalize_scheduled_cleanup_task_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    let name = if name.is_empty() {
        DEFAULT_SCHEDULED_CLEANUP_TASK_NAME
    } else {
        name
    };
    if name.chars().any(char::is_control) || name.contains('/') || name.contains('\\') {
        return Err(AppError::new("定时清理任务名包含不支持的字符。"));
    }
    let full_name = if name
        .get(..SCHEDULED_CLEANUP_TASK_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(SCHEDULED_CLEANUP_TASK_PREFIX))
    {
        name.to_owned()
    } else {
        format!("{SCHEDULED_CLEANUP_TASK_PREFIX}{name}")
    };
    if full_name.chars().count() > 256 {
        return Err(AppError::new("定时清理任务名不能超过 256 个字符。"));
    }
    Ok(full_name)
}

fn validate_interval(interval: u16, maximum: u16) -> Result<(), AppError> {
    if !(1..=maximum).contains(&interval) {
        return Err(AppError::new(format!(
            "定时清理间隔必须在 1 到 {maximum} 之间。"
        )));
    }
    Ok(())
}

fn normalize_time(value: &str) -> Result<String, AppError> {
    let mut parts = value.trim().split(':');
    let hour_text = parts
        .next()
        .filter(|part| {
            (1..=2).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
        })
        .ok_or_else(|| AppError::new("定时清理触发时间必须使用 HH:MM。"))?;
    let minute_text = parts
        .next()
        .filter(|part| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(|| AppError::new("定时清理触发时间必须使用 HH:MM。"))?;
    let hour = hour_text
        .parse::<u8>()
        .map_err(|_| AppError::new("定时清理触发时间必须使用 HH:MM。"))?;
    let minute = minute_text
        .parse::<u8>()
        .map_err(|_| AppError::new("定时清理触发时间必须使用 HH:MM。"))?;
    if parts.next().is_some() || hour > 23 || minute > 59 {
        return Err(AppError::new("定时清理触发时间必须是有效的 HH:MM。"));
    }
    Ok(format!("{hour:02}:{minute:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_legacy_names_and_rejects_scheduler_path_injection() {
        assert_eq!(
            normalize_scheduled_cleanup_task_name("nightly").unwrap(),
            "C盘强力清理工具 - nightly"
        );
        assert_eq!(
            normalize_scheduled_cleanup_task_name("").unwrap(),
            "C盘强力清理工具 - 自动常规清理"
        );
        assert!(normalize_scheduled_cleanup_task_name("folder\\task").is_err());
        assert!(normalize_scheduled_cleanup_task_name("line\nbreak").is_err());
    }

    #[test]
    fn maps_supported_legacy_schedule_triggers_to_scheduler_arguments() {
        assert_eq!(
            ScheduledCleanupSchedule::Daily {
                interval: 2,
                time: "8:05".to_owned()
            }
            .schtasks_arguments()
            .unwrap(),
            ["/SC", "DAILY", "/MO", "2", "/ST", "08:05"]
        );
        assert_eq!(
            ScheduledCleanupSchedule::Weekly {
                interval: 1,
                weekday: ScheduledCleanupWeekday::Wednesday,
                time: "23:59".to_owned()
            }
            .schtasks_arguments()
            .unwrap(),
            ["/SC", "WEEKLY", "/MO", "1", "/D", "WED", "/ST", "23:59"]
        );
        assert_eq!(
            ScheduledCleanupSchedule::Logon
                .schtasks_arguments()
                .unwrap(),
            ["/SC", "ONLOGON"]
        );
    }

    #[test]
    fn rejects_invalid_intervals_and_trigger_times() {
        assert!(ScheduledCleanupSchedule::Daily {
            interval: 0,
            time: "08:00".to_owned()
        }
        .schtasks_arguments()
        .is_err());
        assert!(ScheduledCleanupSchedule::Minute {
            interval: 1440,
            start_time: "08:00".to_owned()
        }
        .schtasks_arguments()
        .is_err());
        assert!(ScheduledCleanupSchedule::Hourly {
            interval: 1,
            start_time: "24:00".to_owned()
        }
        .schtasks_arguments()
        .is_err());
        assert!(ScheduledCleanupSchedule::Daily {
            interval: 1,
            time: "8:5".to_owned()
        }
        .schtasks_arguments()
        .is_err());
    }

    #[test]
    fn recognizes_legacy_scheduler_not_run_result_codes() {
        let hex = ScheduledCleanupTaskInfo {
            name: "task".to_owned(),
            state: "Ready".to_owned(),
            next_run: String::new(),
            last_run: "Never".to_owned(),
            last_result: "0x41303".to_owned(),
            schedule: "Daily".to_owned(),
            command: String::new(),
            preset: None,
        };
        assert!(hex.has_not_run());
        assert_eq!(hex.last_run_text(), "尚未运行");
        let decimal = ScheduledCleanupTaskInfo {
            last_result: "267011".to_owned(),
            ..hex
        };
        assert!(decimal.has_not_run());
    }
}
