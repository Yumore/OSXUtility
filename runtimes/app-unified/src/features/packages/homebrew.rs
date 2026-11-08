use crate::platform;
use std::process::Command;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageKind {
    Formula,
    Cask,
}

impl PackageKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Formula => "Formula",
            Self::Cask => "Cask",
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Self::Formula => "--formula",
            Self::Cask => "--cask",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrewPackage {
    pub name: String,
    pub version: String,
    pub kind: PackageKind,
}

#[derive(Clone)]
pub struct Operation {
    pub name: String,
    pub kind: PackageKind,
    pub action: BrewAction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrewAction {
    Install,
    Upgrade,
    Uninstall,
}

impl BrewAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "Install",
            Self::Upgrade => "Upgrade",
            Self::Uninstall => "Uninstall",
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Upgrade => "upgrade",
            Self::Uninstall => "uninstall",
        }
    }
}

impl Operation {
    pub fn new(action: BrewAction, kind: PackageKind, name: &str) -> Result<Self, String> {
        if !valid_name(name) {
            return Err("Invalid Homebrew package name.".to_owned());
        }
        Ok(Self {
            name: name.to_owned(),
            kind,
            action,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchResult {
    pub name: String,
    pub kind: PackageKind,
}

pub fn search(query: &str) -> Result<Vec<SearchResult>, String> {
    let executable = platform::homebrew_executable()
        .ok_or_else(|| "Homebrew is unavailable on this system.".to_owned())?;
    search_with(&executable, query)
}

fn search_with(executable: &std::path::Path, query: &str) -> Result<Vec<SearchResult>, String> {
    let query = query.trim();
    if query.is_empty()
        || query.len() > 64
        || query.starts_with('-')
        || !query
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-@ ".contains(&byte))
    {
        return Err("Enter a package name to search (letters, numbers, spaces, ._+-@).".to_owned());
    }
    let mut results = Vec::new();
    for kind in [PackageKind::Formula, PackageKind::Cask] {
        let output = brew_command(executable)
            .args(["search", kind.argument(), query])
            .output()
            .map_err(|error| format!("Could not search Homebrew {}s: {error}", kind.label()))?;
        if output.stdout.len() > 4_000_000 || output.stderr.len() > 4_000_000 {
            return Err("Homebrew search returned too much data.".to_owned());
        }
        if !output.status.success() {
            let message = String::from_utf8_lossy(&output.stderr);
            let missing = message.to_ascii_lowercase();
            if !missing.contains("no formula")
                && !missing.contains("no cask")
                && !missing.contains("no results")
            {
                return Err(format!("Homebrew search failed: {}", message.trim()));
            }
            continue;
        }
        results.extend(parse_search(&String::from_utf8_lossy(&output.stdout), kind));
    }
    results.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.kind.label().cmp(right.kind.label()))
    });
    results.dedup();
    results.truncate(100);
    Ok(results)
}

fn parse_search(output: &str, kind: PackageKind) -> Vec<SearchResult> {
    output
        .lines()
        .filter(|line| !line.starts_with("==>"))
        .flat_map(str::split_whitespace)
        .filter(|name| valid_name(name))
        .map(|name| SearchResult {
            name: name.to_owned(),
            kind,
        })
        .collect()
}

pub fn scan() -> Result<Vec<BrewPackage>, String> {
    let executable = platform::homebrew_executable()
        .ok_or_else(|| "Homebrew is unavailable on this system.".to_owned())?;
    scan_with(&executable)
}

fn scan_with(executable: &std::path::Path) -> Result<Vec<BrewPackage>, String> {
    let mut packages = Vec::new();
    for kind in [PackageKind::Cask, PackageKind::Formula] {
        let output = brew_command(&executable)
            .args(["list", kind.argument(), "--versions"])
            .output()
            .map_err(|error| format!("Could not list Homebrew {}s: {error}", kind.label()))?;
        if !output.status.success() {
            return Err(format!(
                "Homebrew {} listing failed: {}",
                kind.label(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        if output.stdout.len() > 4_000_000 {
            return Err("Homebrew inventory returned too much data.".to_owned());
        }
        packages.extend(parse_list(&String::from_utf8_lossy(&output.stdout), kind));
    }
    packages.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.kind.label().cmp(right.kind.label()))
    });
    Ok(packages)
}

pub fn run_operation(operation: &Operation) -> Result<String, String> {
    if !valid_name(&operation.name) {
        return Err("Invalid Homebrew package name.".to_owned());
    }
    let executable = platform::homebrew_executable()
        .ok_or_else(|| "Homebrew is unavailable on this system.".to_owned())?;
    run_operation_with(&executable, operation)
}

fn run_operation_with(
    executable: &std::path::Path,
    operation: &Operation,
) -> Result<String, String> {
    let output = brew_command(&executable)
        .args([
            operation.action.argument(),
            operation.kind.argument(),
            &operation.name,
        ])
        .output()
        .map_err(|error| {
            format!(
                "Could not run Homebrew {}: {error}",
                operation.action.label()
            )
        })?;
    if output.status.success() {
        Ok(format!(
            "{} {} {}.",
            operation.action.label(),
            operation.kind.label(),
            operation.name
        ))
    } else {
        Err(format!(
            "Homebrew {} failed: {}",
            operation.action.label(),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn brew_command(executable: &std::path::Path) -> Command {
    let mut command = Command::new(executable);
    command.env("HOMEBREW_NO_AUTO_UPDATE", "1");
    command.env("HOMEBREW_NO_ANALYTICS", "1");
    command.env("HOMEBREW_NO_ENV_HINTS", "1");
    command.env("HOMEBREW_NO_ASK", "1");
    command.env("NO_COLOR", "1");
    command
}

fn parse_list(output: &str, kind: PackageKind) -> Vec<BrewPackage> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next()?;
            if !valid_name(name) {
                return None;
            }
            Some(BrewPackage {
                name: name.to_owned(),
                version: fields.collect::<Vec<_>>().join(" "),
                kind,
            })
        })
        .collect()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|character| character.is_ascii_alphanumeric() || b"._+-@".contains(&character))
}

#[cfg(test)]
mod tests {
    use super::{parse_list, parse_search, valid_name, PackageKind};

    #[test]
    fn parses_formulae_and_rejects_option_names() {
        let packages = parse_list("foo 1.2 1.3\nbar@2 2.0\n--zap 1\n", PackageKind::Formula);
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].version, "1.2 1.3");
        assert_eq!(packages[1].name, "bar@2");
        assert!(!valid_name("--zap"));
        assert!(!valid_name("foo;rm"));
        assert!(!valid_name("../foo"));
        assert_eq!(
            parse_search("==> Formulae\nfoo bar@2\n", PackageKind::Formula).len(),
            2
        );
    }

    #[cfg(unix)]
    #[test]
    fn invokes_structured_brew_commands() {
        use super::{run_operation_with, scan_with, search_with, BrewAction, Operation};
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!(
            "osxutility-brew-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let script = root.join("brew");
        let log = root.join("calls");
        fs::write(&script, format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\ncase \"$*\" in\n  'list --cask --versions') echo 'sample-cask 1.0' ;;\n  'list --formula --versions') echo 'sample@2 2.0' ;;\n  'search --formula sample') echo 'sample@2' ;;\n  'search --cask sample') echo 'sample-cask' ;;\n  'search --formula formulaonly') echo 'sample@2' ;;\n  'search --cask formulaonly') echo 'Error: No casks found' >&2; exit 1 ;;\n  'install --formula sample@2' | 'upgrade --formula sample@2' | 'uninstall --cask sample-cask') ;;\n  *) exit 9 ;;\nesac\n",
            log.display()
        )).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let packages = scan_with(&script).unwrap();
        assert_eq!(packages.len(), 2);
        let cask = packages
            .iter()
            .find(|package| package.kind == PackageKind::Cask)
            .unwrap();
        let results = search_with(&script, "sample").unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(search_with(&script, "formulaonly").unwrap().len(), 1);
        assert!(search_with(&script, "--unsafe").is_err());
        run_operation_with(
            &script,
            &Operation::new(BrewAction::Install, PackageKind::Formula, "sample@2").unwrap(),
        )
        .unwrap();
        run_operation_with(
            &script,
            &Operation::new(BrewAction::Upgrade, PackageKind::Formula, "sample@2").unwrap(),
        )
        .unwrap();
        run_operation_with(
            &script,
            &Operation::new(BrewAction::Uninstall, cask.kind, &cask.name).unwrap(),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(log).unwrap(),
            "list --cask --versions\nlist --formula --versions\nsearch --formula sample\nsearch --cask sample\nsearch --formula formulaonly\nsearch --cask formulaonly\ninstall --formula sample@2\nupgrade --formula sample@2\nuninstall --cask sample-cask\n"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
