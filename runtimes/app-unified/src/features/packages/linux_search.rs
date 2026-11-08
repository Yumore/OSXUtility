use crate::{linux_packages, platform};
use linux_packages::Manager;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct SearchResult {
    pub name: String,
    pub summary: String,
    pub source: String,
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
    let (manager, _) = linux_packages::available_manager()
        .ok_or_else(|| "No supported Linux package database found.".to_owned())?;
    let executable = search_executable(manager)
        .ok_or_else(|| format!("{} catalog search tool is unavailable.", manager.label()))?;
    search_with(manager, &executable, query)
}

fn search_executable(manager: Manager) -> Option<PathBuf> {
    match manager {
        Manager::Dpkg => platform::find_executable("apt-cache", &["/usr/bin/apt-cache"]),
        Manager::Rpm => platform::find_executable("dnf", &["/usr/bin/dnf"]),
        Manager::Pacman => platform::find_executable("pacman", &["/usr/bin/pacman"]),
    }
}

fn search_with(
    manager: Manager,
    executable: &Path,
    query: &str,
) -> Result<Vec<SearchResult>, String> {
    let arguments: Vec<&str> = match manager {
        Manager::Dpkg => vec!["search", "--names-only", query],
        Manager::Rpm => vec!["-C", "search", query],
        Manager::Pacman => vec!["-Ss", query],
    };
    let output = Command::new(executable)
        .args(arguments)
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
    Ok(parse(&String::from_utf8_lossy(&output.stdout), manager))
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
                });
                if results.len() >= 200 {
                    break;
                }
            }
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
        for manager in [Manager::Dpkg, Manager::Rpm, Manager::Pacman] {
            assert_eq!(search_with(manager, &script, "curl").unwrap().len(), 1);
        }
        fs::remove_dir_all(root).unwrap();
    }
}
