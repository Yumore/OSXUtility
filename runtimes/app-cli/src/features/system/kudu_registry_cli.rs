use app_core::kudu_registry_cleaner::{
    KuduRegistryCleanerProvider, KuduRegistryCleanerSafetyProvider, RegistryEntry,
    RegistryFixResult, RegistryRisk,
};
use app_platform_windows::{
    WindowsKuduRecovery, WindowsKuduRegistryBackup, WindowsKuduRegistryCleaner,
};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RegistryCliAction {
    Scan,
    Fix,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct RegistryCliOptions {
    json: bool,
    quiet: bool,
    verbose: bool,
    help: bool,
    version: bool,
    all: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let options = parse_options(args);
    if options.help {
        println!("Usage: kudu --cli registry <scan|fix> [--all] [--json]");
        return Ok(());
    }
    if options.version {
        println!("Kudu v{}", crate::KUDU_CLI_VERSION);
        return Ok(());
    }
    if options.verbose && options.quiet {
        if options.json {
            println!(
                "{}",
                json!({
                    "error": "invalid_args",
                    "message": "--verbose and --quiet are mutually exclusive"
                })
            );
            return Err((2, String::new()));
        }
        return Err((
            2,
            "Error: --verbose and --quiet are mutually exclusive.".to_owned(),
        ));
    }
    match parse_action(args) {
        Some(RegistryCliAction::Scan) => {
            let cleaner = WindowsKuduRegistryCleaner::new(Arc::new(ReadOnlyRegistrySafety));
            run_scan(&cleaner, options)
        }
        Some(RegistryCliAction::Fix) => {
            let cleaner = WindowsKuduRegistryCleaner::with_stores(
                Arc::new(WindowsKuduRegistryBackup),
                Arc::new(WindowsKuduRecovery),
            );
            run_fix(&cleaner, options)
        }
        None => report_usage(args),
    }
}

fn parse_action(args: &[String]) -> Option<RegistryCliAction> {
    args.iter()
        .find(|argument| {
            !matches!(
                argument.as_str(),
                "--all"
                    | "--include-cache-resets"
                    | "--include-maintenance"
                    | "--json"
                    | "--verbose"
                    | "--quiet"
                    | "-q"
                    | "--help"
                    | "-h"
                    | "--version"
                    | "-v"
            )
        })
        .and_then(|argument| match argument.as_str() {
            "scan" => Some(RegistryCliAction::Scan),
            "fix" => Some(RegistryCliAction::Fix),
            _ => None,
        })
}

fn run_scan(
    provider: &dyn KuduRegistryCleanerProvider,
    options: RegistryCliOptions,
) -> Result<(), (u8, String)> {
    cli_log(options, "Scanning registry...");
    let started = Instant::now();
    let entries = provider.scan().map_err(|error| {
        if options.json {
            println!("{}", json!({ "error": error }));
            (1, String::new())
        } else {
            (1, format!("Error: {error}"))
        }
    })?;
    if options.verbose {
        cli_verbose(
            options,
            &format!(
                "Registry scan completed in {}ms",
                started.elapsed().as_millis()
            ),
        );
    }
    if options.json {
        print_json(&registry_scan_json(&entries));
    } else if !options.quiet {
        for line in registry_scan_text(&entries) {
            println!("{line}");
        }
    }
    Ok(())
}

fn run_fix(
    provider: &dyn KuduRegistryCleanerProvider,
    options: RegistryCliOptions,
) -> Result<(), (u8, String)> {
    cli_log(options, "Scanning registry...");
    let started = Instant::now();
    let entries = provider.scan().map_err(|error| {
        if options.json {
            println!("{}", json!({ "error": error }));
            (1, String::new())
        } else {
            (1, format!("Error: {error}"))
        }
    })?;
    if options.verbose {
        cli_verbose(
            options,
            &format!(
                "Registry scan completed in {}ms",
                started.elapsed().as_millis()
            ),
        );
    }
    if entries.is_empty() {
        if options.json {
            print_json(&json!({ "message": "No issues found" }));
        } else if !options.quiet {
            println!("No registry issues found.");
        }
        return Ok(());
    }

    let to_fix = select_registry_fix_entries(&entries, options.all);
    cli_log(
        options,
        &format!("Fixing {} of {} issues...", to_fix.len(), entries.len()),
    );
    let entry_ids = to_fix
        .iter()
        .map(|entry| entry.id.clone())
        .collect::<Vec<_>>();
    let show_progress = !options.quiet && !options.json;
    let result = provider
        .fix(&entry_ids, &mut |current, total, _label| {
            if show_progress {
                print!("\r  Progress: {current}/{total}");
                let _ = std::io::Write::flush(&mut std::io::stdout());
            }
        })
        .map_err(|error| {
            if options.json {
                println!("{}", json!({ "error": error }));
                (1, String::new())
            } else {
                (1, format!("Error: {error}"))
            }
        })?;
    if show_progress {
        println!();
    }
    write_fix_result(&result, options);
    let exit_code = registry_fix_exit_code(&result);
    if exit_code == 0 {
        Ok(())
    } else {
        Err((exit_code, String::new()))
    }
}

fn select_registry_fix_entries(entries: &[RegistryEntry], all: bool) -> Vec<RegistryEntry> {
    entries
        .iter()
        .filter(|entry| all || entry.risk == RegistryRisk::High)
        .cloned()
        .collect()
}

fn write_fix_result(result: &RegistryFixResult, options: RegistryCliOptions) {
    if options.json {
        print_json(&json!(result));
    } else if !options.quiet {
        let failures = serde_json::to_string(&result.failures).unwrap_or_else(|_| "[]".to_owned());
        println!("  fixed: {}", result.fixed);
        println!("  failed: {}", result.failed);
        println!("  failures: {failures}");
    }
}

fn registry_fix_exit_code(result: &RegistryFixResult) -> u8 {
    if result.failed == 0 {
        0
    } else if result.fixed > 0 {
        4
    } else {
        1
    }
}

fn report_usage(args: &[String]) -> Result<(), (u8, String)> {
    const USAGE: &str = "kudu --cli registry <scan|fix> [--all] [--json]";
    if args.iter().any(|argument| argument == "--json") {
        println!("{}", json!({ "error": "invalid_usage", "usage": USAGE }));
        Err((2, String::new()))
    } else {
        Err((2, format!("Usage: {USAGE}")))
    }
}

fn parse_options(args: &[String]) -> RegistryCliOptions {
    RegistryCliOptions {
        json: args.iter().any(|argument| argument == "--json"),
        quiet: args
            .iter()
            .any(|argument| argument == "--quiet" || argument == "-q"),
        verbose: args.iter().any(|argument| argument == "--verbose"),
        help: args
            .iter()
            .any(|argument| argument == "--help" || argument == "-h"),
        version: args
            .iter()
            .any(|argument| argument == "--version" || argument == "-v"),
        all: args.iter().any(|argument| argument == "--all"),
    }
}

fn registry_scan_json(entries: &[RegistryEntry]) -> Value {
    json!({
        "entries": entries,
        "count": entries.len(),
    })
}

fn registry_scan_text(entries: &[RegistryEntry]) -> Vec<String> {
    let mut lines = vec![format!("Found {} registry issues", entries.len())];
    lines.extend(entries.iter().map(|entry| {
        format!(
            "  [{}] {} — {}",
            risk_name(entry.risk),
            entry.key_path,
            entry.issue
        )
    }));
    lines
}

fn risk_name(risk: app_core::kudu_registry_cleaner::RegistryRisk) -> &'static str {
    match risk {
        app_core::kudu_registry_cleaner::RegistryRisk::Low => "low",
        app_core::kudu_registry_cleaner::RegistryRisk::Medium => "medium",
        app_core::kudu_registry_cleaner::RegistryRisk::High => "high",
    }
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_owned())
    );
}

fn cli_log(options: RegistryCliOptions, message: &str) {
    if options.quiet {
        return;
    }
    if options.json {
        eprintln!("{message}");
    } else {
        println!("{message}");
    }
}

fn cli_verbose(options: RegistryCliOptions, message: &str) {
    if options.verbose {
        if options.json {
            eprintln!("  [verbose] {message}");
        } else {
            println!("  [verbose] {message}");
        }
    }
}

struct ReadOnlyRegistrySafety;

impl KuduRegistryCleanerSafetyProvider for ReadOnlyRegistrySafety {
    fn create_backup(
        &self,
        _entries: &[RegistryEntry],
        _full: bool,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        Err("Registry CLI is read-only; no backup or mutation is allowed.".to_owned())
    }

    fn record_dword_change(
        &self,
        _key: &str,
        _name: &str,
        _label: &str,
        _before: Option<u32>,
        _after: Option<u32>,
        _apply: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        Err("Registry CLI is read-only; no recovery journal or mutation is allowed.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::kudu_registry_cleaner::{
        RegistryEntryType, RegistryFixAction, RegistryFixOperation, RegistryRisk,
    };

    fn entry() -> RegistryEntry {
        RegistryEntry {
            id: "scan-id".to_owned(),
            entry_type: RegistryEntryType::Broken,
            key_path: r"HKLM\Software\Example".to_owned(),
            value_name: "Path".to_owned(),
            issue: "Path points to a missing file".to_owned(),
            risk: RegistryRisk::High,
            selected: true,
            fix: Some(RegistryFixAction {
                op: RegistryFixOperation::DeleteValue,
                key: None,
                value: None,
                reg_type: None,
                data: None,
            }),
        }
    }

    #[test]
    fn reads_global_scan_options_without_treating_them_as_parameters() {
        assert_eq!(
            parse_options(&[
                "--json".to_owned(),
                "scan".to_owned(),
                "--quiet".to_owned(),
                "--verbose".to_owned(),
            ]),
            RegistryCliOptions {
                json: true,
                quiet: true,
                verbose: true,
                help: false,
                version: false,
                all: false,
            }
        );
    }

    #[test]
    fn parses_registry_scan_and_fix_actions_with_global_options() {
        assert_eq!(
            parse_action(&["--json".to_owned(), "scan".to_owned()]),
            Some(RegistryCliAction::Scan)
        );
        assert_eq!(
            parse_action(&["fix".to_owned(), "--all".to_owned()]),
            Some(RegistryCliAction::Fix)
        );
        assert_eq!(parse_action(&["unknown".to_owned()]), None);
    }

    #[test]
    fn default_fix_selection_is_high_risk_and_all_includes_every_risk() {
        let mut medium = entry();
        medium.id = "medium-id".to_owned();
        medium.risk = RegistryRisk::Medium;
        let entries = [entry(), medium];

        assert_eq!(
            select_registry_fix_entries(&entries, false)
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            vec!["scan-id"]
        );
        assert_eq!(select_registry_fix_entries(&entries, true).len(), 2);
    }

    #[test]
    fn registry_fix_exit_code_matches_legacy_partial_result_contract() {
        assert_eq!(
            registry_fix_exit_code(&RegistryFixResult {
                fixed: 0,
                failed: 0,
                failures: Vec::new(),
            }),
            0
        );
        assert_eq!(
            registry_fix_exit_code(&RegistryFixResult {
                fixed: 1,
                failed: 1,
                failures: Vec::new(),
            }),
            4
        );
        assert_eq!(
            registry_fix_exit_code(&RegistryFixResult {
                fixed: 0,
                failed: 1,
                failures: Vec::new(),
            }),
            1
        );
    }

    #[test]
    fn json_scan_matches_upstream_entries_and_count_shape() {
        let output = registry_scan_json(&[entry()]);
        assert_eq!(output["count"], 1);
        assert_eq!(output["entries"][0]["id"], "scan-id");
        assert_eq!(output["entries"][0]["type"], "broken");
        assert_eq!(output["entries"][0]["keyPath"], r"HKLM\Software\Example");
        assert_eq!(output["entries"][0]["valueName"], "Path");
        assert_eq!(output["entries"][0]["risk"], "high");
        assert_eq!(output["entries"][0]["selected"], true);
        assert_eq!(output["entries"][0]["fix"]["op"], "delete-value");
        assert!(output["entries"][0].get("key_path").is_none());
    }

    #[test]
    fn text_scan_matches_upstream_summary_and_issue_lines() {
        assert_eq!(
            registry_scan_text(&[entry()]),
            vec![
                "Found 1 registry issues".to_owned(),
                "  [high] HKLM\\Software\\Example — Path points to a missing file".to_owned(),
            ]
        );
        assert_eq!(
            registry_scan_text(&[]),
            vec!["Found 0 registry issues".to_owned()]
        );
    }
}
