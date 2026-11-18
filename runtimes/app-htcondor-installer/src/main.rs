#[cfg(windows)]
use app_core::cancellation::CancellationToken;
use app_core::compute_sharing::{ComputeNodeRole, ComputeSharingRequest};
use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const DOWNLOAD_BASE: &str = "https://htcss-downloads.chtc.wisc.edu/tarball";
const HTCONDOR_GET_URL: &str = "https://get.htcondor.org";
const WINDOWS_PACKAGE: &str = "condor-Windows-x64.msi";
const MACOS_PACKAGE: &str = "condor-x86_64_macOS13-stripped.tar.gz";

fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ERROR: {error}");
            ExitCode::from(1)
        }
    }
}

#[derive(Debug)]
struct Arguments {
    channel: String,
    download_dir: Option<PathBuf>,
    dry_run: bool,
    download_only: bool,
    keep_download: bool,
    role: Option<ComputeNodeRole>,
    central_manager: Option<String>,
    log_path: Option<PathBuf>,
    plan_only: bool,
    internal_macos_tarball: Option<PathBuf>,
}

impl Default for Arguments {
    fn default() -> Self {
        Self {
            channel: "current".to_owned(),
            download_dir: None,
            dry_run: false,
            download_only: false,
            keep_download: false,
            role: None,
            central_manager: None,
            log_path: None,
            plan_only: false,
            internal_macos_tarball: None,
        }
    }
}

#[derive(Debug)]
struct Platform {
    name: &'static str,
    architecture: String,
    distribution: String,
    version: String,
}

fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let Some(arguments) = parse_arguments(arguments)? else {
        return Ok(());
    };
    if let Some(tarball) = &arguments.internal_macos_tarball {
        if arguments.role.is_some()
            || arguments.central_manager.is_some()
            || arguments.log_path.is_some()
            || arguments.plan_only
        {
            return Err(
                "The internal macOS installer cannot be combined with Windows role options."
                    .to_owned(),
            );
        }
        return install_macos_root(tarball);
    }
    if arguments.role.is_some() {
        return run_windows_role_installer(&arguments);
    }
    if arguments.central_manager.is_some() || arguments.log_path.is_some() || arguments.plan_only {
        return Err("--central-manager, --log-path, and --plan-only require --role.".to_owned());
    }

    let platform = detect_platform()?;
    log(&format!(
        "Detected OS={} distribution={} version={} architecture={} channel={}",
        platform.name,
        platform.distribution,
        platform.version,
        platform.architecture,
        arguments.channel
    ));

    if arguments.dry_run {
        return dry_run(&arguments, &platform);
    }

    let (download_dir, created_temp_dir) = prepare_download_directory(&arguments)?;
    let result = match platform.name {
        "windows" => install_windows(&arguments, &platform, &download_dir),
        "linux" => install_linux(&arguments, &platform, &download_dir),
        "macos" => install_macos(&arguments, &platform, &download_dir),
        _ => Err(format!("Unsupported operating system: {}", platform.name)),
    };

    if created_temp_dir && !arguments.keep_download && !arguments.download_only {
        if let Err(error) = fs::remove_dir_all(&download_dir) {
            log(&format!(
                "Could not remove temporary download directory: {error}"
            ));
        }
    }
    result?;
    log("Done.");
    Ok(())
}

fn parse_arguments(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<Option<Arguments>, String> {
    let mut parsed = Arguments::default();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--channel") => {
                let value = next_text(&mut arguments, "--channel needs a value")?;
                parsed.channel = match value.as_str() {
                    "current" => "current".to_owned(),
                    "stable" => "25.0".to_owned(),
                    _ => {
                        return Err(format!(
                            "Unsupported channel '{value}'; use current or stable."
                        ))
                    }
                };
            }
            Some("--download-dir") => {
                let value = arguments
                    .next()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| "--download-dir needs a path.".to_owned())?;
                parsed.download_dir = Some(PathBuf::from(value));
            }
            Some("--download-only") => parsed.download_only = true,
            Some("--dry-run") => parsed.dry_run = true,
            Some("--keep-download") => parsed.keep_download = true,
            Some("--role") => {
                let value = next_text(&mut arguments, "--role needs central-manager or execute")?;
                parsed.role = Some(
                    if value.eq_ignore_ascii_case("centralmanager")
                        || value.eq_ignore_ascii_case("central-manager")
                    {
                        ComputeNodeRole::CentralManager
                    } else if value.eq_ignore_ascii_case("execute") {
                        ComputeNodeRole::Execute
                    } else {
                        return Err("Unsupported role; use central-manager or execute.".to_owned());
                    },
                );
            }
            Some("--central-manager") => {
                parsed.central_manager = Some(next_text(
                    &mut arguments,
                    "--central-manager needs a host name or IP address",
                )?);
            }
            Some("--log-path") => {
                let value = arguments
                    .next()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| "--log-path needs a path.".to_owned())?;
                parsed.log_path = Some(PathBuf::from(value));
            }
            Some("--plan-only") => parsed.plan_only = true,
            Some("--no-distro-fallback") => {}
            Some("--internal-macos-install") => {
                let value = arguments
                    .next()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| "Internal macOS installer needs a tarball path.".to_owned())?;
                parsed.internal_macos_tarball = Some(PathBuf::from(value));
            }
            Some("-h" | "--help") => {
                print_usage();
                return Ok(None);
            }
            _ => {
                print_usage();
                return Err(format!("Unknown option: {}", argument.to_string_lossy()));
            }
        }
    }
    Ok(Some(parsed))
}

fn next_text(
    arguments: &mut impl Iterator<Item = OsString>,
    error: &str,
) -> Result<String, String> {
    arguments
        .next()
        .filter(|value| !value.is_empty())
        .and_then(|value| value.into_string().ok())
        .ok_or_else(|| error.to_owned())
}

fn print_usage() {
    println!(
        "Usage: htcondor-installer [options]\n\n\
Detects the operating system and CPU architecture, then downloads and installs\n\
an official HTCondor build when one is available.\n\n\
Options:\n\
  --channel current|stable    Select HTCondor release channel (default: current)\n\
  --download-dir DIR          Directory used for downloaded files (kept after install)\n\
  --download-only             Download the matching package without installing\n\
  --dry-run                   Print the detected platform and planned actions\n\
  --keep-download             Keep downloaded installer files\n\
  --role central-manager|execute  Install the Windows node role\n\
  --central-manager HOST      Required for --role execute\n\
  --plan-only                 Print the Windows MSI plan without changes\n\
  --log-path PATH             Override the Windows operation log path\n\
  --no-distro-fallback         Deprecated compatibility flag; default-source fallback is disabled\n\
  -h, --help                  Show this help\n\n\
On supported Linux releases, the official vendor installer adds its signed\n\
APT/DNF/Zypper repository and required vendor dependencies. macOS uses the\n\
official verified x86_64 tarball and launchd. Windows role setup is available
with --role central-manager|execute."
    );
}

fn run_windows_role_installer(arguments: &Arguments) -> Result<(), String> {
    let platform = detect_platform()?;
    if platform.name != "windows" {
        return Err("HTCondor node-role installation only supports Windows.".to_owned());
    }
    if platform.architecture != "x86_64" {
        return Err(format!(
            "HTCondor's official Windows installer is x64; this Windows architecture is '{}'.",
            platform.architecture
        ));
    }
    if arguments.channel != "current" {
        return Err(
            "HTCondor node-role installation only supports the current channel.".to_owned(),
        );
    }
    if arguments.download_only || arguments.keep_download || arguments.download_dir.is_some() {
        return Err("Node-role installation manages its own download lifecycle.".to_owned());
    }

    let Some(role) = arguments.role else {
        return Err("A Windows node role is required.".to_owned());
    };
    let request = ComputeSharingRequest {
        role,
        central_manager: arguments.central_manager.clone(),
    };
    let computer_name = env::var("COMPUTERNAME").unwrap_or_default();
    let plan = request
        .install_plan("x64", &computer_name)
        .map_err(|error| error.to_string())?;
    if arguments.plan_only || arguments.dry_run {
        let payload = serde_json::json!({
            "Status": "PlanOnly",
            "Runtime": format!("Rust {}", env!("CARGO_PKG_VERSION")),
            "Architecture": "X64",
            "Role": role_name(role),
            "CentralManager": plan.central_manager,
            "Installer": plan.installer_url,
            "MsiProperties": plan.msi_properties,
        });
        let output = serde_json::to_string_pretty(&payload)
            .map_err(|error| format!("Could not serialize the installation plan: {error}"))?;
        println!("{output}");
        return Ok(());
    }

    #[cfg(windows)]
    {
        let provider = app_platform_windows::WindowsComputeSharing;
        let cancellation = CancellationToken::default();
        let outcome = provider
            .install_with_log_path_override(&request, &cancellation, arguments.log_path.as_deref())
            .map_err(|error| error.to_string())?;
        let payload = serde_json::json!({
            "Status": "Success",
            "Role": role_name(outcome.role),
            "CentralManager": outcome.central_manager,
            "ExitCode": outcome.exit_code,
            "InstallerSha256": outcome.installer_sha256,
            "LogPath": outcome.log_path,
            "MsiLogPath": outcome.msi_log_path,
            "Message": outcome.message,
        });
        let output = serde_json::to_string_pretty(&payload)
            .map_err(|error| format!("Could not serialize the installation result: {error}"))?;
        println!("{output}");
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (request, arguments.log_path.as_deref());
        Err("HTCondor node-role installation requires a Windows build.".to_owned())
    }
}

fn role_name(role: ComputeNodeRole) -> &'static str {
    match role {
        ComputeNodeRole::CentralManager => "CentralManager",
        ComputeNodeRole::Execute => "Execute",
    }
}

fn detect_platform() -> Result<Platform, String> {
    #[cfg(windows)]
    {
        let raw_arch = env::var("PROCESSOR_ARCHITEW6432")
            .or_else(|_| env::var("PROCESSOR_ARCHITECTURE"))
            .unwrap_or_else(|_| env::consts::ARCH.to_owned());
        let architecture = match raw_arch.to_ascii_uppercase().as_str() {
            "ARM64" => "aarch64".to_owned(),
            "AMD64" | "X86_64" => "x86_64".to_owned(),
            "X86" => "i686".to_owned(),
            _ => raw_arch,
        };
        return Ok(Platform {
            name: "windows",
            architecture,
            distribution: "windows".to_owned(),
            version: String::new(),
        });
    }
    #[cfg(target_os = "macos")]
    {
        return Ok(Platform {
            name: "macos",
            architecture: env::consts::ARCH.to_owned(),
            distribution: "macOS".to_owned(),
            version: String::new(),
        });
    }
    #[cfg(target_os = "linux")]
    {
        let (distribution, version) =
            read_os_release().unwrap_or_else(|_| ("unknown".to_owned(), "unknown".to_owned()));
        return Ok(Platform {
            name: "linux",
            architecture: normalize_architecture(env::consts::ARCH),
            distribution,
            version,
        });
    }
    #[allow(unreachable_code)]
    Err(format!("Unsupported operating system: {}", env::consts::OS))
}

#[cfg(target_os = "linux")]
fn read_os_release() -> Result<(String, String), String> {
    let contents = fs::read_to_string("/etc/os-release")
        .map_err(|error| format!("Could not read /etc/os-release: {error}"))?;
    let values = contents
        .lines()
        .filter_map(|line| {
            let (key, raw_value) = line.split_once('=')?;
            let value = raw_value
                .trim()
                .trim_matches('\'')
                .trim_matches('"')
                .to_owned();
            Some((key.to_owned(), value))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    Ok((
        values
            .get("ID")
            .cloned()
            .unwrap_or_else(|| "unknown".to_owned()),
        values
            .get("VERSION_ID")
            .cloned()
            .unwrap_or_else(|| "unknown".to_owned()),
    ))
}

#[cfg(target_os = "linux")]
fn normalize_architecture(architecture: &str) -> String {
    match architecture {
        "amd64" | "AMD64" => "x86_64".to_owned(),
        "arm64" | "ARM64" => "aarch64".to_owned(),
        "arm" => "armhf".to_owned(),
        "powerpc64le" => "ppc64le".to_owned(),
        other => other.to_owned(),
    }
}

fn prepare_download_directory(arguments: &Arguments) -> Result<(PathBuf, bool), String> {
    if let Some(path) = &arguments.download_dir {
        fs::create_dir_all(path).map_err(|error| {
            format!(
                "Could not create download directory {}: {error}",
                path.display()
            )
        })?;
        return Ok((path.clone(), false));
    }
    let base = env::temp_dir();
    for attempt in 0..100_u32 {
        let candidate = base.join(format!("htcondor-install-{}-{attempt}", process_nonce()));
        match create_private_directory(&candidate) {
            Ok(()) => return Ok((candidate, true)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "Could not create temporary download directory: {error}"
                ))
            }
        }
    }
    Err("Could not create a unique temporary download directory.".to_owned())
}

fn create_private_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(path)
    }
}

fn process_nonce() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

fn dry_run(arguments: &Arguments, platform: &Platform) -> Result<(), String> {
    match platform.name {
        "windows" => {
            if platform.architecture != "x86_64" {
                return Err(format!("HTCondor's official Windows installer is x64; this Windows architecture is '{}'.", platform.architecture));
            }
            if !command_exists("msiexec.exe") {
                return Err("Required command not found: msiexec.exe".to_owned());
            }
            if !command_exists("curl") {
                return Err("Required command not found: curl".to_owned());
            }
            log(&format!("Would download and verify {}/current/{WINDOWS_PACKAGE}, then launch the MSI installer.", channel_root(&arguments.channel)));
        }
        "macos" => {
            if platform.architecture != "x86_64" {
                return Err(format!("The current official macOS build is x86_64 only; current architecture is {}. On Apple Silicon, run the Rust installer under Rosetta.", platform.architecture));
            }
            log("Would use the official HTCondor macOS tarball, verify its SHA-256, and install the x86_64 build with launchd.");
        }
        "linux" => {
            if !linux_release_is_supported(
                &platform.distribution,
                &platform.version,
                &platform.architecture,
            ) {
                return Err(format!("No official HTCondor repository is published for {} {} ({}); refusing to use unrelated OS packages.", platform.distribution, platform.version, platform.architecture));
            }
            match platform.distribution.as_str() {
                "ubuntu" | "debian" => log("Would use the official HTCondor APT repository and signing key."),
                "opensuse-leap" => log("Would use the official HTCondor Zypper repository."),
                _ => log("Would use the official HTCondor DNF repository and vendor-managed package sources."),
            }
            log(&format!(
                "Would download and run the official HTCondor installer for channel {}.",
                arguments.channel
            ));
        }
        other => return Err(format!("Unsupported operating system: {other}")),
    }
    Ok(())
}

fn install_windows(
    arguments: &Arguments,
    platform: &Platform,
    download_dir: &Path,
) -> Result<(), String> {
    if platform.architecture != "x86_64" {
        return Err(format!(
            "HTCondor's official Windows installer is x64; this Windows architecture is '{}'.",
            platform.architecture
        ));
    }
    require_command("msiexec.exe")?;
    let channel_root = format!("{}/current", channel_root(&arguments.channel));
    let package = download_dir.join(WINDOWS_PACKAGE);
    download_file(&format!("{channel_root}/{WINDOWS_PACKAGE}"), &package)?;
    verify_sha256_from_directory(&channel_root, WINDOWS_PACKAGE, &package, download_dir)?;
    if arguments.download_only {
        log(&format!("Download complete: {}", package.display()));
        return Ok(());
    }
    log("Starting the HTCondor MSI installer. Follow its prompts to configure this machine.");
    let status = Command::new("msiexec.exe")
        .arg("/i")
        .arg(&package)
        .status()
        .map_err(|error| format!("Could not start the HTCondor MSI installer: {error}"))?;
    if !matches!(status.code(), Some(0 | 3010 | 1641)) {
        return Err(format!("MSI installer returned exit status {status}."));
    }
    Ok(())
}

fn linux_release_is_supported(id: &str, version: &str, architecture: &str) -> bool {
    let major = version.split('.').next().unwrap_or_default();
    match architecture {
        "x86_64" => {
            (id == "ubuntu" && matches!(version, "22.04" | "24.04" | "26.04"))
                || (id == "debian" && matches!(major, "12" | "13"))
                || (id == "amzn" && major == "2023")
                || (id == "opensuse-leap" && matches!(major, "15" | "16"))
                || (matches!(id, "rhel" | "centos" | "rocky" | "almalinux")
                    && matches!(major, "8" | "9" | "10"))
        }
        "aarch64" => {
            (id == "ubuntu" && matches!(version, "24.04" | "26.04"))
                || (matches!(id, "rhel" | "centos" | "rocky" | "almalinux")
                    && matches!(major, "8" | "9" | "10"))
        }
        "ppc64le" => major == "8" && matches!(id, "rhel" | "centos" | "rocky" | "almalinux"),
        _ => false,
    }
}

fn install_linux(
    arguments: &Arguments,
    platform: &Platform,
    download_dir: &Path,
) -> Result<(), String> {
    if !linux_release_is_supported(
        &platform.distribution,
        &platform.version,
        &platform.architecture,
    ) {
        let reason = format!(
            "No official HTCondor repository is published for {} {} ({}).",
            platform.distribution, platform.version, platform.architecture
        );
        if arguments.download_only {
            return Err(format!("Download-only is not supported for {} {} ({}), because no matching official package is published.", platform.distribution, platform.version, platform.architecture));
        }
        return Err(format!("{reason} The installer will not use an unrelated package from the OS default sources. See https://htcondor.readthedocs.io/en/25.0/getting-htcondor/from-our-repositories.html"));
    }
    let installer = download_dir.join("get_htcondor.sh");
    download_file(HTCONDOR_GET_URL, &installer)?;
    set_unix_permissions(&installer, 0o700)?;
    if arguments.download_only {
        let staging = download_dir.join("linux-payload");
        fs::create_dir_all(&staging).map_err(|error| {
            format!("Could not create Linux download staging directory: {error}")
        })?;
        let status = Command::new("bash")
            .current_dir(&staging)
            .arg(&installer)
            .args(["--channel", &arguments.channel, "--download"])
            .status()
            .map_err(|error| {
                format!("Could not start the official HTCondor download helper: {error}")
            })?;
        if !status.success() {
            return Err(format!(
                "The official HTCondor download helper failed with status {status}."
            ));
        }
        log(&format!(
            "Official installer and platform download saved under: {}",
            staging.display()
        ));
        return Ok(());
    }
    log(&format!("Installing from the official HTCondor channel: {}; the vendor installer adds its signed repository and required package-manager sources.", arguments.channel));
    run_privileged(
        "bash",
        &[
            installer.as_os_str().to_owned(),
            OsString::from("--channel"),
            OsString::from(&arguments.channel),
            OsString::from("--no-dry-run"),
        ],
    )?;
    if !command_exists("condor_status") {
        return Err("The official installer returned successfully, but condor_status is not available on PATH. Check the configured HTCondor repository and package-manager logs.".to_owned());
    }
    log("HTCondor is available after installation.");
    Ok(())
}

fn install_macos(
    arguments: &Arguments,
    platform: &Platform,
    download_dir: &Path,
) -> Result<(), String> {
    if platform.architecture != "x86_64" {
        return Err(format!("The current official macOS build is x86_64 only; current architecture is {}. On Apple Silicon, run the installer under Rosetta.", platform.architecture));
    }
    let channel_root = format!("{}/current", channel_root(&arguments.channel));
    let package = download_dir.join(MACOS_PACKAGE);
    download_file(&format!("{channel_root}/{MACOS_PACKAGE}"), &package)?;
    verify_sha256_from_directory(&channel_root, MACOS_PACKAGE, &package, download_dir)?;
    if arguments.download_only {
        log(&format!("Download complete: {}", package.display()));
        return Ok(());
    }
    log("Homebrew/MacPorts installation is not used; installing from the verified official HTCondor tarball.");
    let executable = env::current_exe()
        .map_err(|error| format!("Could not locate the Rust installer executable: {error}"))?;
    run_privileged(
        executable.as_os_str(),
        &[
            OsString::from("--internal-macos-install"),
            package.into_os_string(),
        ],
    )
}

fn install_macos_root(tarball: &Path) -> Result<(), String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = tarball;
        return Err("The internal macOS installer only supports macOS.".to_owned());
    }
    #[cfg(target_os = "macos")]
    {
        if !is_root() {
            return Err("Run the internal macOS installer as root.".to_owned());
        }
        if !tarball.is_file() {
            return Err(format!("HTCondor tarball not found: {}", tarball.display()));
        }
        let install_root = Path::new("/usr/local/condor");
        let launch_daemon = Path::new("/Library/LaunchDaemons/condor.plist");
        for path in [
            install_root,
            launch_daemon,
            Path::new("/etc/condor/condor_config"),
        ] {
            if path.exists() {
                return Err(format!(
                    "{} already exists; refusing to overwrite an existing installation.",
                    path.display()
                ));
            }
        }
        require_command("dscl")?;
        if command_exists("xattr") {
            let _ = Command::new("xattr")
                .args(["-d", "com.apple.quarantine"])
                .arg(tarball)
                .status();
        }

        if !dscl_read_exists("/Groups/condor") {
            let group_id = find_free_id("/Groups", "PrimaryGroupID")
                .ok_or_else(|| "Could not find a free group ID in 600-699.".to_owned())?;
            run_dscl(&["-create", "/Groups/condor"])?;
            run_dscl(&["-create", "/Groups/condor", "PrimaryGroupID", &group_id])?;
            run_dscl(&[
                "-create",
                "/Groups/condor",
                "RealName",
                "HTCondor Service Group",
            ])?;
            run_dscl(&["-create", "/Groups/condor", "Password", "*"])?;
        }
        if !dscl_read_exists("/Users/condor") {
            let user_id = find_free_id("/Users", "UniqueID")
                .ok_or_else(|| "Could not find a free user ID in 600-699.".to_owned())?;
            let group_id = dscl_property("/Groups/condor", "PrimaryGroupID")
                .ok_or_else(|| "Could not read the condor service-group ID.".to_owned())?;
            run_dscl(&["-create", "/Users/condor"])?;
            run_dscl(&["-create", "/Users/condor", "UniqueID", &user_id])?;
            run_dscl(&["-create", "/Users/condor", "PrimaryGroupID", &group_id])?;
            run_dscl(&["-create", "/Users/condor", "UserShell", "/usr/bin/false"])?;
            run_dscl(&["-create", "/Users/condor", "NFSHomeDirectory", "/var/empty"])?;
            run_dscl(&[
                "-create",
                "/Users/condor",
                "RealName",
                "HTCondor Service Account",
            ])?;
            run_dscl(&["-create", "/Users/condor", "Password", "*"])?;
        }
        let group_id = dscl_property("/Groups/condor", "PrimaryGroupID")
            .ok_or_else(|| "Could not read the condor service-group ID.".to_owned())?;
        run_dscl(&["-create", "/Users/condor", "PrimaryGroupID", &group_id])?;

        run_checked(
            "mkdir",
            &[OsString::from("-p"), install_root.as_os_str().to_owned()],
        )?;
        run_checked(
            "tar",
            &[
                OsString::from("-x"),
                OsString::from("-C"),
                install_root.as_os_str().to_owned(),
                OsString::from("--no-same-owner"),
                OsString::from("--strip-components"),
                OsString::from("1"),
                OsString::from("-f"),
                tarball.as_os_str().to_owned(),
            ],
        )?;
        run_checked(
            "mkdir",
            &[
                OsString::from("-p"),
                install_root.join("local/log").into_os_string(),
                install_root.join("local/config.d").into_os_string(),
            ],
        )?;
        run_checked(
            "cp",
            &[
                install_root
                    .join("etc/examples/condor_config")
                    .into_os_string(),
                install_root.join("etc/condor_config").into_os_string(),
            ],
        )?;
        run_checked(
            "cp",
            &[
                install_root
                    .join("etc/examples/00-security")
                    .into_os_string(),
                install_root.join("local/config.d/").into_os_string(),
            ],
        )?;
        run_checked(
            "cp",
            &[
                install_root
                    .join("etc/examples/00-minicondor")
                    .into_os_string(),
                install_root.join("local/config.d/").into_os_string(),
            ],
        )?;
        run_checked(
            "mkdir",
            &[OsString::from("-p"), OsString::from("/etc/condor")],
        )?;
        run_checked(
            "ln",
            &[
                OsString::from("-s"),
                install_root.join("etc/condor_config").into_os_string(),
                OsString::from("/etc/condor/condor_config"),
            ],
        )?;
        run_checked(
            "chown",
            &[
                OsString::from("-R"),
                OsString::from("condor:condor"),
                install_root.join("local").into_os_string(),
            ],
        )?;
        run_checked(
            "install",
            &[
                OsString::from("-o"),
                OsString::from("root"),
                OsString::from("-g"),
                OsString::from("wheel"),
                OsString::from("-m"),
                OsString::from("0644"),
                install_root
                    .join("etc/examples/condor.plist")
                    .into_os_string(),
                launch_daemon.as_os_str().to_owned(),
            ],
        )?;
        run_checked(
            "launchctl",
            &[
                OsString::from("load"),
                OsString::from("-w"),
                launch_daemon.as_os_str().to_owned(),
            ],
        )?;
        run_checked(
            "launchctl",
            &[OsString::from("start"), OsString::from("condor")],
        )?;
        log("HTCondor installed at /usr/local/condor and started with launchd.");
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn dscl_read_exists(record: &str) -> bool {
    Command::new("dscl")
        .args([".", "-read", record])
        .output()
        .is_ok_and(|output| output.status.success())
}

#[cfg(target_os = "macos")]
fn dscl_property(record: &str, property: &str) -> Option<String> {
    let output = Command::new("dscl")
        .args([".", "-read", record, property])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .last()
        .map(str::to_owned)
}

#[cfg(target_os = "macos")]
fn find_free_id(directory: &str, property: &str) -> Option<String> {
    let output = Command::new("dscl")
        .args([".", "-list", directory, property])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let output_text = String::from_utf8_lossy(&output.stdout);
    let used = output_text
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(str::to_owned)
        .collect::<std::collections::HashSet<_>>();
    (600..=699)
        .find(|id| !used.contains(&id.to_string()))
        .map(|id| id.to_string())
}

#[cfg(target_os = "macos")]
fn run_dscl(arguments: &[&str]) -> Result<(), String> {
    run_checked(
        "dscl",
        &arguments.iter().map(OsString::from).collect::<Vec<_>>(),
    )
}

fn verify_sha256_from_directory(
    base_url: &str,
    filename: &str,
    package_path: &Path,
    download_dir: &Path,
) -> Result<(), String> {
    let checksum_file = download_dir.join("sha256sum.txt");
    download_file(&format!("{base_url}/sha256sum.txt"), &checksum_file)?;
    let contents = fs::read_to_string(&checksum_file)
        .map_err(|error| format!("Could not read official SHA-256 list: {error}"))?;
    let suffix = filename.strip_prefix("condor-").unwrap_or(filename);
    let mut expected_hashes = contents.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let digest = fields.next()?;
        let mut listed_name = fields
            .next()?
            .trim_start_matches('*')
            .trim_start_matches("./");
        listed_name = listed_name.rsplit(['/', '\\']).next()?;
        let is_match = listed_name == filename || listed_name.ends_with(&format!("-{suffix}"));
        (is_match && digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then(|| digest.to_ascii_lowercase())
    });
    let expected = expected_hashes
        .next()
        .ok_or_else(|| format!("Official SHA-256 entry not found for {filename}."))?;
    if expected_hashes.next().is_some() {
        return Err(format!(
            "Official SHA-256 list has duplicate entries for {filename}."
        ));
    }
    let actual = sha256_file(package_path)?;
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(format!("SHA-256 verification failed for {filename}."));
    }
    log(&format!("SHA-256 verified: {filename}"));
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let file = File::open(path)
        .map_err(|error| format!("Could not read {} for SHA-256: {error}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("Could not hash {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn download_file(url: &str, target: &Path) -> Result<(), String> {
    require_command("curl")?;
    let parent = target
        .parent()
        .ok_or_else(|| format!("Invalid download path: {}", target.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not prepare download directory: {error}"))?;
    log(&format!("Downloading: {url}"));
    let output = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--retry",
            "3",
            "--output",
        ])
        .arg(target)
        .arg(url)
        .output()
        .map_err(|error| format!("Could not start curl: {error}"))?;
    if !output.status.success() {
        let _ = fs::remove_file(target);
        return Err(format!(
            "Download failed for {url}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let metadata = fs::metadata(target)
        .map_err(|error| format!("Could not inspect downloaded file: {error}"))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!("Downloaded file is empty: {}", target.display()));
    }
    Ok(())
}

fn channel_root(channel: &str) -> String {
    format!("{DOWNLOAD_BASE}/{channel}")
}

fn run_privileged(
    program: impl AsRef<std::ffi::OsStr>,
    arguments: &[OsString],
) -> Result<(), String> {
    if is_root() {
        return run_checked(program, arguments);
    }
    #[cfg(unix)]
    {
        if command_exists("sudo") {
            let mut command = Command::new("sudo");
            command.arg(program).args(arguments);
            return status_result(command, "Administrator/root privileges are required.");
        }
    }
    Err(
        "Administrator/root privileges are required; run from an elevated shell or install sudo."
            .to_owned(),
    )
}

#[cfg(unix)]
fn is_root() -> bool {
    (unsafe { libc::geteuid() }) == 0
}
#[cfg(windows)]
fn is_root() -> bool {
    Command::new("net")
        .args(["session"])
        .output()
        .is_ok_and(|output| output.status.success())
}
#[cfg(not(any(unix, windows)))]
fn is_root() -> bool {
    false
}

fn require_command(command: &str) -> Result<(), String> {
    if command_exists(command) {
        Ok(())
    } else {
        Err(format!("Required command not found: {command}"))
    }
}

fn command_exists(command: &str) -> bool {
    let path = Path::new(command);
    if path.components().count() > 1 {
        return path.is_file();
    }
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|directory| {
        let candidate = directory.join(command);
        if candidate.is_file() {
            return true;
        }
        #[cfg(windows)]
        {
            [".exe", ".cmd", ".bat"]
                .iter()
                .any(|extension| directory.join(format!("{command}{extension}")).is_file())
        }
        #[cfg(not(windows))]
        {
            false
        }
    })
}

fn set_unix_permissions(path: &Path, mode: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)
            .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?
            .permissions();
        permissions.set_mode(mode);
        fs::set_permissions(path, permissions)
            .map_err(|error| format!("Could not set installer permissions: {error}"))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

fn run_checked(program: impl AsRef<std::ffi::OsStr>, arguments: &[OsString]) -> Result<(), String> {
    let mut command = Command::new(program);
    command.args(arguments);
    status_result(command, "Command failed")
}

fn status_result(mut command: Command, failure: &str) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|error| format!("Could not start command: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{failure} Exit status: {status}."))
    }
}

fn log(message: &str) {
    println!("[HTCondor] {message}");
}
