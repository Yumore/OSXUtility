use crate::platform;
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

pub const MAX_INSTALL_QUEUE_ITEMS: usize = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortAction {
    Install,
    Uninstall,
    Upgrade,
}

impl PortAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "Install",
            Self::Uninstall => "Uninstall",
            Self::Upgrade => "Upgrade",
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Uninstall => "uninstall",
            Self::Upgrade => "upgrade",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortOperation {
    pub action: PortAction,
    pub name: String,
}

impl PortOperation {
    pub fn new(action: PortAction, name: &str) -> Result<Self, String> {
        if !valid_port_name(name) || name.len() > 128 || name.starts_with('-') {
            return Err("Invalid MacPorts port name.".to_owned());
        }
        Ok(Self {
            action,
            name: name.to_owned(),
        })
    }
}

pub fn perform(operation: &PortOperation) -> Result<String, String> {
    let operation = PortOperation::new(operation.action, &operation.name)?;
    let executable = platform::macports_executable()
        .ok_or_else(|| "MacPorts is unavailable on this system.".to_owned())?;
    #[cfg(target_os = "macos")]
    {
        let result = (|| {
            let command = privileged_port_command(&executable, &operation);
            let output = crate::macports_credentials::run_privileged_command(&command)?;
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if output.status.success() {
                if operation.action == PortAction::Uninstall {
                    return match stdout.as_str() {
                        "OSXUTILITY_CACHE_CLEAN_OK" => Ok(format!(
                            "Uninstalled {} and cleared its MacPorts cache.",
                            operation.name
                        )),
                        "OSXUTILITY_CACHE_CLEAN_FAILED" => Err(format!(
                            "Uninstalled {}, but MacPorts cache cleanup failed.",
                            operation.name
                        )),
                        _ => Err(format!(
                            "Uninstalled {}, but cache cleanup status could not be verified.",
                            operation.name
                        )),
                    };
                }
                Ok(if stdout.is_empty() {
                    format!("{} {} completed.", operation.action.label(), operation.name)
                } else {
                    stdout
                })
            } else {
                Err(format!(
                    "{} {} failed: {}",
                    operation.action.label(),
                    operation.name,
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        })();
        record_operation_result(
            &format!("{} {}", operation.action.label(), operation.name),
            &result,
        );
        result
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = executable;
        Err("MacPorts operations require macOS.".to_owned())
    }
}

pub fn perform_install_queue(names: &[String]) -> Result<String, String> {
    let unique = names.iter().collect::<BTreeSet<_>>();
    if names.is_empty()
        || names.len() > MAX_INSTALL_QUEUE_ITEMS
        || unique.len() != names.len()
        || names
            .iter()
            .any(|name| PortOperation::new(PortAction::Install, name).is_err())
    {
        return Err(format!(
            "MacPorts install queue must contain 1–{MAX_INSTALL_QUEUE_ITEMS} distinct valid ports."
        ));
    }
    let inventory = scan()?;
    if names
        .iter()
        .any(|name| inventory.ports.iter().any(|port| port.name == *name))
    {
        return Err(
            "Some queued ports are already installed; refresh before installing.".to_owned(),
        );
    }
    let executable = platform::macports_executable()
        .ok_or_else(|| "MacPorts is unavailable on this system.".to_owned())?;
    #[cfg(target_os = "macos")]
    {
        let result = (|| {
            let command = privileged_install_queue_command(&executable, names);
            let output = crate::macports_credentials::run_privileged_command(&command)?;
            if output.status.success() {
                Ok(format!(
                    "MacPorts install command completed for {} queued ports; verifying inventory.",
                    names.len()
                ))
            } else {
                Err(format!(
                    "MacPorts queue install failed; some ports may already be installed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        })();
        record_operation_result("Install queued ports", &result);
        result
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = executable;
        Err("MacPorts queue installation requires macOS.".to_owned())
    }
}

#[cfg(any(target_os = "macos", test))]
fn privileged_install_queue_command(executable: &std::path::Path, names: &[String]) -> String {
    let arguments = names
        .iter()
        .map(|name| shell_quote(name))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{} install {arguments} > /dev/null",
        shell_quote(&executable.to_string_lossy())
    )
}

#[cfg(any(target_os = "macos", test))]
fn privileged_port_command(executable: &std::path::Path, operation: &PortOperation) -> String {
    let port = shell_quote(&executable.to_string_lossy());
    let name = shell_quote(&operation.name);
    if operation.action == PortAction::Uninstall {
        format!(
            "{port} uninstall {name} > /dev/null && if {port} clean --all {name} > /dev/null; then printf OSXUTILITY_CACHE_CLEAN_OK; else printf OSXUTILITY_CACHE_CLEAN_FAILED; fi"
        )
    } else {
        format!("{port} {} {name}", operation.action.argument())
    }
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn applescript_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Port {
    pub name: String,
    pub version: String,
    pub active: bool,
    pub update: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortBatchUpgrade {
    pub updates: Vec<(String, String)>,
}

impl PortBatchUpgrade {
    pub fn from_ports(ports: &[Port]) -> Result<Self, String> {
        let updates = ports
            .iter()
            .filter_map(|port| {
                port.update
                    .as_ref()
                    .map(|version| (port.name.clone(), version.clone()))
            })
            .collect::<Vec<_>>();
        if updates.is_empty()
            || updates.len() > 500
            || updates
                .iter()
                .any(|(name, _)| name.len() > 128 || !valid_port_name(name))
        {
            return Err("MacPorts batch upgrade must contain 1–500 valid ports.".to_owned());
        }
        Ok(Self { updates })
    }
}

pub fn perform_batch_upgrade(plan: &PortBatchUpgrade) -> Result<String, String> {
    if plan.updates.is_empty() || plan.updates.len() > 500 {
        return Err("Invalid MacPorts batch upgrade plan.".to_owned());
    }
    let current = scan()?;
    if let Some(error) = current.update_error {
        return Err(format!("Could not verify MacPorts updates: {error}"));
    }
    if PortBatchUpgrade::from_ports(&current.ports)? != *plan {
        return Err("MacPorts updates changed since preview; refresh before upgrading.".to_owned());
    }
    let executable = platform::macports_executable()
        .ok_or_else(|| "MacPorts is unavailable on this system.".to_owned())?;
    #[cfg(target_os = "macos")]
    {
        let result = (|| {
            let command = format!(
                "{} upgrade outdated > /dev/null",
                shell_quote(&executable.to_string_lossy())
            );
            let output = crate::macports_credentials::run_privileged_command(&command)?;
            if output.status.success() {
                Ok(format!(
                    "MacPorts batch upgrade completed for {} outdated ports.",
                    plan.updates.len()
                ))
            } else {
                Err(format!(
                    "MacPorts batch upgrade failed; some ports may already have changed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        })();
        record_operation_result("Upgrade outdated ports", &result);
        result
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = executable;
        Err("MacPorts batch upgrade requires macOS.".to_owned())
    }
}

pub fn perform_selfupdate() -> Result<String, String> {
    let executable = platform::macports_executable()
        .ok_or_else(|| "MacPorts is unavailable on this system.".to_owned())?;
    #[cfg(target_os = "macos")]
    {
        let result = (|| {
            let command = format!(
                "{} selfupdate > /dev/null",
                shell_quote(&executable.to_string_lossy())
            );
            let output = crate::macports_credentials::run_privileged_command(&command)?;
            if output.status.success() {
                Ok("MacPorts self-update completed. Refreshing installed ports.".to_owned())
            } else {
                Err(format!(
                    "MacPorts self-update failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        })();
        record_operation_result("Self-update MacPorts", &result);
        result
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = executable;
        Err("MacPorts self-update requires macOS.".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn record_operation_result(action: &str, result: &Result<String, String>) {
    match result {
        Ok(message) => crate::operation_log::record(&format!("[MacPorts] {action}: {message}")),
        Err(error) => crate::operation_log::record(&format!("[MacPorts] {action} failed: {error}")),
    }
}

pub struct Inventory {
    pub ports: Vec<Port>,
    pub update_error: Option<String>,
}

#[derive(Clone)]
pub struct SearchResult {
    pub name: String,
    pub version: String,
    pub category: String,
    pub summary: String,
}

pub fn search(query: &str) -> Result<Vec<SearchResult>, String> {
    let query = query.trim();
    if query.len() < 2 || query.len() > 64 || !valid_port_name(query) {
        return Err("Enter 2–64 port-name characters (letters, digits, . _ + -).".to_owned());
    }
    let executable = platform::macports_executable()
        .ok_or_else(|| "MacPorts is unavailable on this system.".to_owned())?;
    let output = Command::new(executable)
        .args(["search", "--name", "--glob", &format!("*{query}*")])
        .output()
        .map_err(|error| format!("Could not search MacPorts: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "MacPorts search failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() > 4_000_000 {
        return Err("MacPorts search returned too much data.".to_owned());
    }
    Ok(parse_search(&String::from_utf8_lossy(&output.stdout)))
}

pub fn scan() -> Result<Inventory, String> {
    let executable = platform::macports_executable()
        .ok_or_else(|| "MacPorts is unavailable on this system.".to_owned())?;
    let installed = Command::new(&executable)
        .arg("installed")
        .output()
        .map_err(|error| format!("Could not run MacPorts: {error}"))?;
    if !installed.status.success() {
        return Err(format!(
            "MacPorts inventory failed: {}",
            String::from_utf8_lossy(&installed.stderr).trim()
        ));
    }
    let mut ports = parse_installed(&String::from_utf8_lossy(&installed.stdout));
    let update_error = match Command::new(executable).arg("outdated").output() {
        Ok(output) if output.status.success() => {
            let updates = parse_outdated(&String::from_utf8_lossy(&output.stdout));
            for port in &mut ports {
                port.update = updates.get(&port.name).cloned();
            }
            None
        }
        Ok(output) => Some(format!(
            "Update check failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(error) => Some(format!("Could not check updates: {error}")),
    };
    Ok(Inventory {
        ports,
        update_error,
    })
}

fn parse_installed(output: &str) -> Vec<Port> {
    let mut by_name = BTreeMap::<String, Port>::new();
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let (Some(name), Some(version)) = (fields.next(), fields.next()) else {
            continue;
        };
        if !valid_port_name(name) || !version.starts_with('@') || version.len() < 2 {
            continue;
        }
        let active = fields.next() == Some("(active)");
        let candidate = Port {
            name: name.to_owned(),
            version: version.trim_start_matches('@').to_owned(),
            active,
            update: None,
        };
        by_name
            .entry(candidate.name.clone())
            .and_modify(|existing| {
                if candidate.active || !existing.active {
                    *existing = candidate.clone();
                }
            })
            .or_insert(candidate);
    }
    by_name.into_values().collect()
}

fn parse_outdated(output: &str) -> BTreeMap<String, String> {
    let mut updates = BTreeMap::new();
    for line in output.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() >= 4 && valid_port_name(fields[0]) && fields[2] == "<" {
            updates.insert(fields[0].to_owned(), fields[3].to_owned());
        }
    }
    updates
}

fn parse_search(output: &str) -> Vec<SearchResult> {
    let mut results = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some((name, rest)) = trimmed.split_once(" @") {
            if valid_port_name(name) {
                let version = rest.split_whitespace().next().unwrap_or_default();
                let category = rest
                    .split_once('(')
                    .and_then(|(_, tail)| tail.split_once(')'));
                if version.starts_with(|character: char| character.is_ascii_digit()) {
                    let Some((category, _)) = category else {
                        continue;
                    };
                    results.push(SearchResult {
                        name: name.to_owned(),
                        version: version.to_owned(),
                        category: category.to_owned(),
                        summary: String::new(),
                    });
                    if results.len() >= 500 {
                        break;
                    }
                    continue;
                }
            }
        }
        if !trimmed.is_empty() && !trimmed.starts_with("--") {
            if let Some(last) = results.last_mut() {
                if last.summary.is_empty() {
                    last.summary = trimmed.to_owned();
                }
            }
        }
    }
    results
}

fn valid_port_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_prefers_active_version_and_ignores_header() {
        let ports = parse_installed(
            "The following ports are currently installed:\n  aria2 @1.35_0\n  aria2 @1.37_7 (active)\n  rust @1.95_0 (active)\n",
        );
        assert_eq!(ports.len(), 2);
        assert_eq!(ports[0].name, "aria2");
        assert_eq!(ports[0].version, "1.37_7");
        assert!(ports[0].active);
    }

    #[test]
    fn outdated_parses_only_version_rows() {
        let updates = parse_outdated(
            "The following installed ports are outdated:\naria2 1.35_0 < 1.37_7\nNo updates\n",
        );
        assert_eq!(updates.get("aria2").map(String::as_str), Some("1.37_7"));
        assert_eq!(updates.len(), 1);
    }

    #[test]
    fn search_parses_description_after_port_header() {
        let results = parse_search(
            "aria2 @1.37.0_7 (net)\ndownload utility with resuming and segmented downloading\nsupports @an-option in its configuration\n\n",
        );
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "aria2");
        assert_eq!(results[0].version, "1.37.0_7");
        assert_eq!(results[0].category, "net");
        assert!(results[0].summary.contains("segmented"));
    }

    #[test]
    fn operation_rejects_options_and_shell_metacharacters() {
        assert!(PortOperation::new(PortAction::Install, "aria2").is_ok());
        for name in ["-f", "aria2;id", "aria2 name", "'aria2'", ""] {
            assert!(PortOperation::new(PortAction::Install, name).is_err());
        }
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
        assert_eq!(applescript_escape("a\\\"b"), "a\\\\\\\"b");
        let command = privileged_port_command(
            std::path::Path::new("/opt/local/bin/port"),
            &PortOperation::new(PortAction::Uninstall, "aria2").unwrap(),
        );
        assert!(command.contains("uninstall 'aria2' > /dev/null && if"));
        assert!(command.contains("clean --all 'aria2' > /dev/null"));
        assert!(!privileged_port_command(
            std::path::Path::new("/opt/local/bin/port"),
            &PortOperation::new(PortAction::Install, "aria2").unwrap()
        )
        .contains("clean --all"));
    }

    #[test]
    fn batch_upgrade_requires_same_outdated_ports() {
        let mut ports = parse_installed("aria2 @1.35_0 (active)\nrust @1.95_0 (active)\n");
        ports[0].update = Some("1.37_7".to_owned());
        let plan = PortBatchUpgrade::from_ports(&ports).unwrap();
        assert_eq!(plan.updates, [("aria2".to_owned(), "1.37_7".to_owned())]);
        ports[0].update = Some("1.38_0".to_owned());
        assert_ne!(PortBatchUpgrade::from_ports(&ports).unwrap(), plan);
    }

    #[test]
    fn install_queue_rejects_duplicates_and_quotes_each_port() {
        let duplicate = vec!["aria2".to_owned(), "aria2".to_owned()];
        assert!(perform_install_queue(&duplicate).is_err());
        let invalid = vec!["aria2;id".to_owned()];
        assert!(perform_install_queue(&invalid).is_err());
        let command = privileged_install_queue_command(
            std::path::Path::new("/opt/local/bin/port"),
            &["aria2".to_owned(), "wget".to_owned()],
        );
        assert_eq!(
            command,
            "'/opt/local/bin/port' install 'aria2' 'wget' > /dev/null"
        );
    }
}
