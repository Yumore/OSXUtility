use crate::error::AppError;
use std::path::Path;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YaraScanRequest {
    pub custom_path: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YaraFinding {
    pub path: String,
    pub rule: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YaraScanResult {
    pub status: YaraScanStatus,
    pub target_path: String,
    pub engine_version: String,
    pub rule_commit: String,
    pub match_count: usize,
    pub findings: Vec<YaraFinding>,
    pub exit_code: Option<i32>,
    pub elapsed_milliseconds: u128,
    pub output: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum YaraScanStatus {
    Success,
    Partial,
    Failure,
    Cancelled,
}

impl YaraScanStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Failure => "Failure",
            Self::Cancelled => "Cancelled",
        }
    }
}

pub trait YaraScanner: Send + Sync {
    fn scan(&self, request: &YaraScanRequest) -> Result<YaraScanResult, AppError>;
    fn ensure_local_scan_ready(&self) -> Result<(), AppError>;
    fn cancel_scan(&self) -> Result<(), AppError>;
}

pub fn validate_custom_path(path: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(path) = path.filter(|path| !path.trim().is_empty()) else {
        return Ok(None);
    };
    let expanded = crate::path_expansion::expand_windows_environment_variables(path);
    let canonical = Path::new(&expanded)
        .canonicalize()
        .map_err(|error| AppError::new(format!("解析 YARA-X 扫描路径失败：{error}")))?;
    Ok(Some(canonical.to_string_lossy().into_owned()))
}

pub fn parse_ndjson(output: &str) -> Vec<YaraFinding> {
    let mut findings = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(record) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(path) = record.get("path").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(rules) = record.get("rules").and_then(serde_json::Value::as_array) else {
            continue;
        };
        for rule in rules {
            let identifier = rule
                .get("identifier")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .or_else(|| rule.get("name").and_then(serde_json::Value::as_str));
            let Some(identifier) = identifier else {
                continue;
            };
            let description = rule
                .get("meta")
                .and_then(|meta| meta.get("description"))
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            findings.push(YaraFinding {
                path: path.to_owned(),
                rule: identifier.to_owned(),
                description,
            });
        }
    }
    findings
}

pub fn scan_status(
    exit_code: Option<i32>,
    finding_count: usize,
    cancelled: bool,
    timed_out: bool,
) -> YaraScanStatus {
    if cancelled {
        YaraScanStatus::Cancelled
    } else if exit_code == Some(0) {
        if finding_count == 0 {
            YaraScanStatus::Success
        } else {
            YaraScanStatus::Partial
        }
    } else if timed_out || finding_count > 0 {
        YaraScanStatus::Partial
    } else {
        YaraScanStatus::Failure
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_ndjson, scan_status, YaraScanStatus};

    #[test]
    fn parses_yarax_ndjson_matches_and_ignores_non_records() {
        let findings = parse_ndjson(concat!(
            "not json\n",
            r#"{"path":"C:\\sample.exe","rules":[{"identifier":"Test.Rule","meta":{"description":"sample"}},{"name":"Fallback.Rule"}]}"#,
            "\n"
        ));
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].path, r"C:\sample.exe");
        assert_eq!(findings[0].rule, "Test.Rule");
        assert_eq!(findings[0].description.as_deref(), Some("sample"));
        assert_eq!(findings[1].rule, "Fallback.Rule");
    }

    #[test]
    fn distinguishes_clean_findings_failures_timeouts_and_cancellation() {
        assert_eq!(
            scan_status(Some(0), 0, false, false),
            YaraScanStatus::Success
        );
        assert_eq!(
            scan_status(Some(0), 1, false, false),
            YaraScanStatus::Partial
        );
        assert_eq!(
            scan_status(Some(2), 0, false, false),
            YaraScanStatus::Failure
        );
        assert_eq!(
            scan_status(Some(2), 1, false, false),
            YaraScanStatus::Partial
        );
        assert_eq!(scan_status(None, 0, false, true), YaraScanStatus::Partial);
        assert_eq!(scan_status(None, 0, true, false), YaraScanStatus::Cancelled);
    }
}
