use serde_json::Value;
use std::collections::{HashMap, HashSet};

const MAX_SMARTCTL_DEVICES: usize = 32;
const MAX_SMARTCTL_CONCURRENCY: usize = 4;
const MAX_SMARTCTL_OUTPUT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SmartctlDiskHealth {
    pub(crate) health_status: Option<String>,
    pub(crate) temperature_c: Option<f64>,
}

pub(crate) fn normalize_serial_number(serial: &str) -> Option<String> {
    let serial = serial.trim();
    (!serial.is_empty()).then(|| serial.to_owned())
}

pub(crate) fn parse_scan_devices(json: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let Some(devices) = value.get("devices").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for name in devices
        .iter()
        .filter_map(|device| device.get("name").and_then(Value::as_str))
    {
        if !is_safe_device_name(name) {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if seen.insert(key) {
            names.push(name.to_owned());
            if names.len() == MAX_SMARTCTL_DEVICES {
                break;
            }
        }
    }
    names
}

fn is_safe_device_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_./,:\\-".contains(&byte))
}

pub(crate) fn parse_device_report(json: &str) -> Option<(String, SmartctlDiskHealth)> {
    let value = serde_json::from_str::<Value>(json).ok()?;
    let serial = value.get("serial_number")?.as_str()?;
    if serial.is_empty() {
        return None;
    }

    let health_status = value
        .get("smart_status")
        .and_then(|status| status.get("passed"))
        .and_then(Value::as_bool)
        .map(|passed| {
            if passed {
                "Ok".to_owned()
            } else {
                "Predicted Failure".to_owned()
            }
        })
        .or_else(|| Some("unknown".to_owned()));
    let temperature_c = value
        .get("temperature")
        .and_then(|temperature| temperature.get("current"))
        .and_then(Value::as_f64)
        .filter(|temperature| temperature.is_finite() && *temperature != 0.0);

    Some((
        serial.to_owned(),
        SmartctlDiskHealth {
            health_status,
            temperature_c,
        },
    ))
}

#[cfg(windows)]
pub(crate) fn collect_smartctl_health(
    serial_numbers: &[Option<String>],
) -> HashMap<String, SmartctlDiskHealth> {
    use std::time::{Duration, Instant};

    const SCAN_TIMEOUT: Duration = Duration::from_secs(3);
    const TOTAL_DEVICE_BUDGET: Duration = Duration::from_secs(30);
    const DEVICE_TIMEOUT: Duration = Duration::from_secs(3);

    let wanted_serials = serial_numbers
        .iter()
        .filter_map(|serial| serial.as_deref().and_then(normalize_serial_number))
        .collect::<HashSet<_>>();
    if wanted_serials.is_empty() {
        return HashMap::new();
    }
    let Some(executable) = resolve_smartctl_executable() else {
        return HashMap::new();
    };
    let Some(scan_output) = run_smartctl(&executable, &["--scan", "-j"], SCAN_TIMEOUT) else {
        return HashMap::new();
    };
    let Ok(scan_json) = std::str::from_utf8(&scan_output) else {
        return HashMap::new();
    };

    let devices = parse_scan_devices(scan_json);
    let deadline = Instant::now() + TOTAL_DEVICE_BUDGET;
    let mut health_by_serial = HashMap::new();
    for batch in devices.chunks(MAX_SMARTCTL_CONCURRENCY) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let timeout = remaining.min(DEVICE_TIMEOUT);
        let reports = std::thread::scope(|scope| {
            let workers = batch
                .iter()
                .map(|device| {
                    let executable = executable.as_path();
                    let device = device.as_str();
                    scope.spawn(move || {
                        let report = run_smartctl(executable, &["-j", "-a", device], timeout)?;
                        let report_json = std::str::from_utf8(&report).ok()?;
                        parse_device_report(report_json)
                    })
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .filter_map(|worker| worker.join().ok().flatten())
                .collect::<Vec<_>>()
        });
        for (serial, health) in reports {
            if wanted_serials.contains(&serial) {
                health_by_serial.insert(serial, health);
            }
        }
    }
    health_by_serial
}

#[cfg(windows)]
fn resolve_smartctl_executable() -> Option<std::path::PathBuf> {
    use std::{env, fs};

    let current_directory = env::current_dir().ok()?.canonicalize().ok()?;
    let search_path = env::var_os("PATH")?;
    for directory in env::split_paths(&search_path) {
        if !directory.is_absolute() {
            continue;
        }
        let Ok(directory) = directory.canonicalize() else {
            continue;
        };
        if directory == current_directory {
            continue;
        }
        let candidate = directory.join("smartctl.exe");
        let Ok(metadata) = fs::symlink_metadata(&candidate) else {
            continue;
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        if let Ok(executable) = candidate.canonicalize() {
            return Some(executable);
        }
    }
    None
}

#[cfg(windows)]
fn run_smartctl(
    executable: &std::path::Path,
    arguments: &[&str],
    timeout: std::time::Duration,
) -> Option<Vec<u8>> {
    use std::{
        io::Read,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        thread,
        time::Instant,
    };

    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000);
    let mut child = command.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut reader = stdout;
        let mut output = Vec::new();
        let mut buffer = [0u8; 8192];
        let mut exceeded_limit = false;
        loop {
            let count = reader.read(&mut buffer).ok()?;
            if count == 0 {
                break;
            }
            if output.len().saturating_add(count) <= MAX_SMARTCTL_OUTPUT_BYTES {
                output.extend_from_slice(&buffer[..count]);
            } else {
                exceeded_limit = true;
            }
        }
        (!exceeded_limit).then_some(output)
    });

    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_status)) => break,
            Ok(None) if started.elapsed() < timeout => {
                thread::sleep(std::time::Duration::from_millis(50))
            }
            Ok(None) | Err(_) => {
                terminate_smartctl_process_tree(&mut child);
                let _ = collect_reader(reader);
                return None;
            }
        }
    }
    collect_reader(reader)
}

#[cfg(windows)]
fn collect_reader(reader: std::thread::JoinHandle<Option<Vec<u8>>>) -> Option<Vec<u8>> {
    use std::time::{Duration, Instant};

    let deadline = Instant::now() + Duration::from_secs(2);
    while !reader.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    reader
        .is_finished()
        .then(|| reader.join().ok().flatten())
        .flatten()
}

#[cfg(windows)]
fn terminate_smartctl_process_tree(child: &mut std::process::Child) {
    use std::{
        env, fs,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    let process_id = child.id().to_string();
    if let Some(taskkill) = env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .map(|root| root.join("System32").join("taskkill.exe"))
        .filter(|path| {
            fs::symlink_metadata(path)
                .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
        })
        .and_then(|path| path.canonicalize().ok())
    {
        if let Ok(mut killer) = Command::new(taskkill)
            .args(["/PID", &process_id, "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
        {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match killer.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(25))
                    }
                    Ok(None) | Err(_) => {
                        let _ = killer.kill();
                        break;
                    }
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::{normalize_serial_number, parse_device_report, parse_scan_devices};

    #[test]
    fn smartctl_scan_accepts_only_bounded_device_names_and_deduplicates() {
        let json = serde_json::json!({
            "devices": [
                { "name": "\\\\.\\PhysicalDrive0" },
                { "name": "\\\\.\\PhysicalDrive0" },
                { "name": "-j" },
                { "name": "device with spaces" },
                { "name": "D:\\disk,0" },
                { "name": "x".repeat(257) },
                { "name": 4 }
            ]
        });

        assert_eq!(
            parse_scan_devices(&json.to_string()),
            vec!["\\\\.\\PhysicalDrive0", "D:\\disk,0"]
        );

        let many_devices = serde_json::json!({
            "devices": (0..40)
                .map(|index| serde_json::json!({ "name": format!("\\\\.\\PhysicalDrive{index}") }))
                .collect::<Vec<_>>()
        });
        assert_eq!(parse_scan_devices(&many_devices.to_string()).len(), 32);
    }

    #[test]
    fn smartctl_report_maps_pass_fail_and_temperature_by_serial() {
        let (serial, passed) = parse_device_report(
            r#"{"serial_number":"  disk-001 ","smart_status":{"passed":true},"temperature":{"current":41}}"#,
        )
        .expect("valid SMART report");
        assert_eq!(serial, "  disk-001 ");
        assert_eq!(passed.health_status.as_deref(), Some("Ok"));
        assert_eq!(passed.temperature_c, Some(41.0));

        let (_, failed) = parse_device_report(
            r#"{"serial_number":"disk-002","smart_status":{"passed":false},"temperature":{"current":0}}"#,
        )
        .expect("valid failure report");
        assert_eq!(failed.health_status.as_deref(), Some("Predicted Failure"));
        assert_eq!(failed.temperature_c, None);
    }

    #[test]
    fn smartctl_missing_or_invalid_fields_keep_unknown_status() {
        let (_, health) = parse_device_report(
            r#"{"serial_number":"disk-003","smart_status":{},"temperature":{"current":"hot"}}"#,
        )
        .expect("serial is sufficient for matching");
        assert_eq!(health.health_status.as_deref(), Some("unknown"));
        assert_eq!(health.temperature_c, None);
        assert_eq!(
            parse_device_report(r#"{"smart_status":{"passed":true}}"#),
            None
        );
        assert_eq!(normalize_serial_number(" \t "), None);
    }
}
