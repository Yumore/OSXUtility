use std::ffi::OsString;
use std::path::PathBuf;

const MACHUNT_VERSION: &str = "2.0.0";
const MAX_CLI_REPORT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Default)]
struct Options {
    deep: bool,
    json: bool,
    html: bool,
    redact: bool,
    app_integration: bool,
    no_desktop: bool,
    output_dir: Option<PathBuf>,
    native: super::NativeCollectorSkips,
}

struct MachineIdentity {
    hostname: String,
    username: String,
    redaction_tokens: Vec<String>,
}

impl MachineIdentity {
    fn display_hostname(&self, redact: bool) -> &str {
        if redact {
            "[redacted]"
        } else {
            &self.hostname
        }
    }

    fn display_username(&self, redact: bool) -> &str {
        if redact {
            "[redacted]"
        } else {
            &self.username
        }
    }
}

enum Action {
    Help,
    Version,
    Run(Options),
}

pub(super) fn run(arguments: &[OsString]) -> i32 {
    let action = match parse_arguments(arguments) {
        Ok(action) => action,
        Err(error) => {
            let error = redact_argument_error(error, arguments);
            eprintln!("Machunt CLI: {error}");
            eprintln!("Run osxutility-unified --machunt-report --help for usage.");
            return 2;
        }
    };

    match action {
        Action::Help => {
            print_help();
            0
        }
        Action::Version => {
            println!("machunt v{MACHUNT_VERSION}");
            0
        }
        Action::Run(options) => {
            #[cfg(target_os = "macos")]
            {
                match run_macos(options) {
                    Ok(()) => 0,
                    Err(error) => {
                        eprintln!("Machunt CLI failed: {error}");
                        1
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = options;
                eprintln!("Machunt reports are available on macOS only.");
                2
            }
        }
    }
}

fn parse_arguments(arguments: &[OsString]) -> Result<Action, String> {
    let mut options = Options::default();
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index]
            .to_str()
            .ok_or_else(|| "CLI flags must be valid UTF-8.".to_owned())?;
        match argument {
            "--help" | "-h" => return Ok(Action::Help),
            "--version" | "-v" => return Ok(Action::Version),
            "--deep" => options.deep = true,
            "--json" => options.json = true,
            "--html" => options.html = true,
            "--redact" => options.redact = true,
            "--app-integration" => {
                options.app_integration = true;
                options.no_desktop = true;
            }
            "--no-desktop" => options.no_desktop = true,
            "--native-system-posture" => options.native.system_posture = true,
            "--native-launch-persistence" => options.native.launch_persistence = true,
            "--native-background-items" => options.native.background_items = true,
            "--native-persistence-misc" => options.native.persistence_misc = true,
            "--native-configuration-profiles" => options.native.configuration_profiles = true,
            "--native-kernel-extensions" => options.native.kernel_extensions = true,
            "--native-running-processes" => options.native.running_processes = true,
            "--native-hosts-mappings" => options.native.hosts_mappings = true,
            "--native-suid-files" => options.native.suid_files = true,
            "--native-shell-startup" => options.native.shell_startup = true,
            "--native-known-iocs" => options.native.known_iocs = true,
            "--native-tcc-access" => options.native.tcc_access = true,
            "--native-accounts" => options.native.accounts = true,
            "--native-ssh-keys" => options.native.ssh_keys = true,
            "--native-network-neighborhood" => options.native.network_neighborhood = true,
            "--native-security-updates" => options.native.security_updates = true,
            "--native-environment-persistence" => options.native.environment_persistence = true,
            "--native-trusted-certificates" => options.native.trusted_certificates = true,
            "--output-dir" => {
                index += 1;
                let path = arguments
                    .get(index)
                    .filter(|path| !path.is_empty())
                    .ok_or_else(|| {
                        "--output-dir requires a non-empty directory path.".to_owned()
                    })?;
                options.output_dir = Some(PathBuf::from(path));
            }
            _ => return Err(format!("unknown option {argument:?}.")),
        }
        index += 1;
    }
    Ok(Action::Run(options))
}

fn redact_argument_error(error: String, arguments: &[OsString]) -> String {
    if !arguments
        .iter()
        .any(|argument| argument == std::ffi::OsStr::new("--redact"))
    {
        return error;
    }

    #[cfg(target_os = "macos")]
    {
        return machine_identity()
            .map(|identity| redact_text(&error, &identity.redaction_tokens))
            .unwrap_or_else(|_| {
                "CLI argument error details hidden because --redact is enabled.".to_owned()
            });
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = error;
        "CLI argument error details hidden because --redact is enabled.".to_owned()
    }
}

fn print_help() {
    println!(
        "machunt v{MACHUNT_VERSION} — macOS Threat Hunt & Compromise Assessment (read-only)\n\
Usage: osxutility-unified --machunt-report [options]\n\
\n\
Options:\n\
  --deep              Include bounded 12-hour unified-log triage\n\
  --json              Also write a timestamped JSON report\n\
  --html              Also write a timestamped HTML report\n\
  --redact            Mask hostname and username in reports and diagnostics\n\
  --app-integration   Skip Apple Events, baselines, and standalone-only checks; no Desktop copy\n\
  --native-system-posture       With app integration, skip Rust posture checks\n\
  --native-launch-persistence  With app integration, skip Rust LaunchAgent checks\n\
  --native-background-items    With app integration, skip Rust background-item checks\n\
  --native-persistence-misc    With app integration, skip Rust cron/hook/emond checks\n\
  --native-configuration-profiles With app integration, skip Rust profile checks\n\
  --native-kernel-extensions   With app integration, skip Rust kext/extension checks\n\
  --native-running-processes   With app integration, skip Rust process checks\n\
  --native-hosts-mappings      With app integration, skip Rust Hosts-file checks\n\
  --native-suid-files          With app integration, skip Rust SUID/SGID checks\n\
  --native-shell-startup       With app integration, skip Rust shell-startup checks\n\
  --native-known-iocs          With app integration, skip Rust IOC checks\n\
  --native-tcc-access          With app integration, skip Rust TCC checks\n\
  --native-accounts            With app integration, skip Rust account checks\n\
  --native-ssh-keys            With app integration, skip Rust SSH-key checks\n\
  --native-network-neighborhood With app integration, skip Rust ARP checks\n\
  --native-security-updates    With app integration, skip Rust update checks\n\
  --native-environment-persistence With app integration, skip Rust environment checks\n\
  --native-trusted-certificates With app integration, skip Rust certificate checks\n\
  --output-dir PATH   Write reports to an existing directory (default: current directory)\n\
  --no-desktop        Do not copy reports to ~/Desktop\n\
  --help, -h          Show this help\n\
  --version, -v       Show the CLI version\n\
\n\
Text is always written as machunt_report_<timestamp>.txt. JSON keeps the Machunt Bash v2 \
top-level and finding field names. Rust maps critical/warning/info to crit/med/low, sets \
high to 0, maps category to module, and joins title/detail into message. Score and grade \
use the Rust scanner's scoring semantics. JSON is withheld when findings are incomplete, \
truncated, or hidden, or when any recorded check is incomplete. Complete legacy counts \
cannot then be formed. Files are \
created exclusively; existing files are never overwritten. Native switches only suppress \
the matching Rust collector when --app-integration is also set. Bash v2 JSON cannot encode \
skipped-check notes; consult the always-written text report for integration-mode skips."
    );
}

#[cfg(target_os = "macos")]
fn run_macos(options: Options) -> Result<(), String> {
    let redact = options.redact;
    let identity = match machine_identity() {
        Ok(identity) => identity,
        Err(_) if redact => {
            return Err("Machunt CLI error details hidden because --redact is enabled.".to_owned());
        }
        Err(error) => return Err(error),
    };
    run_macos_with_identity(options, &identity).map_err(|error| {
        if redact {
            redact_text(&error, &identity.redaction_tokens)
        } else {
            error
        }
    })
}

#[cfg(target_os = "macos")]
fn run_macos_with_identity(options: Options, identity: &MachineIdentity) -> Result<(), String> {
    let timestamp = timestamp()?;
    let output_path = match options.output_dir {
        Some(path) => path,
        None => std::env::current_dir()
            .map_err(|error| format!("cannot read the current directory: {error}"))?,
    };
    let output_directory = open_directory(&output_path)?;
    let desktop_directory = if options.no_desktop {
        None
    } else {
        match open_desktop_directory() {
            Ok(directory) => directory,
            Err(error) => {
                emit_cli_error(
                    &format!("Desktop copy unavailable: {error}"),
                    identity,
                    options.redact,
                );
                None
            }
        }
    };

    let mut report = super::scan_for_cli(super::CliScanOptions {
        include_deep_unified_log: options.deep,
        app_integration: options.app_integration,
        native: options.native,
    })?;
    if options.redact {
        redact_report(&mut report, &identity.redaction_tokens);
    }
    let raw_text_report = super::export::text(&report)?;
    let text_report = cli_text_report(
        &raw_text_report,
        &report,
        identity,
        options.redact,
        &timestamp,
    )?;
    let text_name = format!("machunt_report_{timestamp}.txt");
    let report_path = output_directory.path.join(&text_name);
    let (json_report, json_error) = if options.json {
        match bash_v2_json(&report, &report_path, identity, options.redact) {
            Ok(contents) => (Some(contents), None),
            Err(error) => (None, Some(error)),
        }
    } else {
        (None, None)
    };
    let html_report = options
        .html
        .then(|| {
            super::export::html(&report).and_then(|html| {
                cli_html_metadata(&html, &report, identity, options.redact, &timestamp)
            })
        })
        .transpose()?;

    let mut outputs = vec![(text_name, text_report)];
    if let Some(contents) = json_report.as_deref() {
        outputs.push((
            format!("machunt_summary_{timestamp}.json"),
            contents.to_owned(),
        ));
    }
    if let Some(contents) = html_report.as_deref() {
        outputs.push((
            format!("machunt_report_{timestamp}.html"),
            contents.to_owned(),
        ));
    }

    let mut written = Vec::with_capacity(outputs.len());
    for (name, contents) in outputs {
        match write_new_file(&output_directory.handle, &name, &contents) {
            Ok(()) => {
                let written_path = output_directory.path.join(&name).display().to_string();
                let written_path = if options.redact {
                    redact_text(&written_path, &identity.redaction_tokens)
                } else {
                    written_path
                };
                println!("Report written: {written_path}");
                written.push((name, contents));
            }
            Err(error) => {
                return Err(format!(
                    "could not write {}: {error}",
                    output_directory.path.join(name).display()
                ));
            }
        }
    }

    if let Some(desktop) = desktop_directory {
        if !same_directory(&output_directory.handle, &desktop.handle) {
            for (name, contents) in &written {
                if let Err(error) = write_new_file(&desktop.handle, name, contents) {
                    emit_cli_error(
                        &format!("could not copy {name} to Desktop: {error}"),
                        identity,
                        options.redact,
                    );
                }
            }
        }
    }

    print!(
        "{}",
        written
            .iter()
            .find(|(name, _)| name.starts_with("machunt_report_") && name.ends_with(".txt"))
            .map(|(_, content)| content.as_str())
            .unwrap_or_default()
    );
    if let Some(error) = json_error {
        return Err(error);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct CliSeverityCounts {
    critical: usize,
    high: usize,
    medium: usize,
    low: usize,
    unclassified: usize,
}

#[cfg(target_os = "macos")]
impl CliSeverityCounts {
    fn from_report(report: &super::Report) -> Self {
        let mut counts = Self::default();
        for finding in &report.findings {
            match finding.severity {
                "critical" => counts.critical += 1,
                "high" => counts.high += 1,
                "warning" => counts.medium += 1,
                "info" => counts.low += 1,
                _ => counts.unclassified += 1,
            }
        }
        counts
    }
}

#[cfg(target_os = "macos")]
fn emit_cli_error(message: &str, identity: &MachineIdentity, redact: bool) {
    let message = if redact {
        redact_text(message, &identity.redaction_tokens)
    } else {
        message.to_owned()
    };
    eprintln!("Machunt CLI: {message}");
}

#[cfg(target_os = "macos")]
fn bash_v2_json(
    report: &super::Report,
    report_path: &std::path::Path,
    identity: &MachineIdentity,
    redact: bool,
) -> Result<String, String> {
    let incomplete_check = report
        .check_statuses
        .iter()
        .any(|status| status.outcome == super::CheckOutcome::Incomplete);
    if report.truncated
        || report.other_findings != 0
        || report.deep_log_incomplete
        || incomplete_check
    {
        return Err(
            "Bash-compatible JSON was not written: the Rust scan contains incomplete checks, truncated or hidden findings, or incomplete deep-log results, so legacy counts would be incomplete. The text/HTML reports contain the available results."
                .to_owned(),
        );
    }

    let score = report.score.ok_or_else(|| {
        "Bash-compatible JSON was not written: the Rust scan has no score.".to_owned()
    })?;
    let grade = report.grade.as_deref().ok_or_else(|| {
        "Bash-compatible JSON was not written: the Rust scan has no grade.".to_owned()
    })?;
    let report_file = report_path.to_str().ok_or_else(|| {
        "Bash-compatible JSON was not written: report path is not valid UTF-8.".to_owned()
    })?;
    let report_file = if redact {
        redact_text(report_file, &identity.redaction_tokens)
    } else {
        report_file.to_owned()
    };
    let mut counts = LegacyCounts::default();
    let mut findings = Vec::with_capacity(report.findings.len());
    for finding in &report.findings {
        let severity = legacy_severity(finding.severity)?;
        counts.increment(severity);
        let message = if finding.detail.is_empty() {
            finding.title.clone()
        } else {
            format!("{}: {}", finding.title, finding.detail)
        };
        findings.push(serde_json::json!({
            "severity": severity,
            "module": finding.category,
            "message": message,
        }));
    }

    let value = serde_json::json!({
        "tool": "machunt",
        "host": identity.display_hostname(redact),
        "scanned_at": utc_timestamp()?,
        "privileged": unsafe { libc::geteuid() } == 0,
        "report_file": report_file,
        "score": score,
        "grade": grade,
        "counts": {
            "critical": counts.critical,
            "high": counts.high,
            "medium": counts.medium,
            "low": counts.low,
        },
        "findings": findings,
    });
    serde_json::to_string_pretty(&value)
        .map_err(|_| "Bash-compatible JSON report could not be encoded.".to_owned())
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct LegacyCounts {
    critical: usize,
    high: usize,
    medium: usize,
    low: usize,
}

#[cfg(target_os = "macos")]
impl LegacyCounts {
    fn increment(&mut self, severity: &str) {
        match severity {
            "crit" => self.critical += 1,
            "high" => self.high += 1,
            "med" => self.medium += 1,
            "low" => self.low += 1,
            _ => unreachable!("legacy_severity only returns supported severity labels"),
        }
    }
}

#[cfg(target_os = "macos")]
fn legacy_severity(severity: &str) -> Result<&'static str, String> {
    match severity {
        "critical" => Ok("crit"),
        "warning" => Ok("med"),
        "info" => Ok("low"),
        _ => Err(format!(
            "Bash-compatible JSON was not written: unsupported Rust finding severity {severity:?}."
        )),
    }
}

#[cfg(target_os = "macos")]
fn machine_identity() -> Result<MachineIdentity, String> {
    let hostname = host_identity()?;
    let username = command_text("/usr/bin/whoami", &[])
        .or_else(|| std::env::var("USER").ok())
        .or_else(|| {
            std::env::var_os("HOME")
                .and_then(|path| PathBuf::from(path).file_name().map(|name| name.to_owned()))
                .map(|name| name.to_string_lossy().into_owned())
        })
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "Machunt CLI could not determine the current username.".to_owned())?;

    let mut redaction_tokens = vec![hostname.clone(), username.clone()];
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home).to_string_lossy().into_owned();
        if !home.is_empty() {
            redaction_tokens.push(home);
        }
    }
    for key in ["ComputerName", "HostName", "LocalHostName"] {
        if let Some(value) = command_text("/usr/sbin/scutil", &["--get", key]) {
            redaction_tokens.push(value);
        }
    }
    if let Some(value) = command_text("/bin/hostname", &[]) {
        redaction_tokens.push(value);
    }
    redaction_tokens.retain(|value| !value.is_empty());
    redaction_tokens.sort_by_key(|value| std::cmp::Reverse(value.len()));
    redaction_tokens.dedup();

    Ok(MachineIdentity {
        hostname: safe_identity(&hostname),
        username: safe_identity(&username),
        redaction_tokens,
    })
}

#[cfg(target_os = "macos")]
fn redact_report(report: &mut super::Report, tokens: &[String]) {
    for note in &mut report.notes {
        *note = redact_text(note, tokens);
    }
    for finding in &mut report.findings {
        finding.title = redact_text(&finding.title, tokens);
        finding.detail = redact_text(&finding.detail, tokens);
        finding.path = finding.path.as_ref().map(|path| redact_text(path, tokens));
    }
    if let Some(snapshot) = &mut report.baseline_snapshot {
        for item in snapshot {
            *item = redact_text(item, tokens);
        }
    }
}

#[cfg(target_os = "macos")]
fn redact_text(value: &str, tokens: &[String]) -> String {
    let mut redacted = value.to_owned();
    for token in tokens {
        if !token.is_empty() {
            redacted = redact_identity_token(&redacted, token);
        }
    }
    redacted
}

#[cfg(target_os = "macos")]
fn redact_identity_token(value: &str, token: &str) -> String {
    let path_token = token.starts_with('/') || token.starts_with('~');
    let mut output = String::with_capacity(value.len());
    let mut cursor = 0usize;
    while let Some(relative) = value[cursor..].find(token) {
        let start = cursor + relative;
        let end = start + token.len();
        let left_boundary = value[..start]
            .chars()
            .next_back()
            .is_none_or(|character| !identity_token_character(character));
        let right_boundary = value[end..]
            .chars()
            .next()
            .is_none_or(|character| !identity_token_character(character));
        if path_token || (left_boundary && right_boundary) {
            output.push_str(&value[cursor..start]);
            output.push_str("[redacted]");
            cursor = end;
        } else {
            output.push_str(&value[cursor..end]);
            cursor = end;
        }
    }
    output.push_str(&value[cursor..]);
    output
}

#[cfg(target_os = "macos")]
fn identity_token_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '_' | '-' | '.')
}

#[cfg(target_os = "macos")]
fn safe_identity(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(256)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(target_os = "macos")]
fn cli_text_report(
    report: &str,
    scan: &super::Report,
    identity: &MachineIdentity,
    redact: bool,
    timestamp: &str,
) -> Result<String, String> {
    let date = display_date(timestamp);
    let counts = CliSeverityCounts::from_report(scan);
    let completeness = if scan.truncated || scan.other_findings != 0 || scan.deep_log_incomplete {
        "Severity counts cover mapped findings only; this scan is marked incomplete, truncated, or contains hidden findings. Review every scan note and the findings below."
    } else {
        "Severity counts cover mapped findings only. Review the scan notes for collector-specific visibility limits."
    };
    let finding_status = if counts.critical + counts.high == 0 {
        "No mapped critical or high findings were recorded in this pass."
    } else {
        "Review mapped critical and high findings first; a finding is a review signal, not proof of compromise."
    };
    let check_statuses = cli_check_status_text(scan);
    ensure_cli_report_bounded(format!(
        "machunt v{MACHUNT_VERSION}\nHost: {}   User: {}   Date: {date}\nMapped severity counts: {} critical, {} high, {} medium, {} low; {} unclassified\nOther findings not shown: {}\n{completeness}\n{finding_status}\n{check_statuses}Next steps:\n- Review unexpected items against software you trust.\n- Rerun with appropriate privileges if system-owned items may not have been visible.\n- Verify flagged binaries with a trusted reputation source before taking action.\n\n{report}",
        identity.display_hostname(redact),
        identity.display_username(redact),
        counts.critical,
        counts.high,
        counts.medium,
        counts.low,
        counts.unclassified,
        scan.other_findings,
    ))
}

#[cfg(target_os = "macos")]
fn cli_check_status_text(scan: &super::Report) -> String {
    if scan.check_statuses.is_empty() {
        return String::new();
    }

    let mut output = String::new();
    let mut current_section = None;
    for status in &scan.check_statuses {
        if current_section != Some(status.section) {
            if !output.is_empty() {
                output.push('\n');
            }
            output.push_str(status.section);
            output.push_str(" checks:\n");
            current_section = Some(status.section);
        }
        let outcome = match status.outcome {
            super::CheckOutcome::Clear => "CLEAR",
            super::CheckOutcome::Finding => "REVIEW",
            super::CheckOutcome::Incomplete => "INCOMPLETE",
        };
        output.push_str(&format!(
            "- [{outcome}] {}: {}\n",
            status.check, status.summary
        ));
    }
    output.push('\n');
    output
}

#[cfg(target_os = "macos")]
fn display_date(timestamp: &str) -> String {
    format!(
        "{}-{}-{} {}:{}:{}",
        &timestamp[0..4],
        &timestamp[4..6],
        &timestamp[6..8],
        &timestamp[9..11],
        &timestamp[11..13],
        &timestamp[13..15]
    )
}

#[cfg(target_os = "macos")]
fn cli_html_metadata(
    html: &str,
    scan: &super::Report,
    identity: &MachineIdentity,
    redact: bool,
    timestamp: &str,
) -> Result<String, String> {
    let date = display_date(timestamp);
    let counts = CliSeverityCounts::from_report(scan);
    let metadata = format!(
        "<p class=\"muted\">{} · {} · {}</p>",
        escape_html(identity.display_hostname(redact)),
        escape_html(identity.display_username(redact)),
        escape_html(&date)
    );
    let end = html
        .find("</header>")
        .ok_or_else(|| "Machunt HTML report is missing its header boundary.".to_owned())?;
    let mut output = String::with_capacity(html.len() + metadata.len());
    output.push_str(&html[..end]);
    output.push_str(&metadata);
    output.push_str(&html[end..]);

    let mapped_summary = format!(
        "<section class=\"card\"><h2>Mapped severity counts</h2><div class=\"summary\"><span>{} critical</span><span>{} high</span><span>{} medium</span><span>{} low</span><span>{} unclassified</span></div></section>",
        counts.critical, counts.high, counts.medium, counts.low, counts.unclassified
    );
    let header_end = output
        .find("</header>")
        .ok_or_else(|| "Machunt HTML report is missing its header boundary.".to_owned())?
        + "</header>".len();
    output.insert_str(header_end, &mapped_summary);

    let completeness = if scan.truncated || scan.other_findings != 0 || scan.deep_log_incomplete {
        "Severity counts cover mapped findings only; the scan is incomplete, truncated, or has hidden findings. Review all notes and visible findings."
    } else {
        "Severity counts cover mapped findings only. Review notes for collector-specific visibility limits."
    };
    let finding_status = if counts.critical + counts.high == 0 {
        "No mapped critical or high findings were recorded in this pass."
    } else {
        "Review mapped critical and high findings first; a finding is a review signal, not proof of compromise."
    };
    let next_steps = format!(
        "<section class=\"card\"><h2>Next steps</h2><ul><li>{}</li><li>Review unexpected items against software you trust.</li><li>Rerun with appropriate privileges if system-owned items may not have been visible.</li><li>Verify flagged binaries with a trusted reputation source before taking action.</li></ul></section>",
        escape_html(&format!("{completeness} {finding_status}"))
    );
    let check_statuses = cli_check_status_html(scan);
    let footer = output
        .find("<footer>")
        .ok_or_else(|| "Machunt HTML report is missing its footer boundary.".to_owned())?;
    output.insert_str(footer, &check_statuses);
    let footer = output
        .find("<footer>")
        .ok_or_else(|| "Machunt HTML report is missing its footer boundary.".to_owned())?;
    output.insert_str(footer, &next_steps);
    ensure_cli_report_bounded(output)
}

#[cfg(target_os = "macos")]
fn cli_check_status_html(scan: &super::Report) -> String {
    if scan.check_statuses.is_empty() {
        return String::new();
    }

    let mut output = String::new();
    let mut current_section = None;
    for status in &scan.check_statuses {
        if current_section != Some(status.section) {
            if current_section.is_some() {
                output.push_str("</ul></section>");
            }
            output.push_str("<section class=\"card\"><h2>");
            output.push_str(&escape_html(status.section));
            output.push_str(" checks</h2><ul>");
            current_section = Some(status.section);
        }
        let outcome = match status.outcome {
            super::CheckOutcome::Clear => "CLEAR",
            super::CheckOutcome::Finding => "REVIEW",
            super::CheckOutcome::Incomplete => "INCOMPLETE",
        };
        output.push_str("<li><strong>");
        output.push_str(outcome);
        output.push_str(" · ");
        output.push_str(&escape_html(status.check));
        output.push_str(":</strong> ");
        output.push_str(&escape_html(status.summary));
        output.push_str("</li>");
    }
    output.push_str("</ul></section>");
    output
}

#[cfg(target_os = "macos")]
fn ensure_cli_report_bounded(output: String) -> Result<String, String> {
    if output.len() > MAX_CLI_REPORT_BYTES {
        Err("Machunt CLI report exceeds the 2 MiB output limit.".to_owned())
    } else {
        Ok(output)
    }
}

#[cfg(target_os = "macos")]
fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(target_os = "macos")]
fn host_identity() -> Result<String, String> {
    command_text("/usr/sbin/scutil", &["--get", "ComputerName"])
        .or_else(|| command_text("/bin/hostname", &[]))
        .ok_or_else(|| {
            "Bash-compatible JSON was not written: host identity could not be read.".to_owned()
        })
}

#[cfg(target_os = "macos")]
fn command_text(program: &str, arguments: &[&str]) -> Option<String> {
    use std::process::Command;

    let output = Command::new(program).args(arguments).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!value.is_empty()).then_some(value)
}

#[cfg(target_os = "macos")]
fn utc_timestamp() -> Result<String, String> {
    use std::process::Command;

    let output = Command::new("/bin/date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .map_err(|error| format!("cannot obtain JSON scan timestamp: {error}"))?;
    if !output.status.success() {
        return Err(
            "Bash-compatible JSON was not written: UTC timestamp generation failed.".to_owned(),
        );
    }
    let value = String::from_utf8(output.stdout)
        .map_err(|_| "Bash-compatible JSON was not written: invalid UTC timestamp.".to_owned())?;
    let value = value.trim();
    if value.len() != 20
        || value.as_bytes()[4] != b'-'
        || value.as_bytes()[7] != b'-'
        || value.as_bytes()[10] != b'T'
        || value.as_bytes()[13] != b':'
        || value.as_bytes()[16] != b':'
        || value.as_bytes()[19] != b'Z'
        || value
            .bytes()
            .enumerate()
            .any(|(index, byte)| ![4, 7, 10, 13, 16, 19].contains(&index) && !byte.is_ascii_digit())
    {
        return Err("Bash-compatible JSON was not written: invalid UTC timestamp.".to_owned());
    }
    Ok(value.to_owned())
}

#[cfg(target_os = "macos")]
struct OutputDirectory {
    handle: std::fs::File,
    path: PathBuf,
}

#[cfg(target_os = "macos")]
fn open_directory(path: &std::path::Path) -> Result<OutputDirectory, String> {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("cannot read the current directory: {error}"))?
            .join(path)
    };
    let handle = std::fs::File::open(&path)
        .map_err(|error| format!("cannot open output directory {}: {error}", path.display()))?;
    if !handle
        .metadata()
        .map_err(|error| {
            format!(
                "cannot inspect output directory {}: {error}",
                path.display()
            )
        })?
        .is_dir()
    {
        return Err(format!(
            "output path is not a directory: {}",
            path.display()
        ));
    }
    Ok(OutputDirectory { handle, path })
}

#[cfg(target_os = "macos")]
fn open_desktop_directory() -> Result<Option<OutputDirectory>, String> {
    let Some(home) = std::env::var_os("HOME") else {
        return Ok(None);
    };
    let path = PathBuf::from(home).join("Desktop");
    open_directory(&path).map(Some)
}

#[cfg(target_os = "macos")]
fn timestamp() -> Result<String, String> {
    use std::process::Command;

    let output = Command::new("/bin/date")
        .arg("+%Y%m%d_%H%M%S")
        .output()
        .map_err(|error| format!("cannot obtain report timestamp: {error}"))?;
    if !output.status.success() {
        return Err("the system date command could not generate a timestamp.".to_owned());
    }
    let value = String::from_utf8(output.stdout)
        .map_err(|_| "the system date command returned an invalid timestamp.".to_owned())?;
    let value = value.trim();
    if value.len() != 15
        || value.as_bytes()[8] != b'_'
        || value
            .bytes()
            .enumerate()
            .any(|(index, byte)| index != 8 && !byte.is_ascii_digit())
    {
        return Err("the system date command returned an invalid timestamp.".to_owned());
    }
    Ok(value.to_owned())
}

#[cfg(target_os = "macos")]
fn write_new_file(directory: &std::fs::File, name: &str, contents: &str) -> Result<(), String> {
    use std::ffi::CString;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd};

    let name =
        CString::new(name).map_err(|_| "report filename contains a null byte.".to_owned())?;
    let descriptor = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600,
        )
    };
    if descriptor < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mut file = unsafe { std::fs::File::from_raw_fd(descriptor) };
    file.write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
fn same_directory(left: &std::fs::File, right: &std::fs::File) -> bool {
    use std::os::unix::fs::MetadataExt;

    match (left.metadata(), right.metadata()) {
        (Ok(left), Ok(right)) => left.dev() == right.dev() && left.ino() == right.ino(),
        _ => false,
    }
}
