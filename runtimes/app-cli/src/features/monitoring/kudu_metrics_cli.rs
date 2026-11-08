use app_core::kudu_metrics::{KuduMetric, KuduMetricsProvider};
use app_platform_windows::WindowsKuduMetrics;
use serde_json::json;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MetricsCliAction {
    Help,
    Version,
    Export,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MetricsCliCommand {
    action: MetricsCliAction,
    json: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        MetricsCliAction::Help => println!("Usage: kudu --cli metrics [--json]"),
        MetricsCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        MetricsCliAction::Export => {
            let metrics = WindowsKuduMetrics
                .collect(crate::KUDU_CLI_VERSION)
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            write_metrics(&metrics, command.json);
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<MetricsCliCommand, String> {
    let mut json = false;
    let mut help = false;
    let mut version = false;
    for argument in args {
        match argument.as_str() {
            "--json" => json = true,
            "--quiet" | "-q" | "--verbose" | "--include-cache-resets" | "--include-maintenance" => {
            }
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            value if value.starts_with('-') => {
                return Err(format!("不支持的 metrics 参数：{argument}"));
            }
            _ => return Err("kudu --cli metrics 不接受位置参数。".to_owned()),
        }
    }
    let action = if help {
        MetricsCliAction::Help
    } else if version {
        MetricsCliAction::Version
    } else {
        MetricsCliAction::Export
    };
    Ok(MetricsCliCommand { action, json })
}

fn write_metrics(metrics: &[KuduMetric], json_output: bool) {
    if json_output {
        let value = serde_json::to_value(metrics).unwrap_or_else(|_| json!([]));
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| "[]".to_owned())
        );
    } else {
        print!("{}", app_core::kudu_metrics::format_prometheus(metrics));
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
    use std::collections::BTreeMap;

    #[test]
    fn parses_metrics_export_global_options() {
        assert_eq!(
            parse_command(&["--json".to_owned(), "--quiet".to_owned()]).unwrap(),
            MetricsCliCommand {
                action: MetricsCliAction::Export,
                json: true,
            }
        );
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            MetricsCliAction::Help
        );
        assert!(parse_command(&["unexpected".to_owned()]).is_err());
    }

    #[test]
    fn json_metrics_keep_legacy_type_field_and_optional_labels() {
        let metrics = [KuduMetric {
            name: "kudu_info".to_owned(),
            metric_type: "gauge",
            help: "Kudu application info".to_owned(),
            labels: Some(BTreeMap::from([("version".to_owned(), "3.8.0".to_owned())])),
            value: 1.0,
        }];
        let value = serde_json::to_value(metrics).unwrap();
        assert_eq!(value[0]["type"], "gauge");
        assert_eq!(value[0]["labels"]["version"], "3.8.0");
        assert!(value[0].get("metric_type").is_none());
    }

    #[test]
    fn json_operation_failures_keep_general_error_exit_code() {
        assert_eq!(
            reported_error(&["--json".to_owned()], 1, "operation_failed", "unavailable"),
            (1, String::new())
        );
    }
}
