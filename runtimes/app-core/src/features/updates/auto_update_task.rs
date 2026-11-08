use std::path::Path;

use crate::error::AppError;

pub const AUTO_UPDATE_TASK_NAME: &str = "AntiDefenderAutoUpdate";
pub const LEGACY_AUTO_UPDATE_TASK_NAME: &str = "DefenderMaintenanceAutoUpdate";

pub fn task_definition_xml(executable: &Path, local_date: &str) -> Result<String, AppError> {
    validate_local_date(local_date)?;
    let executable = executable
        .to_str()
        .ok_or_else(|| AppError::new("程序路径无法转换为 UTF-8，不能注册计划任务。"))?;
    let working_directory = executable
        .rsplit_once(['\\', '/'])
        .map(|(parent, _)| parent)
        .filter(|parent| !parent.is_empty())
        .ok_or_else(|| AppError::new("无法确定程序工作目录。"))?;
    let command = xml_escape(executable);
    let working_directory = xml_escape(working_directory);

    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n  <RegistrationInfo><Author>AntiDefender</Author></RegistrationInfo>\n  <Triggers><CalendarTrigger><StartBoundary>{local_date}T03:00:00</StartBoundary><Enabled>true</Enabled><ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay></CalendarTrigger></Triggers>\n  <Principals><Principal id=\"Author\"><UserId>S-1-5-18</UserId><LogonType>ServiceAccount</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>\n  <Settings><StartWhenAvailable>true</StartWhenAvailable><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries></Settings>\n  <Actions Context=\"Author\"><Exec><Command>{command}</Command><Arguments>-Mode UpdateDefinitions</Arguments><WorkingDirectory>{working_directory}</WorkingDirectory></Exec></Actions>\n</Task>\n"
    ))
}

fn validate_local_date(value: &str) -> Result<(), AppError> {
    let parts: Vec<_> = value.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return Err(AppError::new(
            "计划任务日期必须使用有效的 YYYY-MM-DD 日期。",
        ));
    }
    let year = parts[0]
        .parse::<u16>()
        .map_err(|_| AppError::new("计划任务年份无效。"))?;
    let month = parts[1]
        .parse::<u8>()
        .map_err(|_| AppError::new("计划任务月份无效。"))?;
    let day = parts[2]
        .parse::<u8>()
        .map_err(|_| AppError::new("计划任务日期无效。"))?;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return Err(AppError::new("计划任务月份必须在 01 到 12 之间。")),
    };
    if year == 0 || day == 0 || day > days_in_month {
        return Err(AppError::new("计划任务日期超出日历范围。"));
    }
    Ok(())
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_definition_runs_daily_as_system_at_three() {
        let xml = task_definition_xml(
            Path::new(r"C:\Program Files\AntiDefender\AntiDefender.exe"),
            "2026-10-22",
        )
        .unwrap();

        assert!(xml.contains("<StartBoundary>2026-10-22T03:00:00</StartBoundary>"));
        assert!(xml.contains("<UserId>S-1-5-18</UserId>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<Arguments>-Mode UpdateDefinitions</Arguments>"));
        assert!(xml.contains("<StartWhenAvailable>true</StartWhenAvailable>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
    }

    #[test]
    fn task_definition_escapes_paths_and_rejects_invalid_dates() {
        let xml = task_definition_xml(
            Path::new(r"C:\Tools & Utilities\AntiDefender.exe"),
            "2026-10-22",
        )
        .unwrap();

        assert!(xml.contains("C:\\Tools &amp; Utilities\\AntiDefender.exe"));
        assert!(task_definition_xml(Path::new(r"C:\AntiDefender.exe"), "2026-2-2").is_err());
        assert!(task_definition_xml(Path::new(r"C:\AntiDefender.exe"), "2026-13-42").is_err());
        assert!(task_definition_xml(Path::new(r"C:\AntiDefender.exe"), "2025-02-29").is_err());
        assert!(task_definition_xml(Path::new(r"C:\AntiDefender.exe"), "2024-02-29").is_ok());
    }
}
