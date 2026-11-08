const HELP: &str = r#"Kudu CLI — Rust command host

Usage:
  antidefender-cli --cli <command> [subcommand] [options]

Migrated command groups:
  config          Read and update Kudu settings
  cve list        List known cloud vulnerability results
  debloat scan    List supported removable AppX packages (read-only)
  disk            List drives and analyze disk usage
  drivers         Scan and manage supported driver updates
  history         Read or clear scan history
  leftovers       Scan uninstall leftovers and clean reviewed candidates
  malware scan    Scan for malware; quarantine list is read-only
  metrics         Print Prometheus metrics
  metrics-server  Start the HTTP metrics endpoint
  network         Scan or clean supported network items
  perf            Read system information and manage processes
  privacy         Scan or apply supported privacy settings
  programs        List installed programs
  registry        Scan or fix supported registry findings
  repair          Run supported Windows repair operations
  restore-point   Create a Windows restore point
  services        Scan or update Windows service settings
  startup         Read or manage startup items
  updates         Check for and install supported software updates

Global options:
  --json          Output as JSON where supported
  --verbose       Show detailed progress
  -q, --quiet     Suppress progress output
  -h, --help      Show this help
  -v, --version   Show the Kudu CLI compatibility version

Only commands listed by this Rust host are available here; commands not yet
migrated are rejected without invoking the legacy implementation."#;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GlobalAction {
    Help,
    Version,
}

pub(crate) fn handle(args: &[String]) -> Option<Result<(), (u8, String)>> {
    let action = global_action(args)?;
    match action {
        GlobalAction::Help => {
            println!("{HELP}");
            Some(Ok(()))
        }
        GlobalAction::Version => {
            println!("Kudu v{}", super::KUDU_CLI_VERSION);
            Some(Ok(()))
        }
    }
}

fn global_action(args: &[String]) -> Option<GlobalAction> {
    let cli_index = args.iter().position(|argument| argument == "--cli")?;
    let cli_args = &args[cli_index + 1..];
    if cli_args
        .iter()
        .any(|argument| matches!(argument.as_str(), "--help" | "-h"))
    {
        Some(GlobalAction::Help)
    } else if cli_args
        .iter()
        .any(|argument| matches!(argument.as_str(), "--version" | "-v"))
    {
        Some(GlobalAction::Version)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{global_action, GlobalAction};

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn global_help_and_version_only_apply_to_cli_mode() {
        assert_eq!(
            global_action(&args(&["--cli", "--json", "--help"])),
            Some(GlobalAction::Help)
        );
        assert_eq!(
            global_action(&args(&["--cli", "--version"])),
            Some(GlobalAction::Version)
        );
        assert_eq!(global_action(&args(&["--Mode", "Audit", "--help"])), None);
    }

    #[test]
    fn help_takes_precedence_over_version_like_upstream() {
        assert_eq!(
            global_action(&args(&["--cli", "--version", "--help"])),
            Some(GlobalAction::Help)
        );
    }
}
