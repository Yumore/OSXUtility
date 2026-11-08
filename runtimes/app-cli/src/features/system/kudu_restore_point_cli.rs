use app_core::kudu_restore_point::{KuduRestorePointProvider, KuduRestorePointResult};
use app_platform_windows::WindowsKuduRestorePoint;
use serde_json::{json, Value};

#[derive(Clone, Debug, Eq, PartialEq)]
enum RestorePointCliAction {
    Help,
    Version,
    Create(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RestorePointCliCommand {
    action: RestorePointCliAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match &command.action {
        RestorePointCliAction::Help => {
            println!("Usage: kudu --cli restore-point create [description]")
        }
        RestorePointCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        RestorePointCliAction::Create(description) => {
            cli_log(
                command.json,
                command.quiet,
                &format!("Creating restore point: {description}..."),
            );
            let result = WindowsKuduRestorePoint.create_restore_point(description);
            write_result(&result, command.json, command.quiet);
            let code = exit_code(&result);
            if code != 0 {
                return Err((code, String::new()));
            }
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<RestorePointCliCommand, String> {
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
            "--verbose" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 restore-point 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        RestorePointCliAction::Help
    } else if version {
        RestorePointCliAction::Version
    } else if positional.first() == Some(&"create") {
        let description = positional
            .iter()
            .skip(1)
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        RestorePointCliAction::Create(if description.is_empty() {
            "Kudu CLI restore point".to_owned()
        } else {
            description
        })
    } else {
        return Err("用法：kudu --cli restore-point create [description]".to_owned());
    };
    Ok(RestorePointCliCommand {
        action,
        json,
        quiet,
    })
}

fn result_json(result: &KuduRestorePointResult) -> Value {
    match result.error.as_deref() {
        Some(error) => json!({ "success": result.success, "error": error }),
        None => json!({ "success": result.success }),
    }
}

fn exit_code(result: &KuduRestorePointResult) -> u8 {
    if result.success {
        0
    } else if result.error.as_deref().is_some_and(|error| {
        let error = error.to_ascii_lowercase();
        error.contains("administrator") || error.contains("elevat") || error.contains("privileg")
    }) {
        3
    } else {
        1
    }
}

fn write_result(result: &KuduRestorePointResult, json_output: bool, quiet: bool) {
    let value = result_json(result);
    if json_output {
        print_json(&value);
    } else if !quiet {
        if let Value::Object(fields) = value {
            for (name, field) in fields {
                println!("  {name}: {field}");
            }
        }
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
    fn parses_restore_point_command_and_defaults_description() {
        assert_eq!(
            parse_command(&[
                "create".to_owned(),
                "before".to_owned(),
                "cleanup".to_owned()
            ])
            .unwrap()
            .action,
            RestorePointCliAction::Create("before cleanup".to_owned())
        );
        assert_eq!(
            parse_command(&["create".to_owned(), "--json".to_owned()])
                .unwrap()
                .action,
            RestorePointCliAction::Create("Kudu CLI restore point".to_owned())
        );
        assert!(parse_command(&["delete".to_owned()]).is_err());
    }

    #[test]
    fn result_json_omits_error_only_when_creation_succeeded_without_one() {
        let success = result_json(&KuduRestorePointResult {
            success: true,
            error: None,
        });
        assert_eq!(success, json!({ "success": true }));
        let failure = result_json(&KuduRestorePointResult {
            success: false,
            error: Some("Administrator privileges required.".to_owned()),
        });
        assert_eq!(failure["success"], false);
        assert_eq!(failure["error"], "Administrator privileges required.");
    }

    #[test]
    fn creation_failure_uses_legacy_general_and_permission_exit_codes() {
        assert_eq!(
            exit_code(&KuduRestorePointResult {
                success: true,
                error: None,
            }),
            0
        );
        assert_eq!(
            exit_code(&KuduRestorePointResult {
                success: false,
                error: Some("Administrator privileges required.".to_owned()),
            }),
            3
        );
        assert_eq!(
            exit_code(&KuduRestorePointResult {
                success: false,
                error: Some("creation failed".to_owned()),
            }),
            1
        );
    }
}
