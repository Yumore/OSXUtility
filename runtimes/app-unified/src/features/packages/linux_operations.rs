use crate::{linux_packages, platform};
use linux_packages::Manager;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

const OUTPUT_LIMIT: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Install,
    Upgrade,
    Remove,
    UpgradeAll,
}

impl Action {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Install => "Install",
            Self::Upgrade => "Upgrade",
            Self::Remove => "Remove",
            Self::UpgradeAll => "Upgrade system",
        }
    }
}

#[derive(Clone)]
pub(super) struct Operation {
    pub manager: Manager,
    pub action: Action,
    pub name: String,
}

impl Operation {
    pub(super) fn new(manager: Manager, action: Action, name: &str) -> Result<Self, String> {
        if action == Action::UpgradeAll && manager == Manager::Pacman && name.is_empty() {
            return Ok(Self {
                manager,
                action,
                name: String::new(),
            });
        }
        if action == Action::UpgradeAll
            || (action == Action::Upgrade && manager == Manager::Pacman)
            || !valid_name(name, manager)
        {
            return Err("Unsupported or invalid Linux package operation.".into());
        }
        Ok(Self {
            manager,
            action,
            name: name.to_owned(),
        })
    }

    pub(super) fn summary(&self) -> String {
        if self.action == Action::UpgradeAll {
            "Upgrade all Arch Linux packages and synchronize the package database".into()
        } else {
            format!(
                "{} {} with {}",
                self.action.label(),
                self.name,
                self.manager.label()
            )
        }
    }

    pub(super) fn execute(&self) -> Result<String, String> {
        let (manager, _) =
            linux_packages::available_manager().ok_or("Linux package database is unavailable.")?;
        if manager != self.manager {
            return Err("Package manager changed; refresh the package list.".into());
        }
        let inventory = linux_packages::scan()?;
        let old_version = inventory
            .packages
            .iter()
            .find(|package| self.matches_inventory_name(&package.name))
            .map(|package| package.version.clone());
        match self.action {
            Action::Install if old_version.is_some() => {
                return Err("Package is already installed; refresh the list.".into())
            }
            Action::Upgrade | Action::Remove if old_version.is_none() => {
                return Err("Package is no longer installed; refresh the list.".into())
            }
            _ => {}
        }
        let pkexec =
            platform::pkexec_executable().ok_or("pkexec is required for Linux package changes.")?;
        let tool_name = match manager {
            Manager::Dpkg => "apt-get",
            Manager::Rpm => "dnf",
            Manager::Pacman => "pacman",
        };
        let tool = platform::find_executable(tool_name, &[])
            .ok_or_else(|| format!("{tool_name} is unavailable."))?;
        let arguments = self.arguments();
        let output = run_bounded(&pkexec, &tool, &arguments)?;
        if !output.success {
            return Err(format!("{} failed: {}", self.summary(), output.detail));
        }
        let refreshed = linux_packages::scan().map_err(|error| {
            format!("Package command succeeded, but inventory verification failed: {error}")
        })?;
        let new_version = refreshed
            .packages
            .iter()
            .find(|package| self.matches_inventory_name(&package.name))
            .map(|package| package.version.clone());
        match self.action {
            Action::Install if new_version.is_none() => Err(format!(
                "Install command completed, but {} is not in the installed database.",
                self.name
            )),
            Action::Remove if new_version.is_some() => Err(format!(
                "Remove command completed, but {} is still installed.",
                self.name
            )),
            Action::Upgrade if new_version.is_none() => Err(format!(
                "Upgrade command completed, but {} is no longer installed.",
                self.name
            )),
            Action::Upgrade if old_version == new_version => Ok(format!(
                "{} is installed at {}; no newer version was applied.",
                self.name,
                new_version.unwrap_or_default()
            )),
            Action::UpgradeAll => {
                Ok("System upgrade command completed; installed package list refreshed.".into())
            }
            _ => Ok(format!(
                "{} completed; installed package list refreshed.",
                self.summary()
            )),
        }
    }

    fn arguments(&self) -> Vec<String> {
        let name = self.name.clone();
        match (self.manager, self.action) {
            (Manager::Dpkg, Action::Install) => vec!["install", "--assume-yes", &name],
            (Manager::Dpkg, Action::Upgrade) => {
                vec!["install", "--only-upgrade", "--assume-yes", &name]
            }
            (Manager::Dpkg, Action::Remove) => vec!["remove", "--assume-yes", &name],
            (Manager::Rpm, Action::Install) => vec!["-y", "install", &name],
            (Manager::Rpm, Action::Upgrade) => vec!["-y", "upgrade", &name],
            (Manager::Rpm, Action::Remove) => vec!["-y", "remove", &name],
            (Manager::Pacman, Action::Install) => vec!["-S", "--noconfirm", "--needed", &name],
            (Manager::Pacman, Action::Remove) => vec!["-R", "--noconfirm", &name],
            (Manager::Pacman, Action::UpgradeAll) => vec!["-Syu", "--noconfirm"],
            _ => unreachable!("validated operation"),
        }
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn matches_inventory_name(&self, installed: &str) -> bool {
        if self.name == installed {
            return true;
        }
        match self.manager {
            Manager::Dpkg => {
                !self.name.contains(':')
                    && installed
                        .split_once(':')
                        .is_some_and(|(name, _)| name == self.name)
            }
            Manager::Rpm => self.name.rsplit_once('.').is_some_and(|(name, arch)| {
                name == installed
                    && matches!(
                        arch,
                        "x86_64" | "aarch64" | "noarch" | "i686" | "ppc64le" | "s390x" | "armv7hl"
                    )
            }),
            Manager::Pacman => false,
        }
    }
}

fn valid_name(name: &str, manager: Manager) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('-')
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || b"._+-".contains(&byte)
                || (manager == Manager::Dpkg && byte == b':')
        })
}

struct CommandOutput {
    success: bool,
    detail: String,
}

fn run_bounded(pkexec: &Path, tool: &Path, arguments: &[String]) -> Result<CommandOutput, String> {
    // A package transaction may still own the system package database. Never kill it on timeout.
    static ACTIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let helper = pkexec.to_owned();
    let tool = tool.to_owned();
    let args = arguments.to_vec();
    wait_for_package_result(std::time::Duration::from_secs(30 * 60), move || {
        let _guard = ACTIVE.try_lock().map_err(|_| {
            "A package transaction is still running. Check its status before retrying."
        })?;
        run_transaction(&helper, &tool, &args)
    })
}

fn wait_for_package_result(
    timeout: std::time::Duration,
    run: impl FnOnce() -> Result<CommandOutput, String> + Send + 'static,
) -> Result<CommandOutput, String> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(run());
    });
    receiver.recv_timeout(timeout).map_err(|_| "Package operation status unknown. Check the running process and refresh inventory before retrying.")?
}

#[test]
fn package_timeout_does_not_interrupt_transaction() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let result = wait_for_package_result(std::time::Duration::from_millis(5), move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        sender.send(()).unwrap();
        Err("stub".into())
    });
    assert!(result.err().unwrap().contains("status unknown"));
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
}

fn run_transaction(
    pkexec: &Path,
    tool: &Path,
    arguments: &[String],
) -> Result<CommandOutput, String> {
    let mut child = Command::new(pkexec)
        .arg(tool)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not request administrator authorization: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Could not read package manager output.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Could not read package manager errors.")?;
    let output_reader = std::thread::spawn(move || read_limited(stdout));
    let error_reader = std::thread::spawn(move || read_limited(stderr));
    let status = child
        .wait()
        .map_err(|error| format!("Could not wait for package manager: {error}"))?;
    let (out, out_truncated) = output_reader
        .join()
        .map_err(|_| "Package output reader stopped unexpectedly.")?
        .map_err(|e| e.to_string())?;
    let (err, err_truncated) = error_reader
        .join()
        .map_err(|_| "Package error reader stopped unexpectedly.")?
        .map_err(|e| e.to_string())?;
    if out_truncated || err_truncated {
        return Err(
            "Package command output exceeded 2 MiB; refresh inventory to inspect the result."
                .into(),
        );
    }
    let detail = if err.is_empty() { out } else { err };
    Ok(CommandOutput {
        success: status.success(),
        detail: String::from_utf8_lossy(&detail)
            .trim()
            .chars()
            .take(1000)
            .collect(),
    })
}

fn read_limited(mut reader: impl Read) -> std::io::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    let mut exceeded = false;
    let mut buffer = [0u8; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = OUTPUT_LIMIT.saturating_sub(bytes.len());
        bytes.extend_from_slice(&buffer[..count.min(remaining)]);
        if count > remaining {
            exceeded = true;
        }
    }
    Ok((bytes, exceeded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_manager_specific_commands_and_rejects_options() {
        assert_eq!(
            Operation::new(Manager::Dpkg, Action::Upgrade, "curl:amd64")
                .unwrap()
                .arguments(),
            ["install", "--only-upgrade", "--assume-yes", "curl:amd64"]
        );
        assert_eq!(
            Operation::new(Manager::Rpm, Action::Remove, "curl")
                .unwrap()
                .arguments(),
            ["-y", "remove", "curl"]
        );
        assert_eq!(
            Operation::new(Manager::Pacman, Action::UpgradeAll, "")
                .unwrap()
                .arguments(),
            ["-Syu", "--noconfirm"]
        );
        assert!(Operation::new(Manager::Pacman, Action::Upgrade, "curl").is_err());
        assert!(Operation::new(Manager::Dpkg, Action::Install, "-bad").is_err());
        assert!(Operation::new(Manager::Rpm, Action::Install, "bad;touch /tmp/x").is_err());
        assert!(Operation::new(Manager::Dpkg, Action::Install, "curl")
            .unwrap()
            .matches_inventory_name("curl:amd64"));
        assert!(Operation::new(Manager::Rpm, Action::Install, "curl.x86_64")
            .unwrap()
            .matches_inventory_name("curl"));
        assert!(
            !Operation::new(Manager::Rpm, Action::Install, "curl-devel.x86_64")
                .unwrap()
                .matches_inventory_name("curl")
        );
    }

    #[cfg(unix)]
    #[test]
    fn passes_arguments_without_a_shell_and_reads_status() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("osxutility-linux-op-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let helper = root.join("pkexec");
        let tool = root.join("manager");
        fs::write(&helper, "#!/bin/sh\nexec \"$@\"\n").unwrap();
        fs::write(&tool, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
        let result = run_bounded(
            &helper,
            &tool,
            &Operation::new(Manager::Dpkg, Action::Install, "curl")
                .unwrap()
                .arguments(),
        )
        .unwrap();
        assert!(result.success);
        assert_eq!(result.detail, "install\n--assume-yes\ncurl");
        fs::remove_dir_all(root).unwrap();
    }
}
