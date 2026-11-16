use crate::platform;
use crate::user_preferences::AppStoreRegion;
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct StoreResult {
    pub id: u64,
    pub name: String,
    pub version: String,
    pub developer: String,
    pub is_free: bool,
}

#[derive(Clone)]
pub struct InstalledStoreApp {
    pub id: u64,
    pub name: String,
    pub version: String,
    pub outdated: bool,
}

pub struct StoreInventory {
    pub apps: Vec<InstalledStoreApp>,
    pub update_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MasAction {
    Get,
    Install,
    Update,
    Uninstall,
}

impl MasAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Get => "Get",
            Self::Install => "Install",
            Self::Update => "Update",
            Self::Uninstall => "Uninstall",
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Install => "install",
            Self::Update => "update",
            Self::Uninstall => "uninstall",
        }
    }
}

#[derive(Clone)]
pub struct MasOperation {
    pub id: u64,
    pub name: String,
    pub action: MasAction,
}

impl MasOperation {
    pub fn new(id: u64, name: &str, action: MasAction) -> Result<Self, String> {
        if id == 0 || name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
            return Err("Invalid App Store operation target.".to_owned());
        }
        Ok(Self {
            id,
            name: name.to_owned(),
            action,
        })
    }
}

pub fn perform(operation: &MasOperation) -> Result<String, String> {
    let result = perform_inner(operation);
    #[cfg(target_os = "macos")]
    match &result {
        Ok(message) => crate::operation_log::record(&format!(
            "[App Store] {} {}: {message}",
            operation.action.label(),
            operation.name
        )),
        Err(error) => crate::operation_log::record(&format!(
            "[App Store] {} {} failed: {error}",
            operation.action.label(),
            operation.name
        )),
    }
    result
}

fn perform_inner(operation: &MasOperation) -> Result<String, String> {
    let operation = MasOperation::new(operation.id, &operation.name, operation.action)?;
    let inventory = scan_installed()?;
    let installed = inventory.apps.iter().find(|app| app.id == operation.id);
    match operation.action {
        MasAction::Get | MasAction::Install if installed.is_some() => {
            return Err("App Store app is already installed; refresh the list.".to_owned());
        }
        MasAction::Update | MasAction::Uninstall if installed.is_none() => {
            return Err("App Store app is no longer installed; refresh the list.".to_owned());
        }
        MasAction::Update => {
            if let Some(error) = inventory.update_error {
                return Err(format!("Could not verify available update: {error}"));
            }
            if !installed.is_some_and(|app| app.outdated) {
                return Err(
                    "App Store app is no longer marked for update; refresh the list.".to_owned(),
                );
            }
        }
        _ => {}
    }
    let mas = platform::mas_executable()
        .ok_or_else(|| "mas is unavailable on this system.".to_owned())?;
    #[cfg(target_os = "macos")]
    {
        use crate::macports::applescript_escape;
        let command = privileged_mas_command(&mas, &operation);
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            applescript_escape(&command)
        );
        let output = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
            .map_err(|error| format!("Could not request administrator access: {error}"))?;
        if output.status.success() {
            Ok(format!(
                "{} {} (App Store ID {}) completed.",
                operation.action.label(),
                operation.name,
                operation.id
            ))
        } else {
            Err(format!(
                "{} {} failed: {}",
                operation.action.label(),
                operation.name,
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = mas;
        Err("App Store operations require macOS.".to_owned())
    }
}

#[cfg(any(target_os = "macos", test))]
fn privileged_mas_command(executable: &Path, operation: &MasOperation) -> String {
    use crate::macports::shell_quote;
    format!(
        "{} {} {} > /dev/null",
        shell_quote(&executable.to_string_lossy()),
        operation.action.argument(),
        operation.id
    )
}

pub fn scan_installed() -> Result<StoreInventory, String> {
    let mas = platform::mas_executable()
        .ok_or_else(|| "mas is unavailable. Install it with MacPorts or Homebrew to read App Store installations.".to_owned())?;
    let listed = run_mas(&mas, "list")?;
    if !listed.status.success() {
        return Err(format!(
            "Could not list installed App Store apps: {}",
            String::from_utf8_lossy(&listed.stderr).trim()
        ));
    }
    let mut apps = parse_mas_list(&String::from_utf8_lossy(&listed.stdout));
    if !listed.stdout.iter().all(u8::is_ascii_whitespace) && apps.is_empty() {
        return Err("mas list output could not be parsed.".to_owned());
    }
    let update_error = match run_mas(&mas, "outdated") {
        Ok(output) if output.status.success() => {
            let outdated = parse_mas_list(&String::from_utf8_lossy(&output.stdout));
            if !output.stdout.iter().all(u8::is_ascii_whitespace) && outdated.is_empty() {
                Some("mas outdated output could not be parsed.".to_owned())
            } else {
                for app in &mut apps {
                    app.outdated = outdated.iter().any(|item| item.id == app.id);
                }
                None
            }
        }
        Ok(output) => Some(format!(
            "Could not check App Store updates: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(error) => Some(format!("Could not check App Store updates: {error}")),
    };
    Ok(StoreInventory { apps, update_error })
}

fn run_mas(executable: &Path, subcommand: &str) -> Result<Output, String> {
    let mut child = Command::new(executable)
        .arg(subcommand)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start mas {subcommand}: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not capture mas output.".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Could not capture mas errors.".to_owned())?;
    let output_reader = std::thread::spawn(move || read_limited(stdout));
    let error_reader = std::thread::spawn(move || read_limited(stderr));
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < Duration::from_secs(60) => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = output_reader.join();
                let _ = error_reader.join();
                return Err(format!("mas {subcommand} timed out after 60 seconds."));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = output_reader.join();
                let _ = error_reader.join();
                return Err(format!("Could not wait for mas {subcommand}: {error}"));
            }
        }
    }
    let status = child
        .wait()
        .map_err(|error| format!("Could not finish mas {subcommand}: {error}"))?;
    let (stdout, stdout_exceeded) = output_reader
        .join()
        .map_err(|_| "mas output reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read mas output: {error}"))?;
    let (stderr, stderr_exceeded) = error_reader
        .join()
        .map_err(|_| "mas error reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read mas errors: {error}"))?;
    if stdout_exceeded || stderr_exceeded {
        return Err(format!("mas {subcommand} output exceeded 4 MB."));
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn read_limited(mut input: impl Read) -> std::io::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    let mut exceeded = false;
    let mut buffer = [0_u8; 8192];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = 4_000_000_usize.saturating_sub(bytes.len());
        bytes.extend_from_slice(&buffer[..count.min(remaining)]);
        exceeded |= count > remaining;
    }
    Ok((bytes, exceeded))
}

fn parse_mas_list(output: &str) -> Vec<InstalledStoreApp> {
    output
        .lines()
        .filter_map(|line| {
            let (id, rest) = line.trim().split_once(char::is_whitespace)?;
            if id.len() > 20 || !id.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let id = id.parse::<u64>().ok().filter(|id| *id > 0)?;
            let rest = rest.trim();
            let (name, version) = rest
                .rsplit_once(" (")
                .and_then(|(name, version)| {
                    version.strip_suffix(')').map(|version| (name, version))
                })
                .unwrap_or((rest, ""));
            if name.is_empty() {
                return None;
            }
            Some(InstalledStoreApp {
                id,
                name: name.to_owned(),
                version: version.to_owned(),
                outdated: false,
            })
        })
        .take(10_000)
        .collect()
}

pub fn search(input: &str, region: AppStoreRegion) -> Result<Vec<StoreResult>, String> {
    let query = input.trim();
    if query.is_empty() || query.len() > 100 || query.chars().any(char::is_control) {
        return Err("Enter an App Store search term of 1–100 characters.".to_owned());
    }
    if !cfg!(target_os = "macos") {
        return Err("Mac App Store search requires macOS.".to_owned());
    }
    let curl = platform::curl_executable()
        .ok_or_else(|| "curl is unavailable on this system.".to_owned())?;
    let country = format!("country={}", region.code());
    let output = Command::new(curl)
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "3",
            "--connect-timeout",
            "5",
            "--max-time",
            "15",
            "--max-filesize",
            "4000000",
            "--get",
            "--data-urlencode",
            &format!("term={query}"),
            "--data-urlencode",
            "entity=macSoftware",
            "--data-urlencode",
            "media=software",
            "--data-urlencode",
            country.as_str(),
            "--data-urlencode",
            "limit=40",
            "https://itunes.apple.com/search",
        ])
        .output()
        .map_err(|error| format!("Could not search the Mac App Store: {error}"))?;
    if output.stdout.len() > 4_000_000 || output.stderr.len() > 4_000_000 {
        return Err("App Store response exceeded 4 MB.".to_owned());
    }
    if !output.status.success() {
        return Err(format!(
            "App Store search failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_results(&output.stdout)
}

fn parse_results(bytes: &[u8]) -> Result<Vec<StoreResult>, String> {
    let json: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("Could not parse App Store response: {error}"))?;
    let results = json
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "App Store response has no results list.".to_owned())?;
    let mut parsed = Vec::new();
    for item in results.iter().take(40) {
        if item.get("kind").and_then(Value::as_str) != Some("mac-software") {
            continue;
        }
        let (Some(id), Some(name)) = (
            item.get("trackId").and_then(Value::as_u64),
            item.get("trackName").and_then(Value::as_str),
        ) else {
            continue;
        };
        if id == 0 || name.trim().is_empty() {
            continue;
        }
        parsed.push(StoreResult {
            id,
            name: name.to_owned(),
            version: item
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            developer: item
                .get("artistName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            is_free: item
                .get("formattedPrice")
                .and_then(Value::as_str)
                .is_some_and(|price| price.eq_ignore_ascii_case("free"))
                || item
                    .get("trackPrice")
                    .and_then(Value::as_f64)
                    .is_some_and(|price| price == 0.0),
        });
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mac_app_store_response_and_rejects_missing_results() {
        let result = parse_results(br#"{"resultCount":3,"results":[{"trackId":497799835,"trackName":"Xcode","version":"26.0","artistName":"Apple","kind":"mac-software","formattedPrice":"Free"},{"trackId":12,"trackName":"iPad app","kind":"software"},{"trackName":"incomplete"}]}"#).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, 497799835);
        assert_eq!(result[0].name, "Xcode");
        assert!(result[0].is_free);
        assert!(parse_results(br#"{"resultCount":0}"#).is_err());
    }

    #[test]
    fn parses_mas_list_with_spaces_and_versions() {
        let apps =
            parse_mas_list("497799835 Xcode (26.0)\n409183694 Keynote (14.2)\ninvalid row\n");
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].id, 497799835);
        assert_eq!(apps[0].name, "Xcode");
        assert_eq!(apps[1].version, "14.2");
    }

    #[test]
    fn mas_operation_command_uses_numeric_id_only() {
        let operation = MasOperation::new(497799835, "Xcode", MasAction::Update).unwrap();
        assert_eq!(
            privileged_mas_command(Path::new("/opt/local/bin/mas"), &operation),
            "'/opt/local/bin/mas' update 497799835 > /dev/null"
        );
        let get = MasOperation::new(497799835, "Xcode", MasAction::Get).unwrap();
        assert_eq!(
            privileged_mas_command(Path::new("/opt/local/bin/mas"), &get),
            "'/opt/local/bin/mas' get 497799835 > /dev/null"
        );
        assert!(MasOperation::new(0, "Xcode", MasAction::Uninstall).is_err());
        assert!(MasOperation::new(1, "Xcode\n", MasAction::Uninstall).is_err());
    }
}
