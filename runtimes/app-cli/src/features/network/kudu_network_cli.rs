use app_core::kudu_network_cleanup::{
    KuduNetworkCleanupProvider, NetworkCleanupItem, NetworkCleanupKind, NetworkCleanupScan,
};
use app_platform_windows::WindowsKuduNetworkCleanup;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NetworkCliAction {
    Help,
    Version,
    Scan,
    Clean,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct NetworkCliCommand {
    action: NetworkCliAction,
    all: bool,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        NetworkCliAction::Help => println!("Usage: kudu --cli network <scan|clean> [--all]"),
        NetworkCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        NetworkCliAction::Scan => {
            let provider = WindowsKuduNetworkCleanup::default();
            cli_log(command.json, command.quiet, "Scanning network...");
            let scan = provider
                .scan()
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            report_warnings(&scan, command.quiet);
            write_scan(&scan, command.json, command.quiet);
        }
        NetworkCliAction::Clean => {
            let provider = WindowsKuduNetworkCleanup::default();
            cli_log(command.json, command.quiet, "Scanning network...");
            let scan = provider
                .scan()
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            report_warnings(&scan, command.quiet);
            if scan.items.is_empty() {
                if command.json {
                    print_json(&json!({ "message": "Nothing to clean" }));
                } else if !command.quiet {
                    println!("No network items found.");
                }
                return Ok(());
            }
            let selected = selected_item_ids(&scan, command.all);
            cli_log(
                command.json,
                command.quiet,
                &format!("Cleaning {} items...", selected.len()),
            );
            let result = provider
                .clean(&selected)
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            write_result(&result, command.json, command.quiet);
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<NetworkCliCommand, String> {
    let mut all = false;
    let mut json = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut positional = Vec::with_capacity(args.len());
    for argument in args {
        match argument.as_str() {
            "--all" => all = true,
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--verbose" | "--include-cache-resets" | "--include-maintenance" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 network 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        NetworkCliAction::Help
    } else if version {
        NetworkCliAction::Version
    } else {
        match positional.as_slice() {
            ["scan"] => NetworkCliAction::Scan,
            ["clean"] => NetworkCliAction::Clean,
            _ => return Err("用法：kudu --cli network <scan|clean> [--all]".to_owned()),
        }
    };
    Ok(NetworkCliCommand {
        action,
        all,
        json,
        quiet,
    })
}

fn report_warnings(scan: &NetworkCleanupScan, quiet: bool) {
    if !quiet {
        for warning in &scan.warnings {
            eprintln!("Warning: {warning}");
        }
    }
}

fn write_scan(scan: &NetworkCleanupScan, json_output: bool, quiet: bool) {
    if json_output {
        let items = scan.items.iter().map(item_json).collect::<Vec<_>>();
        print_json(&json!({ "items": items, "count": scan.items.len() }));
    } else if !quiet {
        println!("Found {} network items", scan.items.len());
        for item in &scan.items {
            println!(
                "  [{}] {} — {}",
                kind_name(item.kind),
                item.label,
                item.detail
            );
        }
    }
}

fn item_json(item: &NetworkCleanupItem) -> Value {
    json!({
        "id": item.id,
        "type": kind_name(item.kind),
        "label": item.label,
        "detail": item.detail,
        "selected": item.selected_by_default,
    })
}

fn selected_item_ids(scan: &NetworkCleanupScan, include_all: bool) -> Vec<String> {
    scan.items
        .iter()
        .filter(|item| include_all || item.selected_by_default)
        .map(|item| item.id.clone())
        .collect()
}

fn kind_name(kind: NetworkCleanupKind) -> &'static str {
    match kind {
        NetworkCleanupKind::DnsCache => "dns-cache",
        NetworkCleanupKind::WifiProfile => "wifi-profile",
        NetworkCleanupKind::ArpCache => "arp-cache",
        NetworkCleanupKind::NetworkHistory => "network-history",
    }
}

fn write_result(
    result: &app_core::kudu_network_cleanup::NetworkCleanupResult,
    json_output: bool,
    quiet: bool,
) {
    if json_output {
        print_json(&json!({
            "cleaned": result.cleaned,
            "failed": result.failed,
            "details": result.details,
        }));
    } else if !quiet {
        println!("  cleaned: {}", result.cleaned);
        println!("  failed: {}", result.failed);
        println!("  details: {}", json!(result.details));
    }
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

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_owned())
    );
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

    #[test]
    fn parses_network_scan_and_clean_actions_with_global_options() {
        assert_eq!(
            parse_command(&["clean".to_owned(), "--json".to_owned(), "--all".to_owned(),]).unwrap(),
            NetworkCliCommand {
                action: NetworkCliAction::Clean,
                all: true,
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&["scan".to_owned()]).unwrap().action,
            NetworkCliAction::Scan
        );
        assert!(parse_command(&["clean".to_owned(), "extra".to_owned()]).is_err());
    }

    #[test]
    fn scan_json_maps_legacy_type_and_selection_fields() {
        let item = NetworkCleanupItem {
            id: "scan-item".to_owned(),
            kind: NetworkCleanupKind::WifiProfile,
            label: "Example Wi-Fi".to_owned(),
            detail: "Wi-Fi profile".to_owned(),
            selected_by_default: false,
        };
        let value = item_json(&item);
        assert_eq!(value["type"], "wifi-profile");
        assert_eq!(value["selected"], false);
        assert_eq!(value["label"], "Example Wi-Fi");
    }

    #[test]
    fn cleaning_defaults_to_selected_items_and_all_includes_every_scanned_target() {
        let scan = NetworkCleanupScan {
            items: vec![
                NetworkCleanupItem {
                    id: "dns".to_owned(),
                    kind: NetworkCleanupKind::DnsCache,
                    label: "DNS Resolver Cache".to_owned(),
                    detail: "cached entries".to_owned(),
                    selected_by_default: true,
                },
                NetworkCleanupItem {
                    id: "wifi".to_owned(),
                    kind: NetworkCleanupKind::WifiProfile,
                    label: "Example Wi-Fi".to_owned(),
                    detail: "Wi-Fi profile".to_owned(),
                    selected_by_default: false,
                },
            ],
            warnings: Vec::new(),
            dns_configuration: Vec::new(),
        };
        assert_eq!(selected_item_ids(&scan, false), ["dns"]);
        assert_eq!(selected_item_ids(&scan, true), ["dns", "wifi"]);
    }
}
