#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::path::PathBuf;

#[derive(Clone)]
pub struct InstalledApp {
    pub name: String,
    pub version: String,
    pub source: &'static str,
    pub location: String,
    pub bundle_identifier: Option<String>,
}

impl InstalledApp {
    pub fn collection_key(&self) -> Option<&str> {
        self.bundle_identifier
            .as_deref()
            .filter(|key| !key.is_empty())
            .or_else(|| (!self.location.is_empty()).then_some(self.location.as_str()))
    }
}

pub fn scan() -> Vec<InstalledApp> {
    let mut applications = platform_scan();
    applications.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    applications
}

#[cfg(target_os = "macos")]
fn platform_scan() -> Vec<InstalledApp> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("Applications"));
    }
    let mut found = Vec::new();
    while let Some(root) = roots.pop() {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink()
                || !kind.is_dir()
                || entry.file_name().to_string_lossy().starts_with('.')
            {
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()) != Some("app") {
                roots.push(path);
                continue;
            }
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            found.push(InstalledApp {
                name,
                version: String::new(),
                source: "Application bundle",
                location: path.to_string_lossy().into_owned(),
                bundle_identifier: crate::macos_orphans::application_bundle_identifier(&path),
            });
        }
    }
    found
}

#[cfg(target_os = "linux")]
fn platform_scan() -> Vec<InstalledApp> {
    let mut roots = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".local/share/applications"));
    }
    let mut found = Vec::new();
    for root in roots {
        for path in directory_entries(&root) {
            if path.extension().and_then(|extension| extension.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(contents) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(name) = contents
                .lines()
                .find_map(|line| line.strip_prefix("Name="))
                .filter(|name| !name.is_empty())
            {
                found.push(InstalledApp {
                    name: name.to_owned(),
                    version: String::new(),
                    source: "Desktop entry",
                    location: path.to_string_lossy().into_owned(),
                    bundle_identifier: None,
                });
            }
        }
    }
    found
}

#[cfg(windows)]
fn platform_scan() -> Vec<InstalledApp> {
    use app_core::installed_applications::InstalledApplicationsProvider;
    use app_platform_windows::WindowsInstalledApplications;
    let system_drive = format!(
        "{}\\",
        std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".to_owned())
            .trim_end_matches('\\')
    );
    WindowsInstalledApplications
        .collect(&system_drive, None)
        .applications
        .into_iter()
        .map(|app| InstalledApp {
            name: app.name,
            version: app.version,
            source: "Windows registry",
            location: app.install_location,
            bundle_identifier: None,
        })
        .collect()
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn platform_scan() -> Vec<InstalledApp> {
    Vec::new()
}

#[cfg(target_os = "linux")]
fn directory_entries(root: &Path) -> Vec<PathBuf> {
    fs::read_dir(root)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default()
}
