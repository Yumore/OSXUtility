use app_core::kudu_history::{HistoryEntryType, KuduHistoryProvider, ScanHistoryEntry};
use app_platform_windows::WindowsKuduHistory;

const KUDU_CLI_HISTORY_MAX_ENTRIES: usize = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HistoryCliAction {
    Help,
    Version,
    List,
    Clear,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct HistoryCliCommand {
    action: HistoryCliAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        HistoryCliAction::Help => println!("Usage: kudu --cli history <list|clear>"),
        HistoryCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        HistoryCliAction::List => {
            let history = limit_history_entries(
                WindowsKuduHistory::default()
                    .load()
                    .map_err(|message| reported_error(args, 1, "operation_failed", &message))?,
            );
            write_history(args, &history, command.json, command.quiet)?;
        }
        HistoryCliAction::Clear => {
            WindowsKuduHistory::default()
                .clear_scan_history(true)
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            let result = if command.json {
                serde_json::json!({ "message": "History cleared" })
            } else {
                serde_json::Value::String("Scan history cleared.".to_owned())
            };
            write_value(&result, command.json, command.quiet);
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<HistoryCliCommand, String> {
    let mut json = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut positional = Vec::with_capacity(args.len());
    for argument in args {
        match argument.as_str() {
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--verbose" | "--include-cache-resets" | "--include-maintenance" | "--all" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 history 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        HistoryCliAction::Help
    } else if version {
        HistoryCliAction::Version
    } else {
        match positional.as_slice() {
            ["list"] => HistoryCliAction::List,
            ["clear"] => HistoryCliAction::Clear,
            _ => return Err("用法：kudu --cli history <list|clear>".to_owned()),
        }
    };
    Ok(HistoryCliCommand {
        action,
        json,
        quiet,
    })
}

fn write_history(
    args: &[String],
    history: &[ScanHistoryEntry],
    json_output: bool,
    quiet: bool,
) -> Result<(), (u8, String)> {
    if json_output {
        let output = serde_json::to_string_pretty(history).map_err(|error| {
            reported_error(
                args,
                1,
                "operation_failed",
                &format!("序列化 Kudu 扫描历史失败：{error}"),
            )
        })?;
        println!("{output}");
    } else if !quiet && history.is_empty() {
        println!("  No scan history.");
    } else if !quiet {
        for entry in history {
            println!(
                "  [{}] {} — {} items cleaned, {} saved",
                entry.timestamp,
                history_entry_type_name(entry.entry_type),
                entry.total_items_cleaned,
                format_bytes(entry.total_space_saved)
            );
        }
    }
    Ok(())
}

fn history_entry_type_name(entry_type: HistoryEntryType) -> &'static str {
    match entry_type {
        HistoryEntryType::Cleaner => "cleaner",
        HistoryEntryType::Registry => "registry",
        HistoryEntryType::Debloater => "debloater",
        HistoryEntryType::Network => "network",
        HistoryEntryType::Drivers => "drivers",
        HistoryEntryType::Malware => "malware",
        HistoryEntryType::Privacy => "privacy",
        HistoryEntryType::Startup => "startup",
        HistoryEntryType::Services => "services",
        HistoryEntryType::SoftwareUpdate => "software-update",
        HistoryEntryType::CveScan => "cve-scan",
    }
}

fn limit_history_entries(history: Vec<ScanHistoryEntry>) -> Vec<ScanHistoryEntry> {
    history
        .into_iter()
        .take(KUDU_CLI_HISTORY_MAX_ENTRIES)
        .collect()
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_owned();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let raw = bytes as f64;
    let unit_index = ((raw.ln() / 1024_f64.ln()).floor() as usize).min(UNITS.len() - 1);
    let value = raw / 1024_f64.powi(unit_index as i32);
    format!("{value:.2} {}", UNITS[unit_index])
}

fn write_value(value: &serde_json::Value, json_output: bool, quiet: bool) {
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_owned())
        );
    } else if !quiet {
        match value {
            serde_json::Value::String(value) => println!("{value}"),
            serde_json::Value::Object(fields) => {
                for (name, value) in fields {
                    println!("  {name}: {}", display_json_value(value));
                }
            }
            other => println!("{other}"),
        }
    }
}

fn display_json_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(value) => value.clone(),
        other => other.to_string(),
    }
}

fn report_error<T>(
    args: &[String],
    code: u8,
    kind: &str,
    message: &str,
) -> Result<T, (u8, String)> {
    Err(reported_error(args, code, kind, message))
}

fn reported_error(args: &[String], code: u8, kind: &str, message: &str) -> (u8, String) {
    if args.iter().any(|argument| argument == "--json") {
        println!(
            "{}",
            serde_json::json!({ "error": kind, "message": message })
        );
        (code, String::new())
    } else {
        (code, message.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::kudu_history::HistoryCategory;

    #[test]
    fn parses_history_commands_and_global_options() {
        assert_eq!(
            parse_command(&["--json".to_owned(), "list".to_owned()]).unwrap(),
            HistoryCliCommand {
                action: HistoryCliAction::List,
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&["clear".to_owned(), "--all".to_owned(), "-q".to_owned()]).unwrap(),
            HistoryCliCommand {
                action: HistoryCliAction::Clear,
                json: false,
                quiet: true,
            }
        );
        assert!(parse_command(&["unknown".to_owned()]).is_err());
        assert!(parse_command(&["list".to_owned(), "extra".to_owned()]).is_err());
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            HistoryCliAction::Help
        );
    }

    #[test]
    fn history_json_keeps_legacy_camel_case_fields() {
        let entry = ScanHistoryEntry {
            id: "run-1".to_owned(),
            entry_type: HistoryEntryType::Cleaner,
            timestamp: "2026-10-23T00:00:00Z".to_owned(),
            duration: 1,
            total_items_found: 2,
            total_items_cleaned: 1,
            total_items_skipped: 0,
            total_space_saved: 1024,
            categories: vec![HistoryCategory {
                name: "Temp".to_owned(),
                category_type: Some("temp".to_owned()),
                items_found: 2,
                items_cleaned: 1,
                space_saved: 1024,
            }],
            error_count: 0,
            scheduled: Some(false),
            schedule_name: None,
            cleaned_from: None,
            cleaned_to: None,
        };
        let value = serde_json::to_value(entry).unwrap();
        assert_eq!(value["type"], "cleaner");
        assert_eq!(value["totalItemsCleaned"], 1);
        assert_eq!(value["categories"][0]["type"], "temp");
        assert!(value.get("total_items_cleaned").is_none());
    }

    #[test]
    fn formats_history_size_in_binary_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
    }

    #[test]
    fn limits_cli_history_to_the_legacy_store_capacity() {
        let history = (0..=KUDU_CLI_HISTORY_MAX_ENTRIES)
            .map(|index| ScanHistoryEntry {
                id: index.to_string(),
                entry_type: HistoryEntryType::Cleaner,
                timestamp: String::new(),
                duration: 0,
                total_items_found: 0,
                total_items_cleaned: 0,
                total_items_skipped: 0,
                total_space_saved: 0,
                categories: Vec::new(),
                error_count: 0,
                scheduled: None,
                schedule_name: None,
                cleaned_from: None,
                cleaned_to: None,
            })
            .collect::<Vec<_>>();
        let limited = limit_history_entries(history);
        assert_eq!(limited.len(), KUDU_CLI_HISTORY_MAX_ENTRIES);
        assert_eq!(limited.first().unwrap().id, "0");
        assert_eq!(limited.last().unwrap().id, "99");
    }
}
