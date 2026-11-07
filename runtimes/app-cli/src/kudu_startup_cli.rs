use app_core::kudu_startup::{
    KuduStartupProvider, StartupBootTrace, StartupImpact, StartupItem, StartupScanReport,
};
use app_platform_windows::WindowsKuduStartup;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StartupCliAction {
    Help,
    Version,
    List,
    BootTrace,
    Enable,
    Disable,
    Delete,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StartupCliCommand {
    action: StartupCliAction,
    name: Option<String>,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(error) => return report_error(args, 2, "invalid_usage", &error),
    };
    if command.action == StartupCliAction::Help {
        println!("Usage: kudu --cli startup <list|boot-trace|disable|enable|delete> [name]");
        return Ok(());
    }
    if command.action == StartupCliAction::Version {
        println!("Kudu v{}", crate::KUDU_CLI_VERSION);
        return Ok(());
    }
    let provider = WindowsKuduStartup;
    match command.action {
        StartupCliAction::Help | StartupCliAction::Version => unreachable!(),
        StartupCliAction::List => {
            let report = provider
                .scan()
                .map_err(|error| reported_error(args, 1, "operation_failed", &error))?;
            write_startup_list(&report, command.json, command.quiet)
                .map_err(|error| reported_error(args, 1, "operation_failed", &error))?;
        }
        StartupCliAction::BootTrace => {
            let trace = provider
                .boot_trace()
                .map_err(|error| reported_error(args, 1, "operation_failed", &error))?;
            write_boot_trace(&trace, command.json, command.quiet)
                .map_err(|error| reported_error(args, 1, "operation_failed", &error))?;
        }
        StartupCliAction::Enable | StartupCliAction::Disable | StartupCliAction::Delete => {
            let report = provider
                .scan()
                .map_err(|error| reported_error(args, 1, "operation_failed", &error))?;
            if !startup_scan_is_complete(&report) {
                return report_error(
                    args,
                    1,
                    "operation_failed",
                    "启动项扫描不完整，已拒绝 CLI 写操作；请修复读取警告后重试。",
                );
            }
            let requested_name = command.name.as_deref().unwrap_or_default();
            let item = match select_startup_item(&report.items, requested_name) {
                Ok(item) => item,
                Err(StartupItemSelectionError::NotFound) => {
                    return report_error(
                        args,
                        5,
                        "not_found",
                        &format!("未找到启动项：{requested_name}"),
                    );
                }
                Err(StartupItemSelectionError::Ambiguous) => {
                    return report_error(
                        args,
                        2,
                        "ambiguous_name",
                        &format!("启动项名称不唯一：{requested_name}；请使用更精确的显示名称。"),
                    );
                }
            };
            let result = match command.action {
                StartupCliAction::Enable => provider.set_enabled(item, true),
                StartupCliAction::Disable => provider.set_enabled(item, false),
                StartupCliAction::Delete => provider.delete(item),
                StartupCliAction::Help
                | StartupCliAction::Version
                | StartupCliAction::List
                | StartupCliAction::BootTrace => unreachable!(),
            };
            result.map_err(|error| reported_error(args, 1, "operation_failed", &error))?;
            write_action_result(command.json, command.quiet);
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<StartupCliCommand, String> {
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
            "--verbose" | "--include-cache-resets" | "--include-maintenance" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 startup 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let early_action = if help {
        Some(StartupCliAction::Help)
    } else if version {
        Some(StartupCliAction::Version)
    } else {
        None
    };
    if let Some(action) = early_action {
        return Ok(StartupCliCommand {
            action,
            name: None,
            json,
            quiet,
        });
    }
    let Some(action_name) = positional.first() else {
        return Err(
            "用法：kudu --cli startup <list|boot-trace|disable|enable|delete> [name]".to_owned(),
        );
    };
    let action = match *action_name {
        "list" => StartupCliAction::List,
        "boot-trace" => StartupCliAction::BootTrace,
        "enable" => StartupCliAction::Enable,
        "disable" => StartupCliAction::Disable,
        "delete" => StartupCliAction::Delete,
        _ => {
            return Err(
                "用法：kudu --cli startup <list|boot-trace|disable|enable|delete> [name]"
                    .to_owned(),
            );
        }
    };
    let trailing = &positional[1..];
    let name = match action {
        StartupCliAction::Enable | StartupCliAction::Disable | StartupCliAction::Delete => {
            if trailing.is_empty() {
                return Err(format!("用法：kudu --cli startup {} <name>", action_name));
            }
            Some(trailing.join(" "))
        }
        StartupCliAction::List | StartupCliAction::BootTrace if trailing.is_empty() => None,
        StartupCliAction::List | StartupCliAction::BootTrace => {
            return Err(format!("startup {action_name} 不接受名称参数。"));
        }
        StartupCliAction::Help | StartupCliAction::Version => unreachable!(),
    };
    Ok(StartupCliCommand {
        action,
        name,
        json,
        quiet,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StartupItemSelectionError {
    NotFound,
    Ambiguous,
}

fn select_startup_item<'a>(
    items: &'a [StartupItem],
    requested_name: &str,
) -> Result<&'a StartupItem, StartupItemSelectionError> {
    let mut matches = items
        .iter()
        .filter(|item| item.name == requested_name || item.display_name == requested_name);
    let Some(item) = matches.next() else {
        return Err(StartupItemSelectionError::NotFound);
    };
    if matches.next().is_some() {
        return Err(StartupItemSelectionError::Ambiguous);
    }
    Ok(item)
}

fn write_startup_list(report: &StartupScanReport, json: bool, quiet: bool) -> Result<(), String> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report.items)
                .map_err(|error| format!("序列化启动项列表失败：{error}"))?
        );
        return Ok(());
    }
    if !quiet {
        println!("Found {} startup items", report.items.len());
        for item in &report.items {
            let status = match item.enabled {
                Some(true) => "enabled",
                Some(false) => "disabled",
                None => "unknown",
            };
            println!(
                "  [{status}] {} — {} impact",
                if item.display_name.is_empty() {
                    &item.name
                } else {
                    &item.display_name
                },
                impact_name(item.impact)
            );
        }
    }
    if !startup_scan_is_complete(report) {
        eprintln!("Warning: startup scan was incomplete.");
        for warning in &report.warnings {
            eprintln!("  {warning}");
        }
    }
    Ok(())
}

fn startup_scan_is_complete(report: &StartupScanReport) -> bool {
    !report.truncated && report.warnings.is_empty()
}

fn write_boot_trace(trace: &StartupBootTrace, json: bool, quiet: bool) -> Result<(), String> {
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(trace)
                .map_err(|error| format!("序列化启动耗时失败：{error}"))?
        );
        return Ok(());
    }
    if trace.needs_admin {
        if !quiet {
            println!("Startup performance log access requires administrator or Event Log Readers permissions.");
        }
        return Ok(());
    }
    if !trace.available {
        if !quiet {
            println!("Startup performance data is unavailable.");
        }
        return Ok(());
    }
    if quiet {
        return Ok(());
    }
    println!("Total boot time: {} ms", trace.total_boot_ms);
    println!("Main path: {} ms", trace.main_path_ms);
    println!("Startup app delays: {} ms", trace.startup_apps_ms);
    println!(
        "Last boot: {}",
        trace.last_boot_date.as_deref().unwrap_or("unknown")
    );
    for entry in &trace.entries {
        println!(
            "  {} — {} ms — {} impact",
            entry.display_name,
            entry.delay_ms,
            impact_name(entry.impact)
        );
    }
    Ok(())
}

fn write_action_result(json: bool, quiet: bool) {
    if !quiet || json {
        println!("true");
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

fn impact_name(impact: StartupImpact) -> &'static str {
    match impact {
        StartupImpact::High => "high",
        StartupImpact::Medium => "medium",
        StartupImpact::Low => "low",
        StartupImpact::None => "none",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::kudu_startup::StartupSource;

    fn item(name: &str, display_name: &str, source: StartupSource) -> StartupItem {
        StartupItem {
            id: format!("{name}-{source:?}"),
            name: name.to_owned(),
            display_name: display_name.to_owned(),
            command: "sample.exe".to_owned(),
            location: "test location".to_owned(),
            source,
            enabled: Some(true),
            publisher: "Unknown".to_owned(),
            impact: StartupImpact::Low,
            stale: false,
        }
    }

    #[test]
    fn parses_compatible_startup_subcommands_and_json_flag() {
        assert_eq!(
            parse_command(&["list".to_owned(), "--json".to_owned()]).unwrap(),
            StartupCliCommand {
                action: StartupCliAction::List,
                name: None,
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&["boot-trace".to_owned()]).unwrap().action,
            StartupCliAction::BootTrace
        );
        assert_eq!(
            parse_command(&["disable".to_owned(), "My".to_owned(), "App".to_owned()])
                .unwrap()
                .name
                .as_deref(),
            Some("My App")
        );
        assert!(parse_command(&["delete".to_owned()]).is_err());
        assert!(parse_command(&["list".to_owned(), "extra".to_owned()]).is_err());
        assert!(parse_command(&["unknown".to_owned()]).is_err());
        assert!(
            parse_command(&["list".to_owned(), "--quiet".to_owned()])
                .unwrap()
                .quiet
        );
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            StartupCliAction::Help
        );
        assert_eq!(
            parse_command(&["--version".to_owned()]).unwrap().action,
            StartupCliAction::Version
        );
    }

    #[test]
    fn selects_by_name_or_display_name_and_rejects_ambiguous_matches() {
        let items = vec![
            item("Updater-A", "Updater", StartupSource::RegistryCurrentUser),
            item("Updater-B", "Second Updater", StartupSource::ScheduledTask),
        ];
        assert_eq!(
            select_startup_item(&items, "Updater-A").unwrap().name,
            "Updater-A"
        );
        assert_eq!(
            select_startup_item(&items, "Second Updater").unwrap().name,
            "Updater-B"
        );
        assert_eq!(
            select_startup_item(&items, "missing").unwrap_err(),
            StartupItemSelectionError::NotFound
        );
        let duplicate_display = vec![
            item("Updater-A", "Updater", StartupSource::RegistryCurrentUser),
            item("Updater-B", "Updater", StartupSource::ScheduledTask),
        ];
        assert_eq!(
            select_startup_item(&duplicate_display, "Updater").unwrap_err(),
            StartupItemSelectionError::Ambiguous
        );
    }

    #[test]
    fn startup_models_serialize_using_the_legacy_camel_case_contract() {
        let item = item(
            "Updater",
            "Updater App",
            StartupSource::RegistryLocalMachine32,
        );
        let value = serde_json::to_value(item).unwrap();
        assert_eq!(value["displayName"], "Updater App");
        assert_eq!(value["source"], "registry-hklm");
        assert!(value.get("display_name").is_none());
    }

    #[test]
    fn startup_write_gate_rejects_warnings_and_truncated_scans() {
        assert!(startup_scan_is_complete(&StartupScanReport::default()));
        assert!(!startup_scan_is_complete(&StartupScanReport {
            warnings: vec!["registry read failed".to_owned()],
            ..StartupScanReport::default()
        }));
        assert!(!startup_scan_is_complete(&StartupScanReport {
            truncated: true,
            ..StartupScanReport::default()
        }));
    }
}
