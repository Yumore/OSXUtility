use crate::platform;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Manager {
    Dpkg,
    Rpm,
    Pacman,
}

impl Manager {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dpkg => "dpkg",
            Self::Rpm => "RPM",
            Self::Pacman => "Pacman",
        }
    }

    fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::Dpkg => &[
                "-W",
                "-f=${binary:Package}\t${Version}\t${db:Status-Status}\n",
            ],
            Self::Rpm => &["-qa", "--queryformat", "%{NAME}\t%{VERSION}-%{RELEASE}\n"],
            Self::Pacman => &["-Q"],
        }
    }
}

pub struct Package {
    pub name: String,
    pub version: String,
}

pub struct Inventory {
    pub manager: Manager,
    pub packages: Vec<Package>,
}

pub fn available_manager() -> Option<(Manager, PathBuf)> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    [
        (Manager::Dpkg, "dpkg-query"),
        (Manager::Rpm, "rpm"),
        (Manager::Pacman, "pacman"),
    ]
    .into_iter()
    .find_map(|(manager, name)| platform::find_executable(name, &[]).map(|path| (manager, path)))
}

pub fn scan() -> Result<Inventory, String> {
    let (manager, executable) = available_manager()
        .ok_or_else(|| "No supported Linux package database found.".to_owned())?;
    scan_with(manager, &executable)
}

fn scan_with(manager: Manager, executable: &Path) -> Result<Inventory, String> {
    let output = Command::new(executable)
        .args(manager.arguments())
        .output()
        .map_err(|error| format!("Could not query {} packages: {error}", manager.label()))?;
    if !output.status.success() {
        return Err(format!(
            "{} package query failed: {}",
            manager.label(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() > 8_000_000 {
        return Err("Linux package inventory returned too much data.".to_owned());
    }
    let mut packages = parse(&String::from_utf8_lossy(&output.stdout), manager);
    packages.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Inventory { manager, packages })
}

fn parse(output: &str, manager: Manager) -> Vec<Package> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next()?;
            let version = fields.next()?;
            if manager == Manager::Dpkg && fields.next()? != "installed" {
                return None;
            }
            if name.is_empty()
                || name.len() > 128
                || version.is_empty()
                || version.len() > 128
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._+-:@".contains(&byte))
            {
                return None;
            }
            Some(Package {
                name: name.to_owned(),
                version: version.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{parse, Manager};

    #[test]
    fn parses_installed_packages_for_three_managers() {
        let debian = parse(
            "curl:amd64 8.0 installed\nold 1 config-files\n",
            Manager::Dpkg,
        );
        assert_eq!(debian.len(), 1);
        assert_eq!(debian[0].name, "curl:amd64");
        assert_eq!(debian[0].version, "8.0");
        let rpm = parse("curl\t8.0-1\n", Manager::Rpm);
        assert_eq!(rpm.len(), 1);
        assert_eq!(rpm[0].version, "8.0-1");
        let pacman = parse("curl 8.0-1\n", Manager::Pacman);
        assert_eq!(pacman.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn invokes_manager_specific_query() {
        use super::scan_with;
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let root =
            std::env::temp_dir().join(format!("osxutility-linux-packages-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let script = root.join("query");
        fs::write(
            &script,
            "#!/bin/sh\ncase \"$1\" in\n  -W) echo 'curl:amd64 8.0 installed' ;;\n  -qa) echo 'curl 8.0-1' ;;\n  -Q) echo 'curl 8.0-1' ;;\n  *) exit 9 ;;\nesac\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        for manager in [Manager::Dpkg, Manager::Rpm, Manager::Pacman] {
            assert_eq!(scan_with(manager, &script).unwrap().packages.len(), 1);
        }
        fs::remove_dir_all(root).unwrap();
    }
}
