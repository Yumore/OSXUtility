use app_core::kudu_gpu_restart::{
    KuduGpuRestartError, KuduGpuRestartProvider, KuduGpuRestartResult,
};
use app_platform_windows::WindowsKuduGpuRestart;
use serde_json::json;

const REPAIR_USAGE: &str = "kudu --cli repair <gpu-restart|winre-status> [--verbose]";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GpuRestartAction {
    Help,
    Version,
    Restart,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct GpuRestartCommand {
    action: GpuRestartAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(_) => return report_usage(args),
    };
    match command.action {
        GpuRestartAction::Help => {
            println!("Usage: kudu --cli repair gpu-restart [--verbose]");
            Ok(())
        }
        GpuRestartAction::Version => {
            println!("Kudu v{}", crate::KUDU_CLI_VERSION);
            Ok(())
        }
        GpuRestartAction::Restart => {
            let provider = WindowsKuduGpuRestart;
            if let Err(error) = provider.check_access() {
                return report_provider_error(error, command.json, command.quiet);
            }
            cli_log(
                command.json,
                command.quiet,
                "Restarting display adapters...",
            );
            let result = match provider.restart_gpu_drivers() {
                Ok(result) => result,
                Err(error) => return report_provider_error(error, command.json, command.quiet),
            };
            write_result(&result, command.json, command.quiet);
            let code = result_exit_code(&result);
            if code == 0 {
                Ok(())
            } else {
                Err((code, String::new()))
            }
        }
    }
}

fn parse_command(args: &[String]) -> Result<GpuRestartCommand, String> {
    let mut json_output = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut positional = Vec::new();
    for argument in args {
        match argument.as_str() {
            "--json" => json_output = true,
            "--quiet" | "-q" => quiet = true,
            "--verbose" => {}
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        GpuRestartAction::Help
    } else if version {
        GpuRestartAction::Version
    } else if positional.first() == Some(&"gpu-restart") {
        GpuRestartAction::Restart
    } else {
        return Err(format!("用法：{REPAIR_USAGE}"));
    };
    Ok(GpuRestartCommand {
        action,
        json: json_output,
        quiet,
    })
}

fn report_provider_error(
    error: KuduGpuRestartError,
    json_output: bool,
    quiet: bool,
) -> Result<(), (u8, String)> {
    let (code, kind, message) = match error {
        KuduGpuRestartError::UnsupportedPlatform => (
            1,
            "unsupported_platform",
            "GPU restart is only available on Windows".to_owned(),
        ),
        KuduGpuRestartError::PermissionDenied => (
            3,
            "permission_denied",
            "GPU restart requires administrator privileges".to_owned(),
        ),
        KuduGpuRestartError::Failed(message) => (1, "operation_failed", message),
    };
    if json_output {
        write_json(&provider_error_json(kind, &message));
        Err((code, String::new()))
    } else {
        if !quiet {
            println!("{message}");
        }
        Err((code, String::new()))
    }
}

fn provider_error_json(kind: &str, message: &str) -> serde_json::Value {
    json!({ "error": kind, "message": message })
}

fn write_json(value: &serde_json::Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("GPU restart error serialization")
    );
}

fn write_result(result: &KuduGpuRestartResult, json_output: bool, quiet: bool) {
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(result).expect("GPU restart result serialization")
        );
        return;
    }
    if quiet {
        return;
    }
    for line in result_text_lines(result) {
        println!("{line}");
    }
}

fn result_text_lines(result: &KuduGpuRestartResult) -> Vec<String> {
    if !result.ok {
        return vec![format!(
            "  Failed: {}",
            result.error.as_deref().unwrap_or("unknown error")
        )];
    }
    if result.devices.is_empty() {
        return vec!["  No active display adapters found.".to_owned()];
    }
    let mut lines = vec![format!("  Restarted {} adapter(s):", result.devices.len())];
    lines.extend(
        result
            .devices
            .iter()
            .map(|device| format!("    {}", device.name)),
    );
    lines
}

fn result_exit_code(result: &KuduGpuRestartResult) -> u8 {
    if !result.ok {
        1
    } else if result.devices.is_empty() {
        5
    } else {
        0
    }
}

fn report_usage(args: &[String]) -> Result<(), (u8, String)> {
    if args.iter().any(|argument| argument == "--json") {
        println!(
            "{}",
            json!({ "error": "invalid_usage", "usage": REPAIR_USAGE })
        );
        Err((2, String::new()))
    } else {
        println!("Usage: {REPAIR_USAGE}");
        Err((2, String::new()))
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

#[cfg(test)]
mod tests {
    use super::{
        parse_command, provider_error_json, report_provider_error, result_exit_code,
        result_text_lines, GpuRestartAction, GpuRestartCommand,
    };
    use app_core::kudu_gpu_restart::{
        KuduGpuRestartDevice, KuduGpuRestartError, KuduGpuRestartResult,
    };
    use serde_json::json;

    #[test]
    fn parses_repair_action_and_global_flags() {
        assert_eq!(
            parse_command(&[
                "--json".to_owned(),
                "gpu-restart".to_owned(),
                "--verbose".to_owned(),
                "--quiet".to_owned(),
            ])
            .unwrap(),
            GpuRestartCommand {
                action: GpuRestartAction::Restart,
                json: true,
                quiet: true,
            }
        );
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            GpuRestartAction::Help
        );
        assert!(parse_command(&["winre-status".to_owned()]).is_err());
        assert!(parse_command(&[]).is_err());
    }

    #[test]
    fn exit_codes_match_upstream_failure_no_device_and_success_cases() {
        assert_eq!(
            result_exit_code(&KuduGpuRestartResult {
                ok: false,
                devices: Vec::new(),
                error: Some("device restart failed".to_owned()),
            }),
            1
        );
        assert_eq!(
            result_exit_code(&KuduGpuRestartResult {
                ok: true,
                devices: Vec::new(),
                error: None,
            }),
            5
        );
        assert_eq!(
            result_exit_code(&KuduGpuRestartResult {
                ok: true,
                devices: vec![KuduGpuRestartDevice {
                    name: "Intel UHD".to_owned(),
                    instance_id: "PCI\\INTEL".to_owned(),
                }],
                error: None,
            }),
            0
        );
    }

    #[test]
    fn text_output_preserves_upstream_summary_and_device_order() {
        assert_eq!(
            result_text_lines(&KuduGpuRestartResult {
                ok: true,
                devices: vec![
                    KuduGpuRestartDevice {
                        name: "Intel UHD".to_owned(),
                        instance_id: "PCI\\INTEL".to_owned(),
                    },
                    KuduGpuRestartDevice {
                        name: "NVIDIA".to_owned(),
                        instance_id: "PCI\\NVIDIA".to_owned(),
                    },
                ],
                error: None,
            }),
            vec![
                "  Restarted 2 adapter(s):".to_owned(),
                "    Intel UHD".to_owned(),
                "    NVIDIA".to_owned(),
            ]
        );
        assert_eq!(
            result_text_lines(&KuduGpuRestartResult {
                ok: false,
                devices: Vec::new(),
                error: None,
            }),
            vec!["  Failed: unknown error".to_owned()]
        );
    }

    #[test]
    fn administrator_refusal_keeps_exit_code_and_json_error_shape() {
        let result = report_provider_error(KuduGpuRestartError::PermissionDenied, true, false);
        assert_eq!(result, Err((3, String::new())));
        // The JSON payload is emitted to stdout before the exit code is returned.
        assert_eq!(
            provider_error_json(
                "permission_denied",
                "GPU restart requires administrator privileges"
            ),
            json!({
                "error": "permission_denied",
                "message": "GPU restart requires administrator privileges"
            })
        );
        assert_eq!(
            report_provider_error(KuduGpuRestartError::UnsupportedPlatform, false, false),
            Err((1, String::new()))
        );
        assert_eq!(
            report_provider_error(KuduGpuRestartError::PermissionDenied, false, true),
            Err((3, String::new()))
        );
    }
}
