use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const VERSION: &str = "1.69.0";
const REVISION: &str = "5e44e5a7755cbce2e0d9c782ccbf6a5ddb624235";
const INSTALLER_LIMIT: usize = 8 * 1024 * 1024;
const OUTPUT_LIMIT: usize = 40_000;
const PREVIEW_LIMIT: u64 = 4 * 1024 * 1024;
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);
const SCAN_TIMEOUT: Duration = Duration::from_secs(600);

pub(super) struct MoleScan {
    pub(super) executable: PathBuf,
    pub(super) version: String,
    pub(super) paths: Vec<PathBuf>,
    pub(super) output: String,
}

struct ProcessOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
}

pub(super) fn scan_with_mole(mut progress: impl FnMut(&str)) -> Result<MoleScan, String> {
    let home = home_directory()?;
    progress("Checking for Mole...");
    let executable = match find_executable(&home) {
        Some(path) => path,
        None => {
            progress("Downloading the pinned Mole installer...");
            install(&home, &mut progress)?;
            find_executable(&home).ok_or_else(|| {
                "Mole installation finished, but no executable was found in ~/.local/bin, Homebrew, or MacPorts paths.".to_owned()
            })?
        }
    };

    let version = run_command(
        &executable,
        &["--version"],
        None,
        Duration::from_secs(15),
        OUTPUT_LIMIT,
    )
    .ok()
    .filter(|output| output.status.success())
    .map(|output| decode_output(&output.stdout, &output.stderr, output.truncated))
    .filter(|output| !output.trim().is_empty())
    .unwrap_or_else(|| "version unavailable".to_owned());

    progress("Running Mole clean --dry-run...");
    let preview_path = home.join(".config/mole/clean-list.txt");
    let preview_modified_before = fs::metadata(&preview_path)
        .and_then(|metadata| metadata.modified())
        .ok();
    let scan_started = std::time::SystemTime::now();
    let output = run_command(
        &executable,
        &["clean", "--dry-run"],
        None,
        SCAN_TIMEOUT,
        OUTPUT_LIMIT,
    )
    .map_err(|error| format!("Could not run Mole clean --dry-run: {error}"))?;
    let output_text = decode_output(&output.stdout, &output.stderr, output.truncated);
    if !output.status.success() {
        return Err(format!(
            "Mole clean --dry-run exited with code {}. {}",
            output.status.code().unwrap_or(-1),
            output_text
        ));
    }
    let preview_modified_after = fs::metadata(&preview_path)
        .and_then(|metadata| metadata.modified())
        .map_err(|_| {
            "Mole completed the preview but did not create ~/.config/mole/clean-list.txt."
                .to_owned()
        })?;
    if preview_modified_before == Some(preview_modified_after)
        || preview_modified_after
            .checked_add(Duration::from_secs(2))
            .is_some_and(|modified| modified < scan_started)
    {
        return Err(
            "Mole did not refresh ~/.config/mole/clean-list.txt; refusing to use a stale preview."
                .to_owned(),
        );
    }
    let paths = read_preview_paths(&preview_path, &home)?;
    progress("Mole preview loaded; merging its paths into the review list...");
    Ok(MoleScan {
        executable,
        version,
        paths,
        output: output_text,
    })
}

fn install(home: &Path, progress: &mut impl FnMut(&str)) -> Result<(), String> {
    let url = format!("https://raw.githubusercontent.com/tw93/Mole/{REVISION}/install.sh");
    let curl_output = run_command(
        Path::new("/usr/bin/curl"),
        &[
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "60",
            "--max-filesize",
            &INSTALLER_LIMIT.to_string(),
            &url,
        ],
        None,
        Duration::from_secs(70),
        INSTALLER_LIMIT,
    )
    .map_err(|error| format!("Could not download the pinned Mole installer: {error}"))?;
    if !curl_output.status.success() {
        return Err(format!(
            "Could not download the pinned Mole installer (curl exited with code {}). {}",
            curl_output.status.code().unwrap_or(-1),
            decode_output(
                &curl_output.stdout,
                &curl_output.stderr,
                curl_output.truncated
            )
        ));
    }
    if curl_output.truncated || curl_output.stdout.len() >= INSTALLER_LIMIT {
        return Err("The pinned Mole installer exceeded the 8 MiB download limit.".to_owned());
    }

    progress("Installing Mole in the current user account...");
    let prefix = home.join(".local/bin");
    let prefix_text = prefix.to_string_lossy().into_owned();
    let version_arg = format!("V{VERSION}");
    let result = run_command(
        Path::new("/bin/bash"),
        &["-s", "--", &version_arg, "--prefix", &prefix_text],
        Some(curl_output.stdout),
        INSTALL_TIMEOUT,
        OUTPUT_LIMIT,
    )
    .map_err(|error| format!("Could not start the Mole installer: {error}"))?;
    let text = decode_output(&result.stdout, &result.stderr, result.truncated);
    if !result.status.success() {
        return Err(format!(
            "The official Mole installer exited with code {}. {}",
            result.status.code().unwrap_or(-1),
            text
        ));
    }
    progress("Mole installer completed; checking the installed command...");
    Ok(())
}

fn find_executable(home: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let current_path = std::env::var_os("PATH").unwrap_or_default();
    let mut directories = vec![
        home.join(".local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/local/bin"),
    ];
    directories.extend(std::env::split_paths(&current_path));
    let mut seen = std::collections::BTreeSet::new();
    directories.retain(|directory| seen.insert(directory.clone()));

    for name in ["mo", "mole"] {
        for directory in &directories {
            let candidate = directory.join(name);
            let Ok(metadata) = fs::metadata(&candidate) else {
                continue;
            };
            if metadata.is_file() && metadata.permissions().mode() & 0o111 != 0 {
                return Some(candidate);
            }
        }
    }
    None
}

fn read_preview_paths(preview_path: &Path, home: &Path) -> Result<Vec<PathBuf>, String> {
    let metadata = fs::metadata(preview_path)
        .map_err(|error| format!("Could not inspect the Mole preview file: {error}"))?;
    if metadata.len() > PREVIEW_LIMIT {
        return Err("Mole's preview file exceeded the 4 MiB limit.".to_owned());
    }
    let contents = fs::read_to_string(preview_path)
        .map_err(|error| format!("Could not read the Mole preview file: {error}"))?;
    let mut paths = std::collections::BTreeSet::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("===") {
            continue;
        }
        let path_text = line
            .rsplit_once(" # ")
            .map(|(path, _)| path.trim())
            .unwrap_or(line);
        let expanded = if path_text == "~" {
            Some(home.to_path_buf())
        } else {
            path_text.strip_prefix("~/").map(|rest| home.join(rest))
        }
        .or_else(|| path_text.starts_with('/').then(|| PathBuf::from(path_text)));
        if let Some(path) = expanded {
            paths.insert(path);
            if paths.len() > 20_000 {
                return Err("Mole's preview listed more than 20,000 paths.".to_owned());
            }
        }
    }
    Ok(paths.into_iter().collect())
}

fn home_directory() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "The current user's home directory is not available.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the home directory: {error}"))
}

fn run_command(
    executable: &Path,
    arguments: &[&str],
    input: Option<Vec<u8>>,
    timeout: Duration,
    output_limit: usize,
) -> Result<ProcessOutput, String> {
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    if let Some(path) = std::env::var_os("PATH") {
        let mut paths = vec![
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/opt/local/bin"),
        ];
        paths.extend(std::env::split_paths(&path));
        if let Ok(joined) = std::env::join_paths(paths) {
            command.env("PATH", joined);
        }
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start {}: {error}", executable.display()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Could not capture command output.".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Could not capture command errors.".to_owned())?;
    let stdout_reader = bounded_reader(stdout, output_limit);
    let stderr_reader = bounded_reader(stderr, output_limit);
    if let Some(input) = input {
        if let Some(mut stdin) = child.stdin.take() {
            if let Err(error) = stdin.write_all(&input) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not provide installer input: {error}"));
            }
        }
    }

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < timeout => {
                thread::sleep(Duration::from_millis(100));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} exceeded the {} second timeout.",
                    executable.display(),
                    timeout.as_secs()
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not wait for command completion: {error}"));
            }
        }
    };
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| "The command output reader stopped unexpectedly.".to_owned())?;
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| "The command error reader stopped unexpectedly.".to_owned())?;
    Ok(ProcessOutput {
        status,
        stdout,
        stderr,
        truncated: stdout_truncated || stderr_truncated,
    })
}

fn bounded_reader<R: Read + Send + 'static>(
    mut reader: R,
    maximum: usize,
) -> thread::JoinHandle<(Vec<u8>, bool)> {
    thread::spawn(move || {
        let mut retained = Vec::with_capacity(maximum.min(8192));
        let mut truncated = false;
        let mut buffer = [0_u8; 8192];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    let available = maximum.saturating_sub(retained.len());
                    retained.extend_from_slice(&buffer[..count.min(available)]);
                    truncated |= count > available;
                }
            }
        }
        (retained, truncated)
    })
}

fn decode_output(stdout: &[u8], stderr: &[u8], truncated: bool) -> String {
    let mut output = String::from_utf8_lossy(stdout).into_owned();
    let stderr = String::from_utf8_lossy(stderr);
    if !stderr.trim().is_empty() {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(stderr.trim());
    }
    let output = output.trim().to_owned();
    if truncated {
        format!("{output}\n[output truncated]")
    } else {
        output
    }
}
