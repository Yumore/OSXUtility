use crate::platform;
use std::collections::BTreeSet;
use std::ffi::OsString;
#[cfg(target_os = "macos")]
use std::fs;
use std::io::Read;
#[cfg(target_os = "macos")]
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, SyncSender};
use std::thread;
#[cfg(target_os = "macos")]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
const MANAGED_HOMEBREW_COMMIT: &str = "a6fea6bd59bbddf1cbc758d81b5ad9aadf943a30";
#[cfg(target_os = "macos")]
const MAX_HOMEBREW_ARCHIVE_BYTES: u64 = 256 * 1024 * 1024;
#[cfg(target_os = "macos")]
const GIT_SHIM_SCRIPT: &str = "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo \"git version 2.50.0\"\n  exit 0\nfi\nexit 1\n";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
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
    pub outdated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchUpgrade {
    pub formulae: Vec<String>,
    pub casks: Vec<String>,
}

impl BatchUpgrade {
    pub fn from_packages(packages: &[BrewPackage]) -> Result<Self, String> {
        let mut formulae = BTreeSet::new();
        let mut casks = BTreeSet::new();
        for package in packages.iter().filter(|package| package.outdated) {
            if !valid_name(&package.name) {
                return Err("Outdated package has an invalid name.".to_owned());
            }
            match package.kind {
                PackageKind::Formula => {
                    formulae.insert(package.name.clone());
                }
                PackageKind::Cask => {
                    casks.insert(package.name.clone());
                }
            }
        }
        if formulae.len() + casks.len() > 500 {
            return Err("Batch upgrade is limited to 500 packages.".to_owned());
        }
        Ok(Self {
            formulae: formulae.into_iter().collect(),
            casks: casks.into_iter().collect(),
        })
    }

    pub fn len(&self) -> usize {
        self.formulae.len() + self.casks.len()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchUninstall {
    pub formulae: Vec<String>,
    pub casks: Vec<String>,
    pub zap: bool,
}

impl BatchUninstall {
    pub fn from_packages(
        packages: &[BrewPackage],
        selected: &BTreeSet<(PackageKind, String)>,
        zap: bool,
    ) -> Result<Self, String> {
        if selected.is_empty() || selected.len() > 500 {
            return Err("Select between 1 and 500 Homebrew packages to uninstall.".to_owned());
        }
        let mut formulae = BTreeSet::new();
        let mut casks = BTreeSet::new();
        for (kind, name) in selected {
            if !valid_name(name)
                || !packages
                    .iter()
                    .any(|package| package.kind == *kind && package.name == *name)
            {
                return Err(
                    "The selected Homebrew inventory changed; refresh before uninstalling."
                        .to_owned(),
                );
            }
            match kind {
                PackageKind::Formula => {
                    formulae.insert(name.clone());
                }
                PackageKind::Cask => {
                    casks.insert(name.clone());
                }
            }
        }
        Ok(Self {
            formulae: formulae.into_iter().collect(),
            zap: zap && !casks.is_empty(),
            casks: casks.into_iter().collect(),
        })
    }

    pub fn len(&self) -> usize {
        self.formulae.len() + self.casks.len()
    }
}

#[derive(Clone)]
pub struct Operation {
    pub name: String,
    pub kind: PackageKind,
    pub action: BrewAction,
    pub zap: bool,
    pub greedy: bool,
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
            zap: false,
            greedy: false,
        })
    }

    pub fn with_zap(mut self, zap: bool) -> Self {
        self.zap = zap && self.kind == PackageKind::Cask && self.action == BrewAction::Uninstall;
        self
    }

    pub fn with_greedy(mut self, greedy: bool) -> Self {
        self.greedy =
            greedy && self.kind == PackageKind::Cask && self.action == BrewAction::Upgrade;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchResult {
    pub name: String,
    pub kind: PackageKind,
}

pub fn ensure_available() -> Result<std::path::PathBuf, String> {
    if let Some(executable) = platform::system_homebrew_executable() {
        return Ok(executable);
    }

    #[cfg(target_os = "macos")]
    {
        ensure_managed_homebrew()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("The managed Homebrew installer is only available on macOS.".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn ensure_managed_homebrew() -> Result<std::path::PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;

    let executable = platform::managed_homebrew_executable()
        .ok_or_else(|| "Could not resolve the current user's Homebrew directory.".to_owned())?;
    let homebrew_directory = executable
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or_else(|| "Could not resolve the current user's Homebrew directory.".to_owned())?;
    let support_directory = homebrew_directory
        .parent()
        .ok_or_else(|| "Could not resolve the application support directory.".to_owned())?;

    if is_executable_file(&executable) {
        if verify_managed_brew(&executable).is_ok() {
            return Ok(executable);
        }
        if caskroom_has_entries(homebrew_directory)? {
            return Err(
                "Managed Homebrew is not runnable; its existing Cask data was preserved."
                    .to_owned(),
            );
        }
    }

    fs::create_dir_all(support_directory).map_err(|error| {
        format!("Could not create Homebrew's application support directory: {error}")
    })?;
    let support_metadata = fs::symlink_metadata(support_directory).map_err(|error| {
        format!("Could not inspect Homebrew's application support directory: {error}")
    })?;
    if !support_metadata.is_dir() || support_metadata.file_type().is_symlink() {
        return Err("Homebrew's application support path is not a regular directory.".to_owned());
    }
    fs::set_permissions(support_directory, fs::Permissions::from_mode(0o700)).map_err(|error| {
        format!("Could not protect Homebrew's application support directory: {error}")
    })?;
    ensure_git_shim(support_directory)?;

    let archive = tempfile::NamedTempFile::new_in(support_directory)
        .map_err(|error| format!("Could not create a temporary Homebrew download: {error}"))?;
    let max_archive_size = MAX_HOMEBREW_ARCHIVE_BYTES.to_string();
    let archive_url = format!("https://github.com/Homebrew/brew/tarball/{MANAGED_HOMEBREW_COMMIT}");
    let download = Command::new("/usr/bin/curl")
        .args([
            "--fail",
            "--location",
            "--retry",
            "2",
            "--connect-timeout",
            "30",
            "--max-time",
            "600",
            "--max-filesize",
            &max_archive_size,
            "--silent",
            "--show-error",
            "--output",
        ])
        .arg(archive.path())
        .arg(archive_url)
        .output()
        .map_err(|error| format!("Could not start the Homebrew download: {error}"))?;
    if !download.status.success() {
        return Err(format!(
            "Downloading Homebrew failed: {}",
            String::from_utf8_lossy(&download.stderr).trim()
        ));
    }
    let archive_size = archive
        .as_file()
        .metadata()
        .map_err(|error| format!("Could not inspect the Homebrew download: {error}"))?
        .len();
    if archive_size == 0 || archive_size > MAX_HOMEBREW_ARCHIVE_BYTES {
        return Err("The Homebrew archive is empty or exceeds the 256 MiB limit.".to_owned());
    }

    let staging = tempfile::Builder::new()
        .prefix("Homebrew.staging-")
        .tempdir_in(support_directory)
        .map_err(|error| format!("Could not create a Homebrew staging directory: {error}"))?;
    let extraction = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive.path())
        .args(["--strip-components=1", "-C"])
        .arg(staging.path())
        .output()
        .map_err(|error| format!("Could not start Homebrew extraction: {error}"))?;
    if !extraction.status.success() {
        return Err(format!(
            "Extracting Homebrew failed: {}",
            String::from_utf8_lossy(&extraction.stderr).trim()
        ));
    }

    let staged_executable = staging.path().join("bin/brew");
    if !is_executable_file(&staged_executable) {
        return Err(
            "The downloaded Homebrew archive does not contain an executable bin/brew.".to_owned(),
        );
    }
    verify_managed_brew(&staged_executable)
        .map_err(|error| format!("Downloaded Homebrew failed its version check: {error}"))?;

    if homebrew_directory.exists() {
        let metadata = fs::symlink_metadata(homebrew_directory).map_err(|error| {
            format!("Could not inspect the existing Homebrew directory: {error}")
        })?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(
                "The existing Homebrew path is not a regular directory; it was preserved."
                    .to_owned(),
            );
        }
        if caskroom_has_entries(homebrew_directory)? {
            return Err(
                "The existing Homebrew directory contains installed Casks; it was preserved."
                    .to_owned(),
            );
        }
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("System clock is invalid: {error}"))?
        .as_nanos();
    let backup_directory =
        support_directory.join(format!("Homebrew.backup-{}-{nonce}", std::process::id()));
    let previous_directory_exists = homebrew_directory.exists();
    if previous_directory_exists {
        fs::rename(homebrew_directory, &backup_directory).map_err(|error| {
            format!("Could not preserve the existing Homebrew directory: {error}")
        })?;
    }
    let staging_directory = staging.keep();
    if let Err(error) = fs::rename(&staging_directory, homebrew_directory) {
        let _ = fs::remove_dir_all(&staging_directory);
        if previous_directory_exists {
            let _ = fs::rename(&backup_directory, homebrew_directory);
        }
        return Err(format!(
            "Could not install the prepared Homebrew files: {error}"
        ));
    }

    if let Err(error) = verify_managed_brew(&executable) {
        let _ = fs::remove_dir_all(homebrew_directory);
        if previous_directory_exists {
            let _ = fs::rename(&backup_directory, homebrew_directory);
        }
        return Err(format!(
            "Installed Homebrew failed its version check: {error}"
        ));
    }
    if previous_directory_exists {
        let _ = fs::remove_dir_all(backup_directory);
    }
    Ok(executable)
}

#[cfg(target_os = "macos")]
fn verify_managed_brew(executable: &std::path::Path) -> Result<(), String> {
    let support_directory = executable
        .parent()
        .and_then(std::path::Path::parent)
        .and_then(std::path::Path::parent)
        .ok_or_else(|| "Could not resolve the Homebrew support directory.".to_owned())?;
    ensure_git_shim(support_directory)?;
    let shim = support_directory.join("git-shim/git");
    let output = Command::new(executable)
        .arg("--version")
        .env("HOMEBREW_NO_BOOTSNAP", "1")
        .env("HOMEBREW_NO_AUTO_UPDATE", "1")
        .env("HOMEBREW_NO_ENV_HINTS", "1")
        .env("HOMEBREW_NO_ASK", "1")
        .env("HOMEBREW_GIT_PATH", shim)
        .output()
        .map_err(|error| format!("Could not run brew --version: {error}"))?;
    if output.status.success() && String::from_utf8_lossy(&output.stdout).contains("Homebrew") {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr.trim();
        if message.is_empty() {
            Err(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        } else {
            Err(message.to_owned())
        }
    }
}

#[cfg(target_os = "macos")]
fn ensure_git_shim(support_directory: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let shim_directory = support_directory.join("git-shim");
    match fs::symlink_metadata(&shim_directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("Homebrew's Git shim path is not a regular directory.".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&shim_directory).map_err(|error| {
                format!("Could not prepare Homebrew's Git shim directory: {error}")
            })?;
        }
        Err(error) => {
            return Err(format!(
                "Could not inspect Homebrew's Git shim directory: {error}"
            ));
        }
    }
    fs::set_permissions(&shim_directory, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not protect Homebrew's Git shim directory: {error}"))?;
    let shim = shim_directory.join("git");
    if let Ok(metadata) = fs::symlink_metadata(&shim) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("Homebrew's Git shim path is not a regular file.".to_owned());
        }
        if metadata.permissions().mode() & 0o111 != 0
            && fs::read_to_string(&shim).is_ok_and(|contents| contents == GIT_SHIM_SCRIPT)
        {
            return Ok(());
        }
    }
    let mut temporary = tempfile::NamedTempFile::new_in(&shim_directory)
        .map_err(|error| format!("Could not create Homebrew's Git shim: {error}"))?;
    temporary
        .write_all(GIT_SHIM_SCRIPT.as_bytes())
        .map_err(|error| format!("Could not write Homebrew's Git shim: {error}"))?;
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not protect Homebrew's Git shim: {error}"))?;
    temporary
        .persist(&shim)
        .map_err(|error| format!("Could not install Homebrew's Git shim: {}", error.error))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn caskroom_has_entries(homebrew_directory: &std::path::Path) -> Result<bool, String> {
    let caskroom = homebrew_directory.join("Caskroom");
    let metadata = match fs::symlink_metadata(&caskroom) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Could not inspect Homebrew Cask data: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Homebrew Cask data is not a regular directory; it was preserved.".to_owned());
    }
    let entries = fs::read_dir(caskroom)
        .map_err(|error| format!("Could not read Homebrew Cask data: {error}"))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("Could not inspect Homebrew Cask data: {error}"))?;
        if !entry.file_name().to_string_lossy().starts_with('.') {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(target_os = "macos")]
fn is_executable_file(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::symlink_metadata(path)
        .map(|metadata| {
            metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.permissions().mode() & 0o111 != 0
        })
        .unwrap_or(false)
}

pub fn search(query: &str) -> Result<Vec<SearchResult>, String> {
    let executable = resolve_executable()?;
    search_with(&executable, query)
}

fn search_with(executable: &std::path::Path, query: &str) -> Result<Vec<SearchResult>, String> {
    let query = query.trim();
    if query.is_empty()
        || query.len() > 64
        || query.starts_with('-')
        || !query
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-@ /".contains(&byte))
    {
        return Err(
            "Enter a package name to search (letters, numbers, spaces, ._+-@/).".to_owned(),
        );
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
    let executable = resolve_executable()?;
    scan_with(&executable)
}

fn scan_with(executable: &std::path::Path) -> Result<Vec<BrewPackage>, String> {
    let mut packages = installed_packages_with(executable)?;
    let mut outdated = BTreeSet::new();
    for kind in [PackageKind::Cask, PackageKind::Formula] {
        let output = brew_command(executable)
            .args(["outdated", kind.argument(), "--quiet"])
            .output()
            .map_err(|error| {
                format!(
                    "Could not check outdated Homebrew {}s: {error}",
                    kind.label()
                )
            })?;
        if !output.status.success() {
            return Err(format!(
                "Homebrew outdated check failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        if output.stdout.len() > 4_000_000 {
            return Err("Homebrew outdated check returned too much data.".to_owned());
        }
        for name in output.stdout.split(|byte| *byte == b'\n') {
            let name = String::from_utf8_lossy(name).trim().to_owned();
            if valid_name(&name) {
                outdated.insert((kind, name));
            }
        }
    }
    for package in &mut packages {
        package.outdated = outdated.contains(&(package.kind, package.name.clone()));
    }
    Ok(packages)
}

fn installed_packages_with(executable: &std::path::Path) -> Result<Vec<BrewPackage>, String> {
    let mut packages = Vec::new();
    for kind in [PackageKind::Cask, PackageKind::Formula] {
        let output = brew_command(executable)
            .args(["list", kind.argument(), "--versions", "--full-name"])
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
    run_operation_with_output(operation, |_| {})
}

pub fn run_operation_with_output(
    operation: &Operation,
    mut on_output: impl FnMut(String),
) -> Result<String, String> {
    let result = (|| {
        if !valid_name(&operation.name) {
            return Err("Invalid Homebrew package name.".to_owned());
        }
        let executable = resolve_executable()?;
        run_operation_with_executable_output(&executable, operation, &mut on_output)
    })();
    #[cfg(target_os = "macos")]
    record_operation(
        &format!(
            "{} {} {}",
            operation.action.label(),
            operation.kind.label(),
            operation.name
        ),
        &result,
    );
    result
}

pub fn run_batch_upgrade(plan: &BatchUpgrade) -> Result<String, String> {
    run_batch_upgrade_with_output(plan, |_| {})
}

pub fn run_batch_upgrade_with_output(
    plan: &BatchUpgrade,
    mut on_output: impl FnMut(String),
) -> Result<String, String> {
    let result = (|| {
        let executable = resolve_executable()?;
        run_batch_upgrade_with_output_for_executable(&executable, plan, &mut on_output)
    })();
    #[cfg(target_os = "macos")]
    record_operation(
        &format!("Upgrade {} Homebrew packages", plan.len()),
        &result,
    );
    result
}

pub fn run_batch_uninstall(plan: &BatchUninstall) -> Result<String, String> {
    let result = (|| {
        let executable = resolve_executable()?;
        run_batch_uninstall_with(&executable, plan)
    })();
    #[cfg(target_os = "macos")]
    record_operation(
        &format!("Uninstall {} Homebrew packages", plan.len()),
        &result,
    );
    result
}

pub fn run_batch_uninstall_with_output(
    plan: &BatchUninstall,
    mut on_output: impl FnMut(String),
) -> Result<String, String> {
    let result = (|| {
        let executable = resolve_executable()?;
        run_batch_uninstall_with_output_for_executable(&executable, plan, &mut on_output)
    })();
    #[cfg(target_os = "macos")]
    record_operation(
        &format!("Uninstall {} Homebrew packages", plan.len()),
        &result,
    );
    result
}

#[cfg(target_os = "macos")]
fn record_operation(action: &str, result: &Result<String, String>) {
    match result {
        Ok(message) => crate::operation_log::record(&format!("[Homebrew] {action}: {message}")),
        Err(error) => crate::operation_log::record(&format!("[Homebrew] {action} failed: {error}")),
    }
}

pub fn update_catalog() -> Result<String, String> {
    let executable = resolve_executable()?;
    update_catalog_with(&executable)
}

pub fn update_catalog_with_output(mut on_output: impl FnMut(String)) -> Result<String, String> {
    let executable = resolve_executable()?;
    update_catalog_with_output_for_executable(&executable, &mut on_output)
}

fn update_catalog_with(executable: &std::path::Path) -> Result<String, String> {
    update_catalog_with_output_for_executable(executable, &mut |_| {})
}

fn update_catalog_with_output_for_executable(
    executable: &std::path::Path,
    on_output: &mut impl FnMut(String),
) -> Result<String, String> {
    let output = run_streaming_brew_command(
        executable,
        &[OsString::from("update")],
        "更新 Homebrew 数据",
        on_output,
    )
    .map_err(|error| format!("Could not update Homebrew metadata: {error}"))?;
    if output.success {
        Ok("Homebrew metadata updated. Refreshing package inventory.".to_owned())
    } else {
        Err(format!(
            "Homebrew metadata update failed: {}",
            output.failure_details()
        ))
    }
}

fn run_batch_upgrade_with(
    executable: &std::path::Path,
    plan: &BatchUpgrade,
) -> Result<String, String> {
    run_batch_upgrade_with_output_for_executable(executable, plan, &mut |_| {})
}

fn run_batch_upgrade_with_output_for_executable(
    executable: &std::path::Path,
    plan: &BatchUpgrade,
    on_output: &mut impl FnMut(String),
) -> Result<String, String> {
    if plan.len() == 0
        || plan.len() > 500
        || plan
            .formulae
            .iter()
            .chain(&plan.casks)
            .any(|name| !valid_name(name))
    {
        return Err("Invalid Homebrew batch upgrade plan.".to_owned());
    }
    let current = BatchUpgrade::from_packages(&scan_with(executable)?)?;
    if &current != plan {
        return Err(
            "Homebrew updates changed since preview; refresh the inventory before upgrading."
                .to_owned(),
        );
    }
    for (kind, names) in [
        (PackageKind::Formula, &plan.formulae),
        (PackageKind::Cask, &plan.casks),
    ] {
        if names.is_empty() {
            continue;
        }
        let mut arguments = vec![OsString::from("upgrade"), OsString::from(kind.argument())];
        arguments.extend(names.iter().map(|name| OsString::from(name.as_str())));
        let output = run_streaming_brew_command(
            executable,
            &arguments,
            &format!("升级 Homebrew {}", kind.label()),
            on_output,
        )
        .map_err(|error| format!("Could not upgrade Homebrew {}s: {error}", kind.label()))?;
        if !output.success {
            return Err(format!(
                "Homebrew {} upgrade failed; some packages may already have changed: {}",
                kind.label(),
                output.failure_details()
            ));
        }
    }
    Ok(format!("Upgraded {} Homebrew packages.", plan.len()))
}

fn run_batch_uninstall_with(
    executable: &std::path::Path,
    plan: &BatchUninstall,
) -> Result<String, String> {
    run_batch_uninstall_with_output_for_executable(executable, plan, &mut |_| {})
}

fn run_batch_uninstall_with_output_for_executable(
    executable: &std::path::Path,
    plan: &BatchUninstall,
    on_output: &mut impl FnMut(String),
) -> Result<String, String> {
    let names = plan.formulae.iter().chain(&plan.casks).collect::<Vec<_>>();
    if plan.len() == 0
        || plan.len() > 500
        || names.iter().any(|name| !valid_name(name))
        || plan.formulae.iter().collect::<BTreeSet<_>>().len() != plan.formulae.len()
        || plan.casks.iter().collect::<BTreeSet<_>>().len() != plan.casks.len()
        || (plan.zap && plan.casks.is_empty())
    {
        return Err("Invalid Homebrew batch uninstall plan.".to_owned());
    }
    let current = installed_packages_with(executable)?;
    if plan.formulae.iter().any(|name| {
        !current
            .iter()
            .any(|package| package.kind == PackageKind::Formula && package.name == *name)
    }) || plan.casks.iter().any(|name| {
        !current
            .iter()
            .any(|package| package.kind == PackageKind::Cask && package.name == *name)
    }) {
        return Err(
            "Selected Homebrew packages changed since preview; refresh before uninstalling."
                .to_owned(),
        );
    }

    let mut removed = 0;
    let mut failures = Vec::new();
    let mut failure_count: usize = 0;
    for (kind, names) in [
        (PackageKind::Formula, &plan.formulae),
        (PackageKind::Cask, &plan.casks),
    ] {
        for name in names {
            let operation = Operation::new(BrewAction::Uninstall, kind, name)?.with_zap(plan.zap);
            match run_operation_with_executable_output(executable, &operation, on_output) {
                Ok(_) => removed += 1,
                Err(error) => {
                    failure_count += 1;
                    if failures.len() < 20 {
                        failures.push(format!("{name}: {error}"));
                    }
                }
            }
        }
    }
    if failure_count > 0 {
        let omitted = failure_count.saturating_sub(failures.len());
        let omitted_note = if omitted > 0 {
            format!("; {omitted} additional failures omitted")
        } else {
            String::new()
        };
        return Err(format!(
            "Uninstalled {removed} of {} Homebrew packages; {failure_count} failed: {}{omitted_note}",
            plan.len(),
            failures.join("; ")
        ));
    }
    Ok(format!("Uninstalled {} Homebrew packages.", plan.len()))
}

fn run_operation_with(
    executable: &std::path::Path,
    operation: &Operation,
) -> Result<String, String> {
    run_operation_with_executable_output(executable, operation, &mut |_| {})
}

fn run_operation_with_executable_output(
    executable: &std::path::Path,
    operation: &Operation,
    on_output: &mut impl FnMut(String),
) -> Result<String, String> {
    if operation.zap
        && (operation.action != BrewAction::Uninstall || operation.kind != PackageKind::Cask)
    {
        return Err("Homebrew --zap is only valid when uninstalling a Cask.".to_owned());
    }
    if operation.greedy
        && (operation.action != BrewAction::Upgrade || operation.kind != PackageKind::Cask)
    {
        return Err("Homebrew --greedy is only valid when upgrading a Cask.".to_owned());
    }
    let mut arguments = vec![
        OsString::from(operation.action.argument()),
        OsString::from(operation.kind.argument()),
    ];
    if operation.zap {
        arguments.push(OsString::from("--zap"));
    }
    if operation.greedy {
        arguments.push(OsString::from("--greedy"));
    }
    arguments.push(OsString::from(&operation.name));
    if operation.action == BrewAction::Install && operation.kind == PackageKind::Cask {
        arguments.push(OsString::from("--force"));
    }
    let operation_label = match operation.kind {
        PackageKind::Cask => operation.name.clone(),
        PackageKind::Formula => format!("Homebrew Formula {}", operation.name),
    };
    let output = run_streaming_brew_command(
        executable,
        &arguments,
        &operation_label,
        on_output,
    )
    .map_err(|error| {
        format!(
            "Could not run Homebrew {}: {error}",
            operation.action.label()
        )
    })?;
    if output.success {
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
            output.failure_details()
        ))
    }
}

const MAX_BREW_CAPTURE_CHARS: usize = 50_000;
const MAX_BREW_LINE_BYTES: usize = 64 * 1024;
const BREW_OUTPUT_CHANNEL_CAPACITY: usize = 256;
#[cfg(target_os = "macos")]
const BREW_LOG_QUEUE_CAPACITY: usize = 64;

struct BrewCommandOutput {
    success: bool,
    captured_output: String,
}

impl BrewCommandOutput {
    fn failure_details(&self) -> &str {
        self.captured_output
            .lines()
            .last()
            .unwrap_or("Homebrew exited unsuccessfully without diagnostic output.")
    }
}

enum BrewStreamMessage {
    Line(String),
    ReadError(String),
    Finished,
}

struct BrewOutputLogWriter {
    sender: Option<SyncSender<String>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl BrewOutputLogWriter {
    fn new() -> Self {
        #[cfg(target_os = "macos")]
        {
            let (sender, receiver) = mpsc::sync_channel(BREW_LOG_QUEUE_CAPACITY);
            let worker = thread::Builder::new()
                .name("osxutility-homebrew-log".to_owned())
                .spawn(move || {
                    while let Ok(line) = receiver.recv() {
                        crate::operation_log::record(&format!("[Homebrew] {line}"));
                    }
                })
                .ok();
            return Self {
                sender: worker.as_ref().map(|_| sender),
                worker,
            };
        }

        #[cfg(not(target_os = "macos"))]
        Self {
            sender: None,
            worker: None,
        }
    }

    fn record(&self, line: &str) {
        #[cfg(target_os = "macos")]
        {
            let message = line.to_owned();
            if let Some(sender) = &self.sender {
                if let Err(error) = sender.send(message) {
                    crate::operation_log::record(&format!("[Homebrew] {}", error.0));
                }
            } else {
                crate::operation_log::record(&format!("[Homebrew] {line}"));
            }
        }

        #[cfg(not(target_os = "macos"))]
        let _ = line;
    }
}

impl Drop for BrewOutputLogWriter {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run_streaming_brew_command(
    executable: &std::path::Path,
    arguments: &[OsString],
    operation_label: &str,
    on_output: &mut impl FnMut(String),
) -> Result<BrewCommandOutput, String> {
    let mut command = brew_stream_command(executable, arguments);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start Homebrew command: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Homebrew command output was not captured.".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Homebrew command errors were not captured.".to_owned())?;
    let log_writer = BrewOutputLogWriter::new();
    let (sender, receiver) = mpsc::sync_channel(BREW_OUTPUT_CHANNEL_CAPACITY);
    let stdout_reader = spawn_brew_output_reader(stdout, sender.clone());
    let stderr_reader = spawn_brew_output_reader(stderr, sender.clone());
    drop(sender);

    let mut output = BrewCommandOutput {
        success: false,
        captured_output: String::new(),
    };
    let mut last_progress = None;
    let mut readers_finished = 0;
    while readers_finished < 2 {
        match receiver.recv() {
            Ok(BrewStreamMessage::Line(raw_line)) => {
                if let Some(line) =
                    format_brew_output_line(&raw_line, operation_label, &mut last_progress)
                {
                    append_bounded_capture(&mut output.captured_output, &line);
                    log_writer.record(&line);
                    on_output(line);
                }
            }
            Ok(BrewStreamMessage::ReadError(message)) => {
                let line = format!("[output read error: {message}]");
                append_bounded_capture(&mut output.captured_output, &line);
                log_writer.record(&line);
                on_output(line);
            }
            Ok(BrewStreamMessage::Finished) => readers_finished += 1,
            Err(_) => break,
        }
    }

    let status = child
        .wait()
        .map_err(|error| format!("Could not wait for Homebrew command: {error}"))?;
    output.success = status.success();
    let _ = stdout_reader.join();
    let _ = stderr_reader.join();
    Ok(output)
}

fn brew_stream_command(executable: &std::path::Path, arguments: &[OsString]) -> Command {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/script");
        command
            .args([
                "-q",
                "/dev/null",
                "/bin/sh",
                "-c",
                "stty rows 50 cols 200 2>/dev/null; exec \"$0\" \"$@\"",
            ])
            .arg(executable)
            .args(arguments)
            .env("TERM", "xterm-256color");
        command
    };

    #[cfg(not(target_os = "macos"))]
    let mut command = {
        let mut command = Command::new(executable);
        command.args(arguments);
        command
    };

    configure_brew_environment(&mut command, executable);
    command.env("HOMEBREW_FORCE_API_AUTO_UPDATE", "1");
    command
}

fn spawn_brew_output_reader<R: Read + Send + 'static>(
    mut reader: R,
    sender: SyncSender<BrewStreamMessage>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut pending = Vec::new();
        let mut buffer = [0_u8; 16 * 1024];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(length) => {
                    for byte in &buffer[..length] {
                        if *byte == b'\n' || *byte == b'\r' {
                            send_brew_line(&sender, &mut pending);
                        } else {
                            pending.push(*byte);
                            if pending.len() >= MAX_BREW_LINE_BYTES {
                                send_brew_line(&sender, &mut pending);
                            }
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let _ = sender.send(BrewStreamMessage::ReadError(error.to_string()));
                    break;
                }
            }
        }
        send_brew_line(&sender, &mut pending);
        let _ = sender.send(BrewStreamMessage::Finished);
    })
}

fn send_brew_line(sender: &SyncSender<BrewStreamMessage>, pending: &mut Vec<u8>) {
    if pending.is_empty() {
        return;
    }
    let line = String::from_utf8_lossy(pending).into_owned();
    pending.clear();
    let _ = sender.send(BrewStreamMessage::Line(line));
}

fn format_brew_output_line(
    raw: &str,
    operation_label: &str,
    last_progress: &mut Option<u64>,
) -> Option<String> {
    let line = strip_terminal_controls(raw).trim().to_owned();
    if line.is_empty() {
        return None;
    }
    if line.to_ascii_lowercase().contains("downloading") {
        *last_progress = None;
    }
    if line.contains('#') {
        if let Some(percent) = parse_brew_percent(&line) {
            if *last_progress == Some(percent) {
                return None;
            }
            *last_progress = Some(percent);
            return Some(format!("[下载进度] {operation_label}：{percent}%"));
        }
    }
    Some(line)
}

fn parse_brew_percent(line: &str) -> Option<u64> {
    for (percent_index, byte) in line.bytes().enumerate() {
        if byte != b'%' || percent_index == 0 {
            continue;
        }
        let bytes = line.as_bytes();
        let mut start = percent_index;
        while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
            start -= 1;
        }
        let value = &line[start..percent_index];
        let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
        if whole.is_empty()
            || whole.len() > 3
            || !whole.bytes().all(|digit| digit.is_ascii_digit())
            || (value.contains('.')
                && (fraction.is_empty() || !fraction.bytes().all(|digit| digit.is_ascii_digit())))
        {
            continue;
        }
        let value = value.parse::<f64>().ok()?;
        if value.is_finite() && (0.0..=100.0).contains(&value) {
            return Some(value.round() as u64);
        }
    }
    None
}

fn strip_terminal_controls(value: &str) -> String {
    #[derive(Clone, Copy)]
    enum EscapeState {
        Normal,
        Escape,
        Csi,
        Osc,
        OscEscape,
    }

    let mut state = EscapeState::Normal;
    let mut cleaned = String::with_capacity(value.len());
    for character in value.chars() {
        match state {
            EscapeState::Normal if character == '\u{1b}' => state = EscapeState::Escape,
            EscapeState::Normal => {
                if character == '\t' || (!character.is_control() && character != '\u{7f}') {
                    cleaned.push(character);
                }
            }
            EscapeState::Escape => {
                state = match character {
                    '[' => EscapeState::Csi,
                    ']' => EscapeState::Osc,
                    _ => EscapeState::Normal,
                };
            }
            EscapeState::Csi => {
                if ('@'..='~').contains(&character) {
                    state = EscapeState::Normal;
                }
            }
            EscapeState::Osc => {
                state = match character {
                    '\u{7}' => EscapeState::Normal,
                    '\u{1b}' => EscapeState::OscEscape,
                    _ => EscapeState::Osc,
                };
            }
            EscapeState::OscEscape => {
                state = if character == '\\' {
                    EscapeState::Normal
                } else if character == '\u{1b}' {
                    EscapeState::OscEscape
                } else {
                    EscapeState::Osc
                };
            }
        }
    }
    cleaned
}

fn append_bounded_capture(capture: &mut String, line: &str) {
    capture.push_str(line);
    capture.push('\n');
    let character_count = capture.chars().count();
    let excess = character_count.saturating_sub(MAX_BREW_CAPTURE_CHARS);
    if excess > 0 {
        let remove_bytes = capture
            .char_indices()
            .nth(excess)
            .map(|(index, _)| index)
            .unwrap_or(capture.len());
        capture.drain(..remove_bytes);
    }
}

pub(super) fn brew_command(executable: &std::path::Path) -> Command {
    let mut command = Command::new(executable);
    configure_brew_environment(&mut command, executable);
    command
}

fn configure_brew_environment(command: &mut Command, executable: &std::path::Path) {
    command.env("HOMEBREW_NO_AUTO_UPDATE", "1");
    command.env("HOMEBREW_NO_ANALYTICS", "1");
    command.env("HOMEBREW_NO_ENV_HINTS", "1");
    command.env("HOMEBREW_NO_ASK", "1");
    command.env("NO_COLOR", "1");
    #[cfg(target_os = "macos")]
    if platform::managed_homebrew_executable().as_deref() == Some(executable) {
        if let Some(support_directory) = executable
            .parent()
            .and_then(std::path::Path::parent)
            .and_then(std::path::Path::parent)
        {
            command.env("HOMEBREW_NO_BOOTSNAP", "1");
            command.env("HOMEBREW_CURL_PATH", "/usr/bin/curl");
            command.env("HOMEBREW_FORCE_API_AUTO_UPDATE", "1");
            command.env("HOMEBREW_GIT_PATH", support_directory.join("git-shim/git"));
        }
    }
}

pub(super) fn resolve_executable() -> Result<std::path::PathBuf, String> {
    let executable = platform::homebrew_executable()
        .ok_or_else(|| "Homebrew is unavailable on this system.".to_owned())?;
    #[cfg(target_os = "macos")]
    if platform::managed_homebrew_executable().as_deref() == Some(executable.as_path()) {
        let support_directory = executable
            .parent()
            .and_then(std::path::Path::parent)
            .and_then(std::path::Path::parent)
            .ok_or_else(|| "Could not resolve Homebrew's support directory.".to_owned())?;
        ensure_git_shim(support_directory)?;
    }
    Ok(executable)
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
                outdated: false,
            })
        })
        .collect()
}

fn valid_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 || name.starts_with('-') {
        return false;
    }
    let parts = name.split('/').collect::<Vec<_>>();
    (parts.len() == 1 || parts.len() == 3)
        && parts.iter().all(|part| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && !part.starts_with('-')
                && part.bytes().all(|character| {
                    character.is_ascii_alphanumeric() || b"._+-@".contains(&character)
                })
        })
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
        assert!(valid_name("vendor/tap/formula@2"));
        assert!(!valid_name("vendor/../formula"));
        assert_eq!(
            parse_search("==> Formulae\nfoo bar@2\n", PackageKind::Formula).len(),
            2
        );
    }

    #[cfg(unix)]
    #[test]
    fn invokes_structured_brew_commands() {
        use super::{
            run_batch_upgrade_with, run_operation_with, scan_with, search_with,
            update_catalog_with, BatchUpgrade, BrewAction, Operation,
        };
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
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\ncase \"$*\" in\n  'list --cask --versions --full-name') echo 'sample-cask 1.0' ;;\n  'list --formula --versions --full-name') echo 'sample@2 2.0' ;;\n  'outdated --cask --quiet') echo 'sample-cask' ;;\n  'outdated --formula --quiet') echo 'sample@2' ;;\n  'search --formula sample') echo 'sample@2' ;;\n  'search --cask sample') echo 'sample-cask' ;;\n  'search --formula formulaonly') echo 'sample@2' ;;\n  'search --cask formulaonly') echo 'Error: No casks found' >&2; exit 1 ;;\n  'install --formula sample@2' | 'upgrade --formula sample@2' | 'uninstall --cask sample-cask' | 'upgrade --cask sample-cask' | 'update') ;;\n  *) exit 9 ;;\nesac\n",
            log.display()
        )).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let packages = scan_with(&script).unwrap();
        assert_eq!(packages.len(), 2);
        assert!(packages.iter().all(|package| package.outdated));
        let batch = BatchUpgrade::from_packages(&packages).unwrap();
        assert_eq!(batch.len(), 2);
        run_batch_upgrade_with(&script, &batch).unwrap();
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
        update_catalog_with(&script).unwrap();
        assert_eq!(
            fs::read_to_string(log).unwrap(),
            "list --cask --versions --full-name\nlist --formula --versions --full-name\noutdated --cask --quiet\noutdated --formula --quiet\nlist --cask --versions --full-name\nlist --formula --versions --full-name\noutdated --cask --quiet\noutdated --formula --quiet\nupgrade --formula sample@2\nupgrade --cask sample-cask\nsearch --formula sample\nsearch --cask sample\nsearch --formula formulaonly\nsearch --cask formulaonly\ninstall --formula sample@2\nupgrade --formula sample@2\nuninstall --cask sample-cask\nupdate\n"
        );
        let stale = BatchUpgrade {
            formulae: vec!["other".to_owned()],
            casks: Vec::new(),
        };
        assert!(run_batch_upgrade_with(&script, &stale).is_err());
        assert!(!fs::read_to_string(root.join("calls"))
            .unwrap()
            .contains("upgrade --formula other"));
        fs::remove_dir_all(root).unwrap();
    }
}
