use app_core::platform::PlatformSnapshot;
use std::env;
use std::path::{Path, PathBuf};

pub struct Capability {
    pub name: &'static str,
    pub available: bool,
    pub detail: &'static str,
}

pub struct Platform {
    pub snapshot: PlatformSnapshot,
    pub capabilities: Vec<Capability>,
}

impl Platform {
    pub fn detect() -> Self {
        let name = if cfg!(target_os = "macos") {
            "macOS"
        } else if cfg!(target_os = "windows") {
            "Windows"
        } else if cfg!(target_os = "linux") {
            "Linux"
        } else {
            "Unsupported"
        };
        let mut capabilities = Vec::new();
        if cfg!(target_os = "macos") {
            capabilities.push(Capability {
                name: "MacPorts",
                available: macports_executable().is_some(),
                detail: "Installed ports, updates, and search",
            });
            capabilities.push(Capability {
                name: "Homebrew",
                available: homebrew_executable().is_some(),
                detail: "Installed formulae and casks",
            });
        }
        if cfg!(target_os = "windows") {
            capabilities.push(Capability {
                name: "WinGet",
                available: find_executable("winget.exe", &[]).is_some(),
                detail: "Tool detected; integration pending",
            });
            capabilities.push(Capability {
                name: "PowerShell",
                available: find_executable("powershell.exe", &[]).is_some(),
                detail: "Tool detected; integration pending",
            });
        }
        if cfg!(target_os = "linux") {
            for (name, executable_name) in [("APT", "apt"), ("DNF", "dnf"), ("Pacman", "pacman")] {
                capabilities.push(Capability {
                    name,
                    available: find_executable(executable_name, &[]).is_some(),
                    detail: "Tool detected; integration pending",
                });
            }
        }
        capabilities.push(Capability {
            name: "ClamAV",
            available: clamav_executable().is_some(),
            detail: "Optional antivirus engine",
        });
        capabilities.push(Capability {
            name: "Hosts",
            available: cfg!(windows) || curl_executable().is_some(),
            detail: if cfg!(windows) {
                "Built-in Windows provider"
            } else {
                "HTTPS source via curl"
            },
        });
        Self {
            snapshot: PlatformSnapshot {
                name: name.to_owned(),
                supported: name != "Unsupported",
                elevated: false,
            },
            capabilities,
        }
    }
}

pub fn clamav_executable() -> Option<PathBuf> {
    find_executable(
        if cfg!(windows) {
            "clamscan.exe"
        } else {
            "clamscan"
        },
        &[],
    )
}

pub fn clamav_database_directory() -> Option<PathBuf> {
    let candidates = if cfg!(target_os = "macos") {
        let mut directories = Vec::new();
        if let Some(home) = env::var_os("HOME") {
            directories.push(PathBuf::from(home).join("Library/ClamAV"));
        }
        directories.extend([
            PathBuf::from("/opt/local/share/clamav"),
            PathBuf::from("/usr/local/share/clamav"),
        ]);
        directories
    } else if cfg!(target_os = "linux") {
        vec![PathBuf::from("/var/lib/clamav")]
    } else {
        Vec::new()
    };
    candidates.into_iter().find(|directory| {
        directory.is_dir()
            && std::fs::read_dir(directory).ok().is_some_and(|entries| {
                entries.filter_map(Result::ok).any(|entry| {
                    entry
                        .path()
                        .extension()
                        .and_then(|value| value.to_str())
                        .is_some_and(|extension| matches!(extension, "cvd" | "cld" | "hdb"))
                })
            })
    })
}

pub fn macports_executable() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        find_executable("port", &["/opt/local/bin/port"])
    } else {
        None
    }
}

pub fn homebrew_executable() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        find_executable("brew", &["/opt/homebrew/bin/brew", "/usr/local/bin/brew"])
    } else {
        None
    }
}

pub fn curl_executable() -> Option<PathBuf> {
    if cfg!(windows) {
        None
    } else {
        find_executable(
            "curl",
            &[
                "/usr/bin/curl",
                "/usr/local/bin/curl",
                "/opt/local/bin/curl",
            ],
        )
    }
}

pub fn pkexec_executable() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        find_executable("pkexec", &["/usr/bin/pkexec", "/bin/pkexec"])
    } else {
        None
    }
}

fn find_executable(name: &str, known_paths: &[&str]) -> Option<PathBuf> {
    known_paths
        .iter()
        .map(Path::new)
        .find(|path| path.is_file())
        .map(Path::to_path_buf)
        .or_else(|| {
            env::var_os("PATH").and_then(|value| {
                env::split_paths(&value)
                    .map(|directory| directory.join(name))
                    .find(|path| path.is_file())
            })
        })
}
