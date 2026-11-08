use crate::platform;
use std::collections::BTreeMap;
use std::process::Command;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Port {
    pub name: String,
    pub version: String,
    pub active: bool,
    pub update: Option<String>,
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
}
