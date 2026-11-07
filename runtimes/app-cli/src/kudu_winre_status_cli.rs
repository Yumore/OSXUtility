use app_core::kudu_winre_status::{
    KuduWinReInfo, KuduWinReStatus, KuduWinReStatusError, KuduWinReStatusProvider,
};
use app_platform_windows::WindowsKuduWinReStatus;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WinReCliAction {
    Help,
    Version,
    Status { verbose: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct WinReCliCommand {
    action: WinReCliAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        WinReCliAction::Help => {
            println!("Usage: kudu --cli repair winre-status [--verbose]")
        }
        WinReCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        WinReCliAction::Status { verbose } => {
            cli_log(command.json, command.quiet, "Checking WinRE status...");
            let info = match WindowsKuduWinReStatus.get_status() {
                Ok(info) => info,
                Err(error) => return report_provider_error(error, command.json),
            };
            write_info(&info, command.json, command.quiet, verbose);
            if info.status == KuduWinReStatus::Unknown {
                return Err((1, String::new()));
            }
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<WinReCliCommand, String> {
    let mut json = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut verbose = false;
    let mut positional = Vec::new();
    for argument in args {
        match argument.as_str() {
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--verbose" => verbose = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            value if value.starts_with('-') => {
                return Err(format!("不支持的 repair 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        WinReCliAction::Help
    } else if version {
        WinReCliAction::Version
    } else if positional.as_slice() == ["winre-status"] {
        WinReCliAction::Status { verbose }
    } else {
        return Err("用法：kudu --cli repair winre-status [--verbose]".to_owned());
    };
    Ok(WinReCliCommand {
        action,
        json,
        quiet,
    })
}

fn report_provider_error(
    error: KuduWinReStatusError,
    json_output: bool,
) -> Result<(), (u8, String)> {
    let (code, kind, message) = match error {
        KuduWinReStatusError::UnsupportedPlatform => (
            1,
            "unsupported_platform",
            "WinRE status is only available on Windows".to_owned(),
        ),
        KuduWinReStatusError::PermissionDenied => (
            3,
            "permission_denied",
            "WinRE status requires administrator privileges".to_owned(),
        ),
        KuduWinReStatusError::Failed(message) => (1, "operation_failed", message),
    };
    if json_output {
        println!("{}", json!({ "error": kind, "message": message }));
        Err((code, String::new()))
    } else {
        Err((code, message))
    }
}

fn write_info(info: &KuduWinReInfo, json_output: bool, quiet: bool, verbose: bool) {
    if json_output {
        let value = if verbose {
            serde_json::to_value(info).unwrap_or(Value::Null)
        } else {
            let mut value = json!({ "status": info.status });
            if let Some(location) = &info.location {
                value["location"] = json!(location);
            }
            if let Some(error) = &info.error {
                value["error"] = json!(error);
            }
            value
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "null".to_owned())
        );
        return;
    }
    if quiet {
        return;
    }
    println!("  WinRE: {}", status_name(info.status));
    if let Some(error) = &info.error {
        println!("  {error}");
    }
    if let Some(location) = &info.location {
        println!("  Location: {location}");
    } else if verbose {
        println!("  Location: (none)");
    }
    if verbose {
        if let Some(identifier) = &info.bcd_identifier {
            println!("  BCD id: {identifier}");
        }
    }
}

fn status_name(status: KuduWinReStatus) -> &'static str {
    match status {
        KuduWinReStatus::Enabled => "Enabled",
        KuduWinReStatus::Disabled => "Disabled",
        KuduWinReStatus::Unknown => "Unknown",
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

fn report_error<T>(
    args: &[String],
    code: u8,
    kind: &str,
    message: &str,
) -> Result<T, (u8, String)> {
    if args.iter().any(|argument| argument == "--json") {
        println!("{}", json!({ "error": kind, "message": message }));
        Err((code, String::new()))
    } else {
        Err((code, message.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_winre_status_and_global_flags() {
        assert_eq!(
            parse_command(&[
                "winre-status".to_owned(),
                "--verbose".to_owned(),
                "--json".to_owned(),
            ])
            .unwrap(),
            WinReCliCommand {
                action: WinReCliAction::Status { verbose: true },
                json: true,
                quiet: false,
            }
        );
        assert!(parse_command(&["gpu-restart".to_owned()]).is_err());
        assert!(parse_command(&["winre-status".to_owned(), "--bad".to_owned()]).is_err());
    }

    #[test]
    fn nonverbose_json_omits_unavailable_optional_fields() {
        let info = KuduWinReInfo {
            status: KuduWinReStatus::Disabled,
            location: None,
            bcd_identifier: None,
            error: None,
        };
        let mut value = json!({ "status": info.status });
        if let Some(location) = &info.location {
            value["location"] = json!(location);
        }
        if let Some(error) = &info.error {
            value["error"] = json!(error);
        }
        assert_eq!(value, json!({ "status": "Disabled" }));
        assert_eq!(
            serde_json::to_value(info).unwrap(),
            json!({ "status": "Disabled", "location": null, "bcdIdentifier": null })
        );
    }

    #[test]
    fn provider_errors_keep_legacy_exit_categories() {
        assert!(matches!(
            report_provider_error(KuduWinReStatusError::PermissionDenied, false),
            Err((3, _))
        ));
        assert!(matches!(
            report_provider_error(KuduWinReStatusError::UnsupportedPlatform, false),
            Err((1, _))
        ));
    }
}
