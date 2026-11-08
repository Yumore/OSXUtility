use app_core::kudu_service_manager::{
    KuduServiceManagerProvider, ServiceCategory, ServiceSafety, ServiceScanReport,
    ServiceStartType, WindowsService,
};
use app_platform_windows::WindowsKuduServiceManager;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ServicesCliAction {
    Help,
    Version,
    Scan,
    Disable,
    Manual,
    Enable,
    Auto,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ServicesCliCommand {
    action: ServicesCliAction,
    name: Option<String>,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        ServicesCliAction::Help => {
            println!("Usage: kudu --cli services <scan|disable|enable|manual|auto> [service-name]")
        }
        ServicesCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        ServicesCliAction::Scan => {
            cli_log(command.json, command.quiet, "Scanning services...");
            let report = WindowsKuduServiceManager
                .scan()
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            write_service_scan(&report, command.json, command.quiet);
        }
        ServicesCliAction::Disable
        | ServicesCliAction::Manual
        | ServicesCliAction::Enable
        | ServicesCliAction::Auto => {
            apply_service_action(args, &command)?;
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<ServicesCliCommand, String> {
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
                return Err(format!("不支持的 services 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action_name = positional.first().copied();
    let action = if help {
        ServicesCliAction::Help
    } else if version {
        ServicesCliAction::Version
    } else {
        match action_name {
            Some("scan") if positional.len() == 1 => ServicesCliAction::Scan,
            Some("disable") => ServicesCliAction::Disable,
            Some("manual") => ServicesCliAction::Manual,
            Some("enable") => ServicesCliAction::Enable,
            Some("auto") => ServicesCliAction::Auto,
            _ => {
                return Err(
                    "用法：kudu --cli services <scan|disable|enable|manual|auto> [service-name]"
                        .to_owned(),
                );
            }
        }
    };
    let trailing = positional.get(1..).unwrap_or_default();
    let name = match action {
        ServicesCliAction::Disable
        | ServicesCliAction::Manual
        | ServicesCliAction::Enable
        | ServicesCliAction::Auto => {
            if trailing.is_empty() {
                return Err(format!(
                    "用法：kudu --cli services {} <service-name>",
                    action_name.unwrap_or("")
                ));
            }
            Some(trailing.join(" "))
        }
        ServicesCliAction::Scan if trailing.is_empty() => None,
        ServicesCliAction::Scan => {
            return Err("services scan 不接受服务名称。".to_owned());
        }
        ServicesCliAction::Help | ServicesCliAction::Version => None,
    };
    Ok(ServicesCliCommand {
        action,
        name,
        json,
        quiet,
    })
}

fn apply_service_action(args: &[String], command: &ServicesCliCommand) -> Result<(), (u8, String)> {
    let name = command.name.as_deref().unwrap_or_default();
    let target = match command.action {
        ServicesCliAction::Disable => ServiceStartType::Disabled,
        ServicesCliAction::Manual | ServicesCliAction::Enable => ServiceStartType::Manual,
        ServicesCliAction::Auto => ServiceStartType::Automatic,
        ServicesCliAction::Help | ServicesCliAction::Version | ServicesCliAction::Scan => {
            unreachable!()
        }
    };
    cli_log(
        command.json,
        command.quiet,
        &format!("Setting {name} to {}...", start_type_name(target)),
    );
    let provider = WindowsKuduServiceManager;
    let snapshot = provider
        .scan()
        .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
    let result = if !service_scan_is_complete(&snapshot) {
        Err("服务扫描不完整，已拒绝 CLI 写操作。".to_owned())
    } else {
        provider.apply(&snapshot, name, target).map(|_| ())
    };
    let display_name = snapshot
        .services
        .iter()
        .find(|service| service.name.eq_ignore_ascii_case(name))
        .map(|service| service.display_name.as_str())
        .unwrap_or(name);
    let output = service_apply_result(name, display_name, result);
    write_value(&output, command.json, command.quiet);
    Ok(())
}

fn service_scan_is_complete(report: &ServiceScanReport) -> bool {
    !report.truncated && report.warnings.is_empty()
}

fn write_service_scan(report: &ServiceScanReport, json_output: bool, quiet: bool) {
    let services = report.services.iter().map(service_json).collect::<Vec<_>>();
    if json_output {
        print_json(&json!({
            "services": services,
            "count": report.total_count,
        }));
    } else if !quiet {
        println!("Found {} optimizable services", report.total_count);
        for service in &report.services {
            println!(
                "  [{}] {} ({}) — {}",
                start_type_name(service.start_type),
                service.display_name,
                service.name,
                service.description
            );
        }
    }
    if !service_scan_is_complete(report) {
        eprintln!("Warning: service scan was incomplete.");
        for warning in &report.warnings {
            eprintln!("  {warning}");
        }
    }
}

fn service_json(service: &WindowsService) -> Value {
    json!({
        "name": service.name,
        "displayName": service.display_name,
        "description": service.description,
        "status": format!("{:?}", service.status),
        "startType": start_type_name(service.start_type),
        "safety": safety_name(service.safety),
        "category": category_name(service.category),
        "isMicrosoft": service.is_microsoft,
        "dependsOn": service.depends_on,
        "dependents": service.dependents,
        "selected": false,
        "originalStartType": start_type_name(service.start_type),
    })
}

fn service_apply_result(name: &str, display_name: &str, result: Result<(), String>) -> Value {
    match result {
        Ok(()) => json!({ "succeeded": 1, "failed": 0, "errors": [] }),
        Err(reason) => json!({
            "succeeded": 0,
            "failed": 1,
            "errors": [{
                "name": name,
                "displayName": display_name,
                "reason": reason,
            }],
        }),
    }
}

fn start_type_name(start_type: ServiceStartType) -> &'static str {
    match start_type {
        ServiceStartType::Automatic => "Automatic",
        ServiceStartType::AutomaticDelayed => "AutomaticDelayed",
        ServiceStartType::Manual => "Manual",
        ServiceStartType::Disabled => "Disabled",
        ServiceStartType::Boot => "Boot",
        ServiceStartType::System => "System",
        ServiceStartType::Unknown => "Unknown",
    }
}

fn safety_name(safety: ServiceSafety) -> &'static str {
    match safety {
        ServiceSafety::Safe => "safe",
        ServiceSafety::Caution => "caution",
        ServiceSafety::Unsafe => "unsafe",
    }
}

fn category_name(category: ServiceCategory) -> &'static str {
    match category {
        ServiceCategory::Telemetry => "telemetry",
        ServiceCategory::Xbox => "xbox",
        ServiceCategory::Print => "print",
        ServiceCategory::Fax => "fax",
        ServiceCategory::Media => "media",
        ServiceCategory::Network => "network",
        ServiceCategory::Bluetooth => "bluetooth",
        ServiceCategory::Remote => "remote",
        ServiceCategory::HyperV => "hyper-v",
        ServiceCategory::Developer => "developer",
        ServiceCategory::Misc => "misc",
        ServiceCategory::Core => "core",
        ServiceCategory::Security => "security",
        ServiceCategory::Unknown => "unknown",
    }
}

fn write_value(value: &Value, json_output: bool, quiet: bool) {
    if json_output {
        print_json(value);
    } else if !quiet {
        match value {
            Value::Object(fields) => {
                for (name, value) in fields {
                    println!("  {name}: {}", display_json_value(value));
                }
            }
            Value::Array(items) => {
                for value in items {
                    println!("  {value}");
                }
            }
            other => println!("{other}"),
        }
    }
}

fn display_json_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        other => other.to_string(),
    }
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_owned())
    );
}

fn cli_log(json_output: bool, quiet: bool, message: &str) {
    if quiet {
        return;
    }
    if json_output {
        eprintln!("{message}");
    } else {
        println!("{message}");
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
        println!("{}", json!({ "error": kind, "message": message }));
        (code, String::new())
    } else {
        (code, message.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> WindowsService {
        WindowsService {
            name: "ExampleService".to_owned(),
            display_name: "Example Service".to_owned(),
            description: "Safe example".to_owned(),
            status: app_core::kudu_service_manager::ServiceStatus::Running,
            start_type: ServiceStartType::AutomaticDelayed,
            safety: ServiceSafety::Safe,
            category: ServiceCategory::HyperV,
            safety_note: "example".to_owned(),
            is_microsoft: true,
            read_restricted: false,
            depends_on: vec!["BaseService".to_owned()],
            dependents: Vec::new(),
        }
    }

    #[test]
    fn parses_service_scan_and_change_commands() {
        assert_eq!(
            parse_command(&["--json".to_owned(), "scan".to_owned()]).unwrap(),
            ServicesCliCommand {
                action: ServicesCliAction::Scan,
                name: None,
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&[
                "disable".to_owned(),
                "Wlan".to_owned(),
                "Svc".to_owned(),
                "--quiet".to_owned(),
            ])
            .unwrap()
            .name
            .as_deref(),
            Some("Wlan Svc")
        );
        assert!(parse_command(&["scan".to_owned(), "extra".to_owned()]).is_err());
        assert!(parse_command(&["disable".to_owned()]).is_err());
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            ServicesCliAction::Help
        );
    }

    #[test]
    fn service_json_uses_legacy_names_and_selection_defaults() {
        let value = service_json(&service());
        assert_eq!(value["displayName"], "Example Service");
        assert_eq!(value["startType"], "AutomaticDelayed");
        assert_eq!(value["safety"], "safe");
        assert_eq!(value["category"], "hyper-v");
        assert_eq!(value["selected"], false);
        assert_eq!(value["originalStartType"], "AutomaticDelayed");
    }

    #[test]
    fn blocks_service_writes_after_any_scan_warning_or_truncation() {
        assert!(service_scan_is_complete(&ServiceScanReport::default()));
        assert!(!service_scan_is_complete(&ServiceScanReport {
            warnings: vec!["partial read".to_owned()],
            ..ServiceScanReport::default()
        }));
        assert!(!service_scan_is_complete(&ServiceScanReport {
            truncated: true,
            ..ServiceScanReport::default()
        }));
    }

    #[test]
    fn service_apply_result_keeps_legacy_error_array_shape() {
        let result = service_apply_result(
            "ExampleService",
            "Example Service",
            Err("blocked".to_owned()),
        );
        assert_eq!(result["succeeded"], 0);
        assert_eq!(result["failed"], 1);
        assert_eq!(result["errors"][0]["displayName"], "Example Service");
        assert_eq!(result["errors"][0]["reason"], "blocked");
    }
}
