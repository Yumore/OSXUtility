use crate::{linux_packages, platform};
use linux_packages::Manager;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct SearchResult {
    pub name: String,
    pub summary: String,
    pub source: String,
    pub installable: bool,
}

#[derive(Clone, Copy)]
enum SearchManager {
    Apt,
    Dnf,
    Pacman,
    Zypper,
}

impl SearchManager {
    fn label(self) -> &'static str {
        match self {
            Self::Apt => "APT",
            Self::Dnf => "DNF",
            Self::Pacman => "Pacman",
            Self::Zypper => "Zypper",
        }
    }
}

pub fn search(input: &str) -> Result<Vec<SearchResult>, String> {
    let query = input.trim();
    if query.is_empty()
        || query.len() > 64
        || query.starts_with('-')
        || !query
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b" _-".contains(&byte))
    {
        return Err("Enter a package search term of 1–64 letters, numbers, or spaces.".to_owned());
    }
    let (manager, executable) = available_search_manager()
        .ok_or_else(|| "No supported Linux package catalog search tool found.".to_owned())?;
    search_with(manager, &executable, query)
}

fn available_search_manager() -> Option<(SearchManager, PathBuf)> {
    if !cfg!(target_os = "linux") {
        return None;
    }

    let installed_manager = linux_packages::available_manager().map(|(manager, _)| manager);
    let preferred = match installed_manager {
        Some(Manager::Dpkg) => SearchManager::Apt,
        Some(Manager::Rpm) => SearchManager::Dnf,
        Some(Manager::Pacman) => SearchManager::Pacman,
        None => SearchManager::Zypper,
    };
    search_executable(preferred)
        .map(|executable| (preferred, executable))
        .or_else(|| {
            search_executable(SearchManager::Zypper)
                .map(|executable| (SearchManager::Zypper, executable))
        })
}

fn search_executable(manager: SearchManager) -> Option<PathBuf> {
    match manager {
        SearchManager::Apt => platform::find_executable("apt-cache", &["/usr/bin/apt-cache"]),
        SearchManager::Dnf => platform::find_executable("dnf", &["/usr/bin/dnf"]),
        SearchManager::Pacman => platform::find_executable("pacman", &["/usr/bin/pacman"]),
        SearchManager::Zypper => platform::find_executable("zypper", &["/usr/bin/zypper"]),
    }
}

fn search_with(
    manager: SearchManager,
    executable: &Path,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    let arguments: Vec<&str> = match manager {
        SearchManager::Apt => vec!["search", "--names-only", query],
        SearchManager::Dnf => vec!["-C", "search", query],
        SearchManager::Pacman => vec!["-Ss", query],
        SearchManager::Zypper => vec![
            "--non-interactive",
            "--no-refresh",
            "--ignore-unknown",
            "search",
            query,
        ],
    };
    let mut command = Command::new(executable);
    command.args(arguments);
    if matches!(manager, SearchManager::Zypper) {
        command.env("LC_ALL", "C");
    }
    let output = command
        .output()
        .map_err(|error| format!("Could not search {} packages: {error}", manager.label()))?;
    if output.stdout.len() > 4_000_000 || output.stderr.len() > 4_000_000 {
        return Err("Linux package search returned too much data.".to_owned());
    }
    if !output.status.success() {
        return Err(format!(
            "{} package search failed: {}",
            manager.label(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(match manager {
        SearchManager::Apt => parse(&stdout, Manager::Dpkg),
        SearchManager::Dnf => parse(&stdout, Manager::Rpm),
        SearchManager::Pacman => parse(&stdout, Manager::Pacman),
        SearchManager::Zypper => parse_zypper(&stdout),
    })
}

fn parse(output: &str, manager: Manager) -> Vec<SearchResult> {
    let mut results: Vec<SearchResult> = Vec::new();
    for line in output.lines() {
        let parsed = match manager {
            Manager::Dpkg => line
                .split_once(" - ")
                .map(|(name, summary)| (name.to_owned(), summary.to_owned(), "APT".to_owned())),
            Manager::Rpm => line.split_once(" : ").map(|(name, summary)| {
                (
                    name.trim().to_owned(),
                    summary.trim().to_owned(),
                    "DNF".to_owned(),
                )
            }),
            Manager::Pacman if line.starts_with(char::is_whitespace) => {
                if let Some(last) = results.last_mut() {
                    if last.summary.is_empty() {
                        last.summary = line.trim().to_owned();
                    }
                }
                None
            }
            Manager::Pacman => line.split_whitespace().next().and_then(|name| {
                name.split_once('/').map(|(repository, name)| {
                    (name.to_owned(), String::new(), repository.to_owned())
                })
            }),
        };
        if let Some((name, summary, source)) = parsed {
            if valid_name(&name) {
                results.push(SearchResult {
                    name,
                    summary,
                    source,
                    installable: true,
                });
                if results.len() >= 200 {
                    break;
                }
            }
        }
    }
    results
}

fn parse_zypper(output: &str) -> Vec<SearchResult> {
    let mut results = Vec::new();
    let mut header_found = false;
    for line in output.lines() {
        let fields: Vec<_> = line.split('|').map(str::trim).collect();
        if !header_found {
            header_found = fields.iter().any(|field| *field == "Name")
                && fields.iter().any(|field| *field == "Summary");
            continue;
        }
        if fields.len() < 3 {
            continue;
        }
        let name = fields[1];
        if !valid_name(name) {
            continue;
        }
        results.push(SearchResult {
            name: name.to_owned(),
            summary: fields[2].chars().take(512).collect(),
            source: "Zypper".to_owned(),
            installable: false,
        });
        if results.len() >= 200 {
            break;
        }
    }
    results
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_three_linux_catalog_formats() {
        let apt = parse("curl - command line transfer tool\n", Manager::Dpkg);
        assert_eq!(apt[0].name, "curl");
        let dnf = parse("curl.x86_64 : Command line tool\n", Manager::Rpm);
        assert_eq!(dnf[0].source, "DNF");
        let pacman = parse(
            "core/curl 8.0-1 [installed]\n    command line transfer tool\n",
            Manager::Pacman,
        );
        assert_eq!(pacman[0].name, "curl");
        assert_eq!(pacman[0].summary, "command line transfer tool");
    }

    #[cfg(unix)]
    #[test]
    fn invokes_each_catalog_tool_with_separate_query_argument() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!(
            "osxutility-linux-search-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let script = root.join("search");
        fs::write(
            &script,
            "#!/bin/sh\ncase \"$1 $2 $3\" in\n  'search --names-only curl') echo 'curl - transfer tool' ;;\n  '-C search curl') echo 'curl.x86_64 : transfer tool' ;;\n  '-Ss curl ') echo 'core/curl 8.0' ;;\n  *) exit 9 ;;\nesac\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        for manager in [
            SearchManager::Apt,
            SearchManager::Dnf,
            SearchManager::Pacman,
        ] {
            assert_eq!(search_with(manager, &script, "curl").unwrap().len(), 1);
        }
        fs::remove_dir_all(root).unwrap();
    }
}
