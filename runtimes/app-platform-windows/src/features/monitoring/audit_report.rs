use app_core::audit_report::{AuditReportPaths, AuditReportWriter};
use app_core::error::AppError;
use app_core::system_audit::SystemAuditResult;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsAuditReportWriter;

impl AuditReportWriter for WindowsAuditReportWriter {
    fn write(&self, audit: &SystemAuditResult) -> Result<AuditReportPaths, AppError> {
        let report_root = locate_tool_root()?.join("reports");
        let run_id = format!(
            "{}-{}",
            app_core::operation_id::OperationId::new(),
            std::process::id()
        );
        let timestamp = format_timestamp(audit.started_at_unix_millis);
        let date_folder = timestamp.get(..10).unwrap_or("19700101").replace('-', "");
        let report_directory = report_root.join(date_folder);
        let application_directory = report_root.join(run_id.get(..8).unwrap_or("unknown"));
        std::fs::create_dir_all(&report_directory)
            .map_err(|error| AppError::new(format!("创建运行报告目录失败：{error}")))?;
        std::fs::create_dir_all(&application_directory)
            .map_err(|error| AppError::new(format!("创建应用报告目录失败：{error}")))?;

        let json_path = report_directory.join(format!("Run{run_id}Audit.json"));
        let markdown_path = report_directory.join(format!("Run{run_id}Audit.md"));
        let applications_csv_path = application_directory.join(format!("Applications{run_id}.csv"));
        write_applications_csv(&applications_csv_path, audit)?;
        let mut report = build_report(audit, &run_id, &applications_csv_path);
        redact_report_strings(&mut report);
        let json_text = serde_json::to_string_pretty(&report)
            .map_err(|error| AppError::new(format!("序列化 JSON 报告失败：{error}")))?;
        std::fs::write(&json_path, json_text)
            .map_err(|error| AppError::new(format!("写入 JSON 报告失败：{error}")))?;
        let markdown = build_markdown(audit, &run_id, &json_path, &applications_csv_path, &report);
        std::fs::write(&markdown_path, markdown)
            .map_err(|error| AppError::new(format!("写入 Markdown 报告失败：{error}")))?;
        Ok(AuditReportPaths {
            json_path: json_path.to_string_lossy().into_owned(),
            markdown_path: markdown_path.to_string_lossy().into_owned(),
            applications_csv_path: applications_csv_path.to_string_lossy().into_owned(),
        })
    }
}

pub(crate) fn locate_tool_root() -> Result<PathBuf, AppError> {
    if let Ok(executable) = std::env::current_exe() {
        if let Some(root) = executable
            .parent()
            .into_iter()
            .flat_map(Path::ancestors)
            .find(|ancestor| ancestor.join("configs").is_dir() || ancestor.join("config").is_dir())
        {
            return Ok(root.to_path_buf());
        }
    }
    std::env::current_dir().map_err(|error| AppError::new(format!("读取当前工作目录失败：{error}")))
}

fn build_report(audit: &SystemAuditResult, run_id: &str, csv_path: &Path) -> Value {
    let applications = audit
        .installed_applications
        .applications
        .iter()
        .map(|application| {
            json!({
                "Name": application.name,
                "Publisher": application.publisher,
                "Version": application.version,
                "InstallLocation": redact_path(&application.install_location),
                "Classification": application.classification.as_str(),
                "Acknowledged": application.acknowledged,
            })
        })
        .collect::<Vec<_>>();
    let portable_candidates = audit
        .installed_applications
        .portable_candidates
        .iter()
        .map(|candidate| {
            json!({
                "Name": candidate.name,
                "SourcePath": redact_path(&candidate.source_path),
                "TargetPath": redact_path(&candidate.target_path),
                "Status": if candidate.eligible { "Eligible" } else { "Excluded" },
                "Reason": redact_path(&candidate.reason),
                "ByteCount": candidate.byte_count,
            })
        })
        .collect::<Vec<_>>();
    let migration_preflight = audit
        .migration_preflight
        .iter()
        .map(|candidate| {
            json!({
                "Name": candidate.name,
                "SourcePath": redact_path(&candidate.source_path),
                "TargetPath": redact_path(&candidate.target_path),
                "CandidateStatus": candidate.candidate_status,
                "ByteCount": candidate.byte_count,
                "AvailableBytes": candidate.available_bytes,
                "RequiredBytes": candidate.required_bytes,
                "SpaceStatus": candidate.space_status.as_str(),
                "Reason": redact_path(&candidate.reason),
            })
        })
        .collect::<Vec<_>>();
    let cleanup_candidates = audit
        .cleanup_audit
        .candidates
        .iter()
        .map(|candidate| {
            json!({
                "Category": candidate.category,
                "RootPath": redact_path(&candidate.root_path),
                "Path": redact_path(&candidate.path),
                "RelativePath": redact_path(&candidate.relative_path),
                "Length": candidate.byte_count,
                "LastWriteTimeUnixSeconds": candidate.last_modified_unix_seconds,
            })
        })
        .collect::<Vec<_>>();
    let cleanup_summary = app_core::cleanup_audit::summarize_candidates(&audit.cleanup_audit.candidates)
        .into_iter()
        .map(|summary| json!({"Category": summary.category, "FileCount": summary.file_count, "ByteCount": summary.byte_count}))
        .collect::<Vec<_>>();
    let defender = match &audit.defender {
        app_core::defender_status::DefenderStatus::Available(state) => json!({
            "Status": "Available", "ServiceEnabled": state.service_enabled,
            "AntivirusEnabled": state.antivirus_enabled,
            "RealTimeProtectionEnabled": state.real_time_protection_enabled,
            "QuickScanAgeDays": state.quick_scan_age_days,
            "FullScanAgeDays": state.full_scan_age_days,
            "SignatureVersion": state.signature_version,
        }),
        app_core::defender_status::DefenderStatus::Unavailable { reason } => {
            json!({"Status":"Unavailable","Reason":reason})
        }
    };
    let operating_system = match &audit.windows_version {
        app_core::windows_version::WindowsVersionStatus::Available(version) => json!({
            "ProductName": version.product_name, "VersionLabel": version.version_label,
            "DisplayVersion": version.display_version, "ReleaseId": version.release_id,
            "BuildNumber": version.build_number, "Ubr": version.update_build_revision,
            "IsServer": version.is_server, "IsWindows10OrLater": version.is_windows_10_or_later,
            "IsWindows11OrLater": version.is_windows_11_or_later,
        }),
        app_core::windows_version::WindowsVersionStatus::Unavailable { reason } => {
            json!({"Status":"Unavailable","Reason":reason})
        }
    };
    let metrics = &audit.metrics;
    let scan_errors = audit
        .cleanup_audit
        .scan_errors
        .iter()
        .map(|error| redact_path(error))
        .collect::<Vec<_>>();
    json!({
        "RunId": run_id,
        "Mode": "Audit",
        "Status": "Partial",
        "StartedAt": format_timestamp(audit.started_at_unix_millis),
        "FinishedAt": format_timestamp(audit.finished_at_unix_millis),
        "Results": [{
            "Component": "Audit", "Status": "Partial",
            "Message": "Audit completed without moving or deleting files.",
            "Data": {
                "SystemDrive": {"Root":metrics.system_drive.root,"TotalBytes":metrics.system_drive.total_bytes,"AvailableBytes":metrics.system_drive.available_bytes},
                "DestinationDrive": metrics.destination_drive.as_ref().map(|drive| json!({"Root":drive.root,"TotalBytes":drive.total_bytes,"AvailableBytes":drive.available_bytes})),
                "Architecture": metrics.architecture, "LogicalProcessors": metrics.logical_processors,
                "TotalMemoryBytes": metrics.total_memory_bytes, "AvailableMemoryBytes": metrics.available_memory_bytes,
                "Elevated": audit.platform.elevated, "DefenderState": defender,
                "OperatingSystem": operating_system,
                "MigrationAudit": {
                    "Applications":applications,"PortableCandidates":portable_candidates,
                    "ManualReinstallRequiredCount":audit.installed_applications.manual_reinstall_required_count,
                    "UnacknowledgedInstalledCount":audit.installed_applications.unacknowledged_installed_count,
                    "PendingPortableCandidatesCount":audit.installed_applications.pending_portable_candidates_count,
                    "ReadyForCleanup":audit.installed_applications.ready_for_cleanup,
                    "ConfigurationError":audit.installed_applications.configuration_error.as_deref().map(redact_path),
                },
                "MigrationPreflight": migration_preflight,
                "CleanupReadiness": {
                    "Ready": audit.installed_applications.ready_for_cleanup,
                    "PendingPortableCandidates":audit.installed_applications.pending_portable_candidates_count,
                    "UnacknowledgedInstalledApps":audit.installed_applications.unacknowledged_installed_count,
                },
                "CleanupPreview": {"Summary":cleanup_summary,"Candidates":cleanup_candidates,"ScanErrors":scan_errors,"ConfigurationError":audit.cleanup_audit.configuration_error.as_deref().map(redact_path)},
                "ApplicationsCsv":redact_path(&csv_path.to_string_lossy()),
            }
        }]
    })
}

fn redact_report_strings(value: &mut Value) {
    match value {
        Value::String(text) => *text = redact_path(text),
        Value::Array(items) => {
            for item in items {
                redact_report_strings(item);
            }
        }
        Value::Object(fields) => {
            for field in fields.values_mut() {
                redact_report_strings(field);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn write_applications_csv(path: &Path, audit: &SystemAuditResult) -> Result<(), AppError> {
    let mut content = String::from(
        "\u{feff}Name,Publisher,Version,InstallLocation,Classification,Acknowledged\r\n",
    );
    for application in &audit.installed_applications.applications {
        let row = [
            application.name.as_str(),
            application.publisher.as_str(),
            application.version.as_str(),
            &redact_path(&application.install_location),
            application.classification.as_str(),
            if application.acknowledged {
                "True"
            } else {
                "False"
            },
        ];
        content.push_str(&row.map(csv_field).join(","));
        content.push_str("\r\n");
    }
    std::fs::write(path, content)
        .map_err(|error| AppError::new(format!("写入应用清单 CSV 失败：{error}")))
}

fn csv_field(field: &str) -> String {
    format!("\"{}\"", field.replace('"', "\"\""))
}

fn redact_path(path: &str) -> String {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let redacted = redact_path_with_profile(path, &profile);
        if redacted != path {
            return redacted;
        }
    }
    redact_any_user_profile_path(path)
}

fn redact_path_with_profile(path: &str, profile: &str) -> String {
    let Some(prefix) = path.get(..profile.len()) else {
        return path.to_owned();
    };
    if prefix.eq_ignore_ascii_case(profile) {
        format!("<USERPROFILE>{}", &path[profile.len()..])
    } else {
        path.to_owned()
    }
}

fn redact_any_user_profile_path(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if !lower
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        || !lower
            .as_bytes()
            .get(1)
            .is_some_and(|character| *character == b':')
        || !lower[2..].starts_with("\\users\\")
    {
        return path.to_owned();
    }
    let Some(users_start) = lower.find("\\users\\") else {
        return path.to_owned();
    };
    let user_start = users_start + "\\users\\".len();
    let Some(user_end_offset) = lower[user_start..].find('\\') else {
        return "<USERPROFILE>".to_owned();
    };
    format!("<USERPROFILE>{}", &path[user_start + user_end_offset..])
}

pub(crate) fn format_timestamp(unix_millis: u128) -> String {
    let seconds = (unix_millis / 1000).min(u64::MAX as u128) as u64;
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        day_seconds / 3600,
        (day_seconds % 3600) / 60,
        day_seconds % 60,
        unix_millis % 1000
    )
}

fn build_markdown(
    audit: &SystemAuditResult,
    run_id: &str,
    json: &Path,
    csv: &Path,
    report: &Value,
) -> String {
    let data_json = report
        .get("Results")
        .and_then(Value::as_array)
        .and_then(|results| results.first())
        .and_then(|result| result.get("Data"))
        .map(Value::to_string)
        .unwrap_or_else(|| "{}".to_owned())
        .replace('`', "\\`");
    format!(
        "# Defender maintenance report\n\n- Run ID: {run_id}\n- Mode: Audit\n- Status: Partial\n- Started: {}\n- Finished: {}\n\n## Audit\n\n- Status: Partial\n- Message: Audit completed without moving or deleting files.\n- JSON: {}\n- Applications CSV: {}\n- Summary: {}\n- Data: `{data_json}`\n",
        format_timestamp(audit.started_at_unix_millis),
        format_timestamp(audit.finished_at_unix_millis),
        redact_path(&json.to_string_lossy()),
        redact_path(&csv.to_string_lossy()),
        redact_path(&audit.summary),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        csv_field, format_timestamp, redact_any_user_profile_path, redact_path_with_profile,
    };

    #[test]
    fn formats_unix_epoch_as_utc_timestamp() {
        assert_eq!(format_timestamp(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn quotes_csv_fields_and_redacts_user_paths() {
        assert_eq!(csv_field("a,\"b\""), "\"a,\"\"b\"\"\"");
        assert_eq!(
            redact_path_with_profile("C:\\Users\\Alice\\AppData", "c:\\users\\alice"),
            "<USERPROFILE>\\AppData"
        );
        assert_eq!(
            redact_any_user_profile_path("C:\\Users\\Bob\\Documents"),
            "<USERPROFILE>\\Documents"
        );
    }
}
