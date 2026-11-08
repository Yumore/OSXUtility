use app_core::kudu_leftovers::{
    is_windows_absolute_path, normalize_windows_path_exact, validate_leftovers_clean_request,
    KuduLeftoversCleanResult, KuduLeftoversCleaner, KuduLeftoversScanResult, KuduLeftoversScanner,
    MAX_LEFTOVER_CLEAN_ITEMS,
};
use app_platform_windows::WindowsKuduLeftoversScanner;
use serde_json::{json, Value};

const LEFTOVERS_USAGE: &str =
    "Usage: kudu --cli leftovers scan [--json] | leftovers clean --path <path> [--path <path> ...]";
const STALE_SELECTION_MESSAGE: &str = "Selected paths are not present in the current safe leftover scan. Run leftovers scan --json and review the paths again.";

#[derive(Clone, Debug, Eq, PartialEq)]
enum LeftoversCliAction {
    Help,
    Version,
    Scan,
    Clean(Vec<String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LeftoversCliCommand {
    action: LeftoversCliAction,
    json: bool,
    quiet: bool,
    verbose: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        LeftoversCliAction::Help => {
            println!("{LEFTOVERS_USAGE}");
        }
        LeftoversCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        LeftoversCliAction::Scan => {
            cli_log(
                command.json,
                command.quiet,
                "Scanning for uninstall leftovers...",
            );
            let scanner = WindowsKuduLeftoversScanner::default();
            let result = match scanner.scan() {
                Ok(result) => result,
                Err(message) => {
                    return report_error(args, 1, "scan_failed", &message);
                }
            };
            write_result(&result, command.json, command.quiet, command.verbose);
            if !command.quiet {
                eprintln!(
                    "Updated Kudu app-data leftover-owners.json; no candidate files were deleted or quarantined."
                );
            }
        }
        LeftoversCliAction::Clean(paths) => {
            let scanner = WindowsKuduLeftoversScanner::default();
            cli_log(
                command.json,
                command.quiet,
                "Scanning for uninstall leftovers...",
            );
            let scan = match scanner.scan() {
                Ok(result) => result,
                Err(message) => return report_error(args, 1, "scan_failed", &message),
            };
            let normalized_paths = match validate_leftovers_clean_request(&scan.session_id, &paths)
            {
                Ok(paths) => paths,
                Err(message) => return report_error(args, 2, "invalid_usage", &message),
            };
            let matched = scan
                .results
                .iter()
                .flat_map(|category| category.items.iter())
                .filter(|item| normalized_paths.contains(&normalized_exact_path_key(&item.path)))
                .count();
            if matched != normalized_paths.len() {
                return report_stale_selection(args);
            }
            cli_log(
                command.json,
                command.quiet,
                &format!("Cleaning {} reviewed items...", normalized_paths.len()),
            );
            let result = match scanner.clean_selected_paths(&scan.session_id, &paths) {
                Ok(result) => result,
                Err(message) if message == STALE_SELECTION_MESSAGE => {
                    return report_stale_selection(args);
                }
                Err(message) => return report_error(args, 1, "clean_failed", &message),
            };
            let exit_code = clean_exit_code(&result);
            write_clean_result(&result, command.json, command.quiet);
            if exit_code != 0 {
                return Err((exit_code, String::new()));
            }
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<LeftoversCliCommand, String> {
    let mut json = false;
    let mut quiet = false;
    let mut verbose = false;
    let mut help = false;
    let mut version = false;
    let mut positional = Vec::new();
    let mut paths = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--verbose" => verbose = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--path" => {
                if positional.as_slice() != ["clean"] {
                    return Err(LEFTOVERS_USAGE.to_owned());
                }
                let Some(path) = args.get(index + 1) else {
                    return Err(LEFTOVERS_USAGE.to_owned());
                };
                if !is_windows_absolute_path(path)
                    || path.contains('*')
                    || path.contains('?')
                    || path.len() > 32 * 1024
                {
                    return Err(LEFTOVERS_USAGE.to_owned());
                }
                paths.push(path.clone());
                index += 1;
            }
            value if value.starts_with('-') => {
                return Err(format!("不支持的 leftovers 参数：{value}"));
            }
            value => positional.push(value),
        }
        index += 1;
    }
    let action = if help {
        LeftoversCliAction::Help
    } else if version {
        LeftoversCliAction::Version
    } else if positional.as_slice() == ["scan"] && paths.is_empty() {
        LeftoversCliAction::Scan
    } else if positional.as_slice() == ["clean"]
        && !paths.is_empty()
        && paths.len() <= MAX_LEFTOVER_CLEAN_ITEMS
    {
        LeftoversCliAction::Clean(paths)
    } else {
        return Err(LEFTOVERS_USAGE.to_owned());
    };
    Ok(LeftoversCliCommand {
        action,
        json,
        quiet,
        verbose,
    })
}

fn write_result(result: &KuduLeftoversScanResult, json_output: bool, quiet: bool, verbose: bool) {
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(result).unwrap_or_else(|_| "null".to_owned())
        );
        return;
    }
    if !quiet {
        print!("{}", render_text(result, verbose));
    }
}

fn write_clean_result(result: &KuduLeftoversCleanResult, json_output: bool, quiet: bool) {
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(result).unwrap_or_else(|_| "null".to_owned())
        );
    } else if !quiet {
        println!("  totalCleaned: {}", result.total_cleaned);
        println!("  filesDeleted: {}", result.files_deleted);
        println!("  filesSkipped: {}", result.files_skipped);
        println!("  needsElevation: {}", result.needs_elevation);
        if !result.errors.is_empty() {
            println!(
                "  errors: {}",
                serde_json::to_string(&result.errors).unwrap_or_else(|_| "[]".to_owned())
            );
        }
    }
}

fn clean_exit_code(result: &KuduLeftoversCleanResult) -> u8 {
    if result.errors.is_empty() {
        0
    } else if result.needs_elevation {
        3
    } else if result.files_deleted > 0 {
        4
    } else {
        1
    }
}

fn normalized_exact_path_key(path: &str) -> String {
    normalize_windows_path_exact(path)
        .trim_end_matches(['\\', '/'])
        .to_owned()
}

fn report_stale_selection<T>(args: &[String]) -> Result<T, (u8, String)> {
    if args.iter().any(|argument| argument == "--json") {
        println!("{}", json!({"error": STALE_SELECTION_MESSAGE}));
        Err((2, String::new()))
    } else {
        Err((2, STALE_SELECTION_MESSAGE.to_owned()))
    }
}

fn render_text(result: &KuduLeftoversScanResult, verbose: bool) -> String {
    let mut output = format!(
        "Found {} leftover items ({})\n",
        result.total_items,
        format_bytes(result.total_size)
    );
    for category in &result.results {
        output.push_str(&format!(
            "  {}: {} items, {}\n",
            category.subcategory,
            category.item_count,
            format_bytes(category.total_size)
        ));
        if verbose {
            for item in &category.items {
                output.push_str(&format!(
                    "    {} ({})\n",
                    item.path,
                    format_bytes(item.size)
                ));
            }
        }
    }
    output
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_owned();
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    let unit_index = ((u64::BITS - bytes.leading_zeros() - 1) / 10) as usize;
    let unit_index = unit_index.min(units.len() - 1);
    let amount = bytes as f64 / 1024f64.powi(unit_index as i32);
    format!("{amount:.2} {}", units[unit_index])
}

fn cli_log(json_output: bool, quiet: bool, message: &str) {
    if quiet {
        return;
    }
    if json_output {
        eprintln!("{message}");
    } else {
        println!("{message}");
    }
}

fn report_error<T>(
    args: &[String],
    code: u8,
    kind: &str,
    message: &str,
) -> Result<T, (u8, String)> {
    if args.iter().any(|argument| argument == "--json") {
        println!(
            "{}",
            serde_json::to_string_pretty(&error_json(kind, message))
                .unwrap_or_else(|_| "null".to_owned())
        );
        Err((code, String::new()))
    } else {
        Err((code, message.to_owned()))
    }
}

fn error_json(kind: &str, message: &str) -> Value {
    json!({ "error": kind, "message": message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::kudu_leftovers::{
        KuduLeftoverCategoryResult, KuduLeftoverCleanError, KuduLeftoverItem,
        KUDU_LEFTOVERS_CATEGORY,
    };

    #[test]
    fn parses_scan_flags_and_explicit_clean_path_selections() {
        let command = parse_command(&[
            "scan".to_owned(),
            "--json".to_owned(),
            "--verbose".to_owned(),
        ])
        .unwrap();
        assert_eq!(
            command,
            LeftoversCliCommand {
                action: LeftoversCliAction::Scan,
                json: true,
                quiet: false,
                verbose: true
            }
        );
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            LeftoversCliAction::Help
        );
        assert_eq!(
            parse_command(&[
                "clean".to_owned(),
                "--path".to_owned(),
                r"C:\Users\owner\AppData\Local\Old App\Cache".to_owned(),
                "--path".to_owned(),
                r"C:\ProgramData\Old App\Cache".to_owned(),
                "--json".to_owned(),
            ])
            .unwrap()
            .action,
            LeftoversCliAction::Clean(vec![
                r"C:\Users\owner\AppData\Local\Old App\Cache".to_owned(),
                r"C:\ProgramData\Old App\Cache".to_owned(),
            ])
        );
        assert!(parse_command(&["clean".to_owned()]).is_err());
        assert!(parse_command(&["clean".to_owned(), "--path".to_owned()]).is_err());
        assert!(parse_command(&[
            "clean".to_owned(),
            "--path".to_owned(),
            "relative".to_owned()
        ])
        .is_err());
        assert!(parse_command(&["scan".to_owned(), "--bad".to_owned()]).is_err());
        assert!(parse_command(&["scan".to_owned(), "unexpected".to_owned()]).is_err());
        assert!(parse_command(&[
            "clean".to_owned(),
            "--path".to_owned(),
            r"C:\Users\*\Cache".to_owned(),
        ])
        .is_err());
        assert!(parse_command(&[
            "--path".to_owned(),
            r"C:\Users\owner\Cache".to_owned(),
            "clean".to_owned(),
        ])
        .is_err());
    }

    #[test]
    fn scan_json_and_text_outputs_preserve_totals_and_candidate_details() {
        let item = KuduLeftoverItem {
            id: "leftover-1".to_owned(),
            path: r"C:\Users\owner\AppData\Local\Old App\Cache".to_owned(),
            size: 1_024,
            category: KUDU_LEFTOVERS_CATEGORY.to_owned(),
            subcategory: "AppData Local".to_owned(),
            last_modified: 1_000,
            recency_cutoff: 2_000,
            selected: false,
        };
        let result =
            KuduLeftoversScanResult::from_results(vec![KuduLeftoverCategoryResult::from_items(
                "AppData Local",
                vec![item],
            )]);
        let json: Value = serde_json::to_value(&result).unwrap();
        assert_eq!(json["totalItems"], 1);
        assert_eq!(json["totalSize"], 1_024);
        assert_eq!(json["results"][0]["items"][0]["recencyCutoff"], 2_000);
        assert_eq!(
            error_json("scan_failed", "scan message"),
            serde_json::json!({
                "error": "scan_failed",
                "message": "scan message"
            })
        );

        let text = render_text(&result, false);
        assert!(text.contains("Found 1 leftover items (1.00 KB)"));
        assert!(text.contains("AppData Local: 1 items, 1.00 KB"));
    }

    #[test]
    fn byte_formatter_handles_zero_and_large_sizes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1_024), "1.00 KB");
        assert_eq!(format_bytes(1_048_576), "1.00 MB");
    }

    #[test]
    fn clean_exit_status_preserves_partial_and_total_failure_contracts() {
        let partial = KuduLeftoversCleanResult {
            files_deleted: 1,
            files_skipped: 1,
            errors: vec![KuduLeftoverCleanError {
                path: r"C:\Cache".to_owned(),
                reason: "locked".to_owned(),
            }],
            ..KuduLeftoversCleanResult::default()
        };
        assert_eq!(clean_exit_code(&partial), 4);
        let failed = KuduLeftoversCleanResult {
            files_skipped: 1,
            errors: partial.errors.clone(),
            ..KuduLeftoversCleanResult::default()
        };
        assert_eq!(clean_exit_code(&failed), 1);
    }
}
