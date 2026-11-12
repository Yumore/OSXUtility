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
                detail: "Formulae and casks: list, search, install, upgrade, uninstall",
            });
        }
        if cfg!(target_os = "windows") {
            capabilities.push(Capability {
                name: "WinGet",
                available: winget_executable().is_some(),
                detail: "Installed packages and available updates",
            });
            capabilities.push(Capability {
                name: "PowerShell",
                available: find_executable("powershell.exe", &[]).is_some(),
                detail: "Tool detected; integration pending",
            });
        }
        if cfg!(target_os = "linux") {
            capabilities.push(Capability {
                name: "Package inventory",
                available: crate::linux_packages::available_manager().is_some(),
                detail: "Installed packages via dpkg, RPM, or Pacman",
            });
            for (name, executable_name) in
                [("APT", "apt-get"), ("DNF", "dnf"), ("Pacman", "pacman")]
            {
                capabilities.push(Capability {
                    name,
                    available: find_executable(executable_name, &[]).is_some(),
                    detail: "Catalog search; package changes require pkexec",
                });
            }
        }
        capabilities.push(Capability {
            name: "aria2",
            available: crate::downloads::executable().is_some(),
            detail: "Local RPC download engine",
        });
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
    clamav_database_directories().into_iter().next()
}

pub fn clamav_database_directories() -> Vec<PathBuf> {
    let candidates = if cfg!(target_os = "macos") {
        let mut directories = Vec::new();
        if let Some(managed) = managed_clamav_database_directory() {
            directories.push(managed);
        }
        directories.extend([
            PathBuf::from("/opt/local/share/clamav"),
            PathBuf::from("/opt/local/var/lib/clamav"),
            PathBuf::from("/opt/homebrew/share/clamav"),
            PathBuf::from("/opt/homebrew/var/lib/clamav"),
            PathBuf::from("/usr/local/share/clamav"),
            PathBuf::from("/usr/local/var/lib/clamav"),
        ]);
        directories
    } else if cfg!(target_os = "linux") {
        let mut directories = managed_clamav_database_directory()
            .into_iter()
            .collect::<Vec<_>>();
        directories.push(PathBuf::from("/var/lib/clamav"));
        directories
    } else if cfg!(windows) {
        let mut directories = managed_clamav_database_directory()
            .into_iter()
            .collect::<Vec<_>>();
        if let Some(program_data) = env::var_os("ProgramData") {
            directories.push(PathBuf::from(program_data).join("ClamAV/database"));
        }
        if let Some(program_files) = env::var_os("ProgramFiles") {
            directories.push(PathBuf::from(program_files).join("ClamAV/database"));
        }
        if let Some(program_files_x86) = env::var_os("ProgramFiles(x86)") {
            directories.push(PathBuf::from(program_files_x86).join("ClamAV/database"));
        }
        directories
    } else {
        managed_clamav_database_directory().into_iter().collect()
    };
    let mut databases = Vec::new();
    for directory in candidates {
        let has_database = directory.is_dir()
            && std::fs::read_dir(&directory).ok().is_some_and(|entries| {
                entries.filter_map(Result::ok).any(|entry| {
                    entry
                        .path()
                        .extension()
                        .and_then(|value| value.to_str())
                        .is_some_and(|extension| {
                            matches!(
                                extension.to_ascii_lowercase().as_str(),
                                "cvd" | "cld" | "hdb" | "ldb"
                            )
                        })
                })
            });
        if has_database && !databases.contains(&directory) {
            databases.push(directory);
        }
    }
    databases
}

pub fn managed_clamav_database_directory() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/ClamAV"))
    } else if cfg!(target_os = "linux") {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
            .map(|root| root.join("osxutility/clamav"))
    } else if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("OSXUtility/ClamAV"))
    } else {
        None
    }
}

pub fn freshclam_executable() -> Option<PathBuf> {
    find_executable(
        if cfg!(windows) {
            "freshclam.exe"
        } else {
            "freshclam"
        },
        if cfg!(target_os = "macos") {
            &[
                "/opt/local/bin/freshclam",
                "/opt/homebrew/bin/freshclam",
                "/usr/local/bin/freshclam",
            ]
        } else {
            &[]
        },
    )
}

pub fn macports_executable() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        find_executable("port", &["/opt/local/bin/port"])
    } else {
        None
    }
}

pub fn homebrew_executable() -> Option<PathBuf> {
    system_homebrew_executable()
        .or_else(|| managed_homebrew_executable().filter(|path| is_executable_file(path)))
}

pub fn system_homebrew_executable() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        find_executable("brew", &["/opt/homebrew/bin/brew", "/usr/local/bin/brew"])
    } else {
        None
    }
}

pub fn managed_homebrew_executable() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        env::var_os("HOME").map(|home| {
            PathBuf::from(home).join("Library/Application Support/OSXUtility/Homebrew/bin/brew")
        })
    } else {
        None
    }
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

pub fn winget_executable() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    find_executable("winget.exe", &[]).or_else(|| {
        env::var_os("LOCALAPPDATA")
            .map(|root| PathBuf::from(root).join("Microsoft/WindowsApps/winget.exe"))
            .filter(|path| path.is_file())
    })
}

pub fn curl_executable() -> Option<PathBuf> {
    if cfg!(windows) {
        find_executable("curl.exe", &[r"C:\Windows\System32\curl.exe"])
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

pub fn mas_executable() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        find_executable(
            "mas",
            &[
                "/opt/homebrew/bin/mas",
                "/usr/local/bin/mas",
                "/opt/local/bin/mas",
            ],
        )
    } else {
        None
    }
}

pub fn pkexec_executable() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        find_executable("pkexec", &["/usr/bin/pkexec", "/bin/pkexec"])
    } else {
        None
    }
}

pub(crate) fn find_executable(name: &str, known_paths: &[&str]) -> Option<PathBuf> {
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
