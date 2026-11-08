use app_core::kudu_performance_monitor::{
    KuduPerformanceDiskHealth, KuduPerformanceMonitorProvider, KuduPerformanceSystemInfo,
};
use app_core::process_management::{
    stop_selected_processes, ProcessActionStatus, ProcessManagementProvider,
};
use app_platform_windows::{WindowsKuduPerformanceMonitor, WindowsProcessProvider};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PerfCliAction {
    Help,
    Version,
    Info,
    DiskHealth,
    Kill(u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PerfCliCommand {
    action: PerfCliAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        PerfCliAction::Help => {
            println!("Usage: kudu --cli perf <info|disk-health|kill> [pid]");
        }
        PerfCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        PerfCliAction::Info => {
            let info = WindowsKuduPerformanceMonitor::default()
                .system_info()
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            write_system_info(&info, command.json, command.quiet);
        }
        PerfCliAction::DiskHealth => {
            if !command.json && !command.quiet {
                println!("Checking disk health...");
            }
            // The legacy CLI treats sensor unavailability as an empty result.
            let disks = WindowsKuduPerformanceMonitor::default()
                .disk_health()
                .unwrap_or_default();
            write_disk_health(&disks, command.json, command.quiet);
        }
        PerfCliAction::Kill(process_id) => {
            let result = kill_process(process_id);
            write_value(&result, command.json, command.quiet);
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<PerfCliCommand, String> {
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
                return Err(format!("不支持的 perf 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        PerfCliAction::Help
    } else if version {
        PerfCliAction::Version
    } else {
        let Some(subcommand) = positional.first() else {
            return Err("用法：kudu --cli perf <info|disk-health|kill> [pid]".to_owned());
        };
        match *subcommand {
            "info" if positional.len() == 1 => PerfCliAction::Info,
            "disk-health" if positional.len() == 1 => PerfCliAction::DiskHealth,
            "kill" if positional.len() == 2 => {
                let process_id = positional[1]
                    .parse::<u32>()
                    .ok()
                    .filter(|process_id| *process_id > 0)
                    .ok_or_else(|| "用法：kudu --cli perf kill <pid>".to_owned())?;
                PerfCliAction::Kill(process_id)
            }
            _ => return Err("用法：kudu --cli perf <info|disk-health|kill> [pid]".to_owned()),
        }
    };
    Ok(PerfCliCommand {
        action,
        json,
        quiet,
    })
}

fn write_system_info(info: &KuduPerformanceSystemInfo, json_output: bool, quiet: bool) {
    let value = system_info_json(info);
    if json_output {
        print_json(&value);
    } else if !quiet {
        println!(
            "  CPU: {} ({}C/{}T)",
            info.cpu_model, info.physical_cores, info.logical_threads
        );
        println!("  RAM: {}", format_bytes(info.total_memory_bytes));
        println!("  OS:  {}", info.os_version);
        println!("  Host: {}", info.hostname);
    }
}

fn system_info_json(info: &KuduPerformanceSystemInfo) -> Value {
    json!({
        "cpuModel": info.cpu_model,
        "cpuCores": info.physical_cores,
        "cpuThreads": info.logical_threads,
        "totalMemBytes": info.total_memory_bytes,
        "osVersion": info.os_version,
        "hostname": info.hostname,
    })
}

fn write_disk_health(disks: &[KuduPerformanceDiskHealth], json_output: bool, quiet: bool) {
    let values = disks.iter().map(disk_health_json).collect::<Vec<_>>();
    if json_output {
        let value = Value::Array(values);
        print_json(&value);
    } else if !quiet {
        for disk in disks {
            println!(
                "  {} ({}) — {}",
                disk.model, disk.disk_type, disk.health_status
            );
            if let Some(temperature) = disk.temperature_celsius.filter(|value| *value != 0.0) {
                println!("    Temperature: {temperature}°C");
            }
            if let Some(remaining_life) = disk.remaining_life_percent {
                println!("    Remaining life: {remaining_life}%");
            }
            if let Some(power_on_hours) = disk.power_on_hours {
                println!("    Power-on hours: {power_on_hours}");
            }
        }
    }
}

fn disk_health_json(disk: &KuduPerformanceDiskHealth) -> Value {
    json!({
        "device": disk.device,
        "model": disk.model,
        "type": disk.disk_type,
        "sizeBytes": disk.size_bytes,
        "temperature": disk.temperature_celsius,
        "healthStatus": disk.health_status,
        "powerOnHours": disk.power_on_hours,
        "remainingLife": disk.remaining_life_percent,
        "readErrors": Value::Null,
        "writeErrors": Value::Null,
        "reallocatedSectors": Value::Null,
        "smartAttributes": [],
    })
}

fn kill_process(process_id: u32) -> Value {
    let provider = WindowsProcessProvider;
    let result = (|| {
        let processes = ProcessManagementProvider::snapshot(&provider)
            .map_err(|error| format!("读取进程列表失败：{error}"))?;
        let selected = processes
            .iter()
            .find(|process| process.process_id == process_id)
            .ok_or_else(|| "未找到指定进程。".to_owned())?;
        let outcome = stop_selected_processes(&provider, std::slice::from_ref(selected))
            .map_err(|error| format!("结束进程失败：{error}"))?;
        let action = outcome
            .results
            .into_iter()
            .next()
            .ok_or_else(|| "未获得进程处置结果。".to_owned())?;
        if action.status == ProcessActionStatus::Stopped {
            Ok(())
        } else {
            Err(action.message)
        }
    })();
    match result {
        Ok(()) => json!({ "success": true }),
        Err(message) if requires_administrator(&message) => json!({
            "success": false,
            "error": message,
            "requiresAdmin": true,
        }),
        Err(message) => json!({ "success": false, "error": message }),
    }
}

fn requires_administrator(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("administrator")
        || message.contains("access denied")
        || message.contains("access is denied")
        || message.contains("permission denied")
        || message.contains("operation not permitted")
        || message.contains("拒绝访问")
        || message.contains("权限不足")
        || message.contains("需要管理员")
        || message.contains("管理员权限")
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
    fn parses_supported_perf_cli_subcommands_and_global_options() {
        assert_eq!(
            parse_command(&["--json".to_owned(), "info".to_owned()]).unwrap(),
            PerfCliCommand {
                action: PerfCliAction::Info,
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&["disk-health".to_owned(), "--quiet".to_owned()])
                .unwrap()
                .action,
            PerfCliAction::DiskHealth
        );
        assert_eq!(
            parse_command(&["kill".to_owned(), "42".to_owned()])
                .unwrap()
                .action,
            PerfCliAction::Kill(42)
        );
        assert!(parse_command(&["kill".to_owned(), "0".to_owned()]).is_err());
        assert!(parse_command(&["kill".to_owned(), "42x".to_owned()]).is_err());
        assert!(parse_command(&["kill".to_owned()]).is_err());
        assert!(parse_command(&["info".to_owned(), "extra".to_owned()]).is_err());
    }

    #[test]
    fn emits_system_and_disk_health_using_legacy_json_field_names() {
        let info = KuduPerformanceSystemInfo {
            cpu_model: "Example CPU".to_owned(),
            physical_cores: 8,
            logical_threads: 16,
            total_memory_bytes: 32,
            os_version: "Windows 11".to_owned(),
            hostname: "PC".to_owned(),
        };
        let system = system_info_json(&info);
        assert_eq!(system["cpuCores"], 8);
        assert_eq!(system["totalMemBytes"], 32);

        let disk = KuduPerformanceDiskHealth {
            device: r"\\.\PHYSICALDRIVE0".to_owned(),
            model: "Example SSD".to_owned(),
            disk_type: "SSD".to_owned(),
            size_bytes: 1024,
            temperature_celsius: None,
            health_status: "Healthy".to_owned(),
            power_on_hours: None,
            remaining_life_percent: None,
            media_errors: Some(3),
        };
        let value = disk_health_json(&disk);
        assert_eq!(value["type"], "SSD");
        assert_eq!(value["healthStatus"], "Healthy");
        assert!(value["readErrors"].is_null());
        assert_eq!(value["smartAttributes"], json!([]));
    }

    #[test]
    fn formats_bytes_and_classifies_admin_failures() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert!(requires_administrator("Access denied"));
        assert!(requires_administrator("需要管理员权限"));
        assert!(!requires_administrator("进程已退出。"));
    }
}
