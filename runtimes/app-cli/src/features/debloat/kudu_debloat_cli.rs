use app_core::kudu_debloater::{
    scan_installed_packages, validate_selected_packages, KuduBloatwareCandidate,
    REMOVE_CONFIRMATION_PHRASE, REMOVE_PROVISIONED_CONFIRMATION_PHRASE,
};
use app_core::win11_debloat::Win11DebloatAppRemovalStatus;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const USAGE: &str = "kudu --cli debloat scan [--json] [--quiet] | debloat remove (--package <package-name>... | --all) --confirm \"REMOVE BLOATWARE\" [--remove-provisioned --confirm-provisioned \"REMOVE PROVISIONED BLOATWARE\"] [--json] [--quiet]";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DebloatCliAction {
    Help,
    Version,
    Scan,
    Remove,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DebloatCliCommand {
    action: DebloatCliAction,
    json: bool,
    quiet: bool,
    remove_all: bool,
    package_names: Vec<String>,
    confirmation: Option<String>,
    remove_provisioned: bool,
    provisioned_confirmation: Option<String>,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(()) => {
            return Err(report_usage(
                args.iter().any(|argument| argument == "--json"),
            ))
        }
    };

    match command.action {
        DebloatCliAction::Help => println!("Usage: {USAGE}"),
        DebloatCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        DebloatCliAction::Scan => {
            cli_log(&command, "Scanning for bloatware...");
            let apps = scan_current_user_apps()
                .map_err(|message| report_error(command.json, 1, "operation_failed", &message))?;
            if command.json {
                print_json(&scan_json(&apps));
            } else if !command.quiet {
                println!("Found {} removable apps", apps.len());
                for app in &apps {
                    println!("  {}", app_text(app));
                }
            }
        }
        DebloatCliAction::Remove => return run_remove(&command),
    }

    Ok(())
}

fn parse_command(args: &[String]) -> Result<DebloatCliCommand, ()> {
    let mut json_output = false;
    let mut quiet = false;
    let mut remove_all = false;
    let mut help = false;
    let mut version = false;
    let mut package_names = Vec::new();
    let mut confirmation = None;
    let mut remove_provisioned = false;
    let mut provisioned_confirmation = None;
    let mut positional = Vec::new();
    let mut index = 0;

    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "--json" => json_output = true,
            "--quiet" | "-q" => quiet = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--all" => remove_all = true,
            "--remove-provisioned" => remove_provisioned = true,
            "--package" | "--confirm" | "--confirm-provisioned" => {
                index += 1;
                let value = args.get(index).ok_or(())?;
                if value.is_empty() || value.starts_with('-') {
                    return Err(());
                }
                if argument == "--package" {
                    package_names.push(value.clone());
                } else if argument == "--confirm" {
                    if confirmation.replace(value.clone()).is_some() {
                        return Err(());
                    }
                } else if provisioned_confirmation.replace(value.clone()).is_some() {
                    return Err(());
                }
            }
            value if value.starts_with('-') => return Err(()),
            _ => positional.push(argument.to_owned()),
        }
        index += 1;
    }

    let action = if help {
        DebloatCliAction::Help
    } else if version {
        DebloatCliAction::Version
    } else {
        match positional.as_slice() {
            [action] if action == "scan" => DebloatCliAction::Scan,
            [action] if action == "remove" => DebloatCliAction::Remove,
            _ => return Err(()),
        }
    };

    match action {
        DebloatCliAction::Scan
            if remove_all
                || !package_names.is_empty()
                || confirmation.is_some()
                || remove_provisioned
                || provisioned_confirmation.is_some() =>
        {
            return Err(())
        }
        DebloatCliAction::Remove
            if remove_all == !package_names.is_empty()
                || confirmation.as_deref() != Some(REMOVE_CONFIRMATION_PHRASE)
                || remove_provisioned != provisioned_confirmation.is_some()
                || (remove_provisioned
                    && provisioned_confirmation.as_deref()
                        != Some(REMOVE_PROVISIONED_CONFIRMATION_PHRASE)) =>
        {
            return Err(())
        }
        _ => {}
    }

    Ok(DebloatCliCommand {
        action,
        json: json_output,
        quiet,
        remove_all,
        package_names,
        confirmation,
        remove_provisioned,
        provisioned_confirmation,
    })
}

#[cfg(windows)]
fn scan_current_user_apps() -> Result<Vec<KuduBloatwareCandidate>, String> {
    let installed_names = app_platform_windows::list_current_user_win11_debloat_appx_names()?;
    Ok(scan_installed_packages(&installed_names))
}

#[cfg(not(windows))]
fn scan_current_user_apps() -> Result<Vec<KuduBloatwareCandidate>, String> {
    // The frozen Kudu IPC contract returns an empty list off Windows.
    Ok(Vec::new())
}

#[cfg(windows)]
fn run_remove(command: &DebloatCliCommand) -> Result<(), (u8, String)> {
    let installed_names = app_platform_windows::list_current_user_win11_debloat_appx_names()
        .map_err(|message| report_error(command.json, 1, "operation_failed", &message))?;
    let selected_names = select_packages(command, &installed_names)
        .map_err(|message| report_error(command.json, 2, "invalid_selection", &message))?;
    if selected_names.is_empty() {
        print_remove_result(command, &[], 0, 0);
        return Ok(());
    }

    let results =
        app_platform_windows::remove_selected_kudu_bloatware_appx_apps_with_options_and_progress(
            &selected_names,
            true,
            command.confirmation.as_deref().unwrap_or_default(),
            command.remove_provisioned,
            command
                .provisioned_confirmation
                .as_deref()
                .unwrap_or_default(),
            &app_core::cancellation::CancellationToken::default(),
            &|_| {},
        )
        .map_err(|message| report_error(command.json, 1, "operation_failed", &message))?;
    let removed = results
        .iter()
        .filter(|result| result.status == Win11DebloatAppRemovalStatus::Removed)
        .count();
    let failed = results
        .iter()
        .filter(|result| {
            matches!(
                result.status,
                Win11DebloatAppRemovalStatus::Failed | Win11DebloatAppRemovalStatus::Cancelled
            ) || (command.remove_provisioned
                && result.message.contains("Windows 映像预配包未能全部移除"))
        })
        .count();
    print_remove_result(command, &results, removed, failed);
    if failed > 0 {
        return Err((
            1,
            "一个或多个 AppX 应用未能移除；请检查逐项结果。".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn run_remove(command: &DebloatCliCommand) -> Result<(), (u8, String)> {
    // The frozen Kudu IPC contract returns zero changes off Windows.
    print_remove_result(command, &[], 0, 0);
    Ok(())
}

fn select_packages(
    command: &DebloatCliCommand,
    installed_names: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let selected = if command.remove_all {
        scan_installed_packages(installed_names)
            .into_iter()
            .map(|candidate| candidate.package_name)
            .collect::<Vec<_>>()
    } else {
        command.package_names.clone()
    };
    if selected.is_empty() && command.remove_all {
        return Ok(Vec::new());
    }
    validate_selected_packages(installed_names, &selected)
}

fn scan_json(apps: &[KuduBloatwareCandidate]) -> Value {
    let count = apps.len();
    let apps = apps
        .iter()
        .map(|app| {
            json!({
                "id": app.id,
                "name": app.name,
                "packageName": app.package_name,
                "publisher": app.publisher,
                "category": app.category,
                "description": app.description,
                "size": "Unknown",
                "selected": false,
            })
        })
        .collect::<Vec<_>>();
    json!({ "apps": apps, "count": count })
}

fn app_text(app: &KuduBloatwareCandidate) -> String {
    format!(
        "[{}] ({}) — Unknown — {}",
        app.name, app.package_name, app.description
    )
}

fn print_remove_result(
    command: &DebloatCliCommand,
    results: &[app_core::win11_debloat::Win11DebloatAppRemovalResult],
    removed: usize,
    failed: usize,
) {
    if command.json {
        print_json(&json!({
            "removed": removed,
            "failed": failed,
            "results": results.iter().map(|result| json!({
                "packageName": result.app_id,
                "removedPackages": result.removed_packages,
                "status": result.status.as_str(),
                "message": result.message,
            })).collect::<Vec<_>>(),
        }));
    } else if !command.quiet {
        println!("Removed {removed} bloatware packages; {failed} failed.");
        for result in results {
            println!(
                "  {}: {} — {}",
                result.app_id,
                result.status.as_str(),
                result.message
            );
        }
    }
}

fn cli_log(command: &DebloatCliCommand, message: &str) {
    if command.quiet {
        return;
    }
    if command.json {
        eprintln!("{message}");
    } else {
        println!("{message}");
    }
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON serialization")
    );
}

fn report_error(json_output: bool, code: u8, kind: &str, message: &str) -> (u8, String) {
    if json_output {
        print_json(&json!({ "error": kind, "message": message }));
        (code, String::new())
    } else {
        (code, format!("Error: {message}"))
    }
}

fn report_usage(json_output: bool) -> (u8, String) {
    if json_output {
        print_json(&json!({ "error": "invalid_usage", "usage": USAGE }));
    } else {
        println!("Usage: {USAGE}");
    }
    (2, String::new())
}

#[cfg(test)]
mod tests {
    use super::{
        app_text, parse_command, scan_json, select_packages, DebloatCliAction, DebloatCliCommand,
        KuduBloatwareCandidate,
    };
    use app_core::kudu_debloater::{
        scan_installed_packages, KUDU_BLOATWARE_CATALOG, REMOVE_PROVISIONED_CONFIRMATION_PHRASE,
    };
    use std::collections::BTreeSet;

    #[test]
    fn parses_scan_and_requires_explicit_remove_targets_and_confirmation() {
        let scan = parse_command(&["scan".to_owned(), "--json".to_owned()]).unwrap();
        assert_eq!(scan.action, DebloatCliAction::Scan);
        assert!(scan.json);

        let remove_all = parse_command(&[
            "remove".to_owned(),
            "--all".to_owned(),
            "--confirm".to_owned(),
            "REMOVE BLOATWARE".to_owned(),
        ])
        .unwrap();
        assert_eq!(remove_all.action, DebloatCliAction::Remove);
        assert!(remove_all.remove_all);

        let remove_provisioned = parse_command(&[
            "remove".to_owned(),
            "--all".to_owned(),
            "--confirm".to_owned(),
            "REMOVE BLOATWARE".to_owned(),
            "--remove-provisioned".to_owned(),
            "--confirm-provisioned".to_owned(),
            "REMOVE PROVISIONED BLOATWARE".to_owned(),
        ])
        .unwrap();
        assert!(remove_provisioned.remove_provisioned);
        assert_eq!(
            remove_provisioned.provisioned_confirmation.as_deref(),
            Some(REMOVE_PROVISIONED_CONFIRMATION_PHRASE)
        );

        let selected = parse_command(&[
            "remove".to_owned(),
            "--package".to_owned(),
            "Microsoft.BingNews".to_owned(),
            "--confirm".to_owned(),
            "REMOVE BLOATWARE".to_owned(),
        ])
        .unwrap();
        assert_eq!(selected.package_names, ["Microsoft.BingNews"]);

        assert!(parse_command(&["scan".to_owned(), "--all".to_owned()]).is_err());
        assert!(parse_command(&["scan".to_owned(), "extra".to_owned()]).is_err());
        assert!(parse_command(&["remove".to_owned(), "--all".to_owned()]).is_err());
        assert!(parse_command(&[
            "remove".to_owned(),
            "--all".to_owned(),
            "--confirm".to_owned(),
            "REMOVE BLOATWARE".to_owned(),
            "--remove-provisioned".to_owned(),
        ])
        .is_err());
        assert!(parse_command(&[
            "remove".to_owned(),
            "--all".to_owned(),
            "--confirm".to_owned(),
            "REMOVE BLOATWARE".to_owned(),
            "--confirm-provisioned".to_owned(),
            "REMOVE PROVISIONED BLOATWARE".to_owned(),
        ])
        .is_err());
        assert!(parse_command(&[
            "scan".to_owned(),
            "--remove-provisioned".to_owned(),
            "--confirm-provisioned".to_owned(),
            "REMOVE PROVISIONED BLOATWARE".to_owned(),
        ])
        .is_err());
        assert!(parse_command(&[
            "remove".to_owned(),
            "--all".to_owned(),
            "--package".to_owned(),
            "Microsoft.BingNews".to_owned(),
            "--confirm".to_owned(),
            "REMOVE BLOATWARE".to_owned(),
        ])
        .is_err());
        assert!(parse_command(&[
            "remove".to_owned(),
            "--package".to_owned(),
            "Microsoft.BingNews".to_owned(),
            "--confirm".to_owned(),
            "REMOVE".to_owned(),
        ])
        .is_err());
        assert!(parse_command(&["scan".to_owned(), "--unknown".to_owned()]).is_err());
    }

    #[test]
    fn scan_matches_only_frozen_kudu_candidates_and_upstream_suffixes() {
        assert_eq!(KUDU_BLOATWARE_CATALOG.len(), 112);
        let installed = BTreeSet::from([
            "MICROSOFT.BINGNEWS".to_owned(),
            "WildTangentGames.63435CFB65F55".to_owned(),
            "Contoso.NotInKuduCatalog".to_owned(),
        ]);

        let result = scan_installed_packages(&installed);

        assert_eq!(result.len(), 2);
        assert_eq!(result[0].package_name, "microsoft.bingnews");
        assert_eq!(result[1].package_name, "wildtangentgames.63435cfb65f55");
    }

    #[test]
    fn selected_remove_is_bound_to_a_fresh_installed_scan() {
        let installed = BTreeSet::from([
            "Microsoft.BingNews".to_owned(),
            "WildTangentGames.63435CFB65F55".to_owned(),
        ]);
        let command = DebloatCliCommand {
            action: DebloatCliAction::Remove,
            json: false,
            quiet: false,
            remove_all: false,
            package_names: vec!["Microsoft.BingNews".to_owned()],
            confirmation: Some("REMOVE BLOATWARE".to_owned()),
            remove_provisioned: false,
            provisioned_confirmation: None,
        };
        assert_eq!(
            select_packages(&command, &installed).unwrap(),
            ["microsoft.bingnews"]
        );

        let stale = BTreeSet::new();
        assert!(select_packages(&command, &stale).is_err());
    }

    #[test]
    fn remove_all_uses_only_current_frozen_catalog_candidates() {
        let installed = BTreeSet::from([
            "Microsoft.BingNews".to_owned(),
            "Contoso.CustomApp".to_owned(),
        ]);
        let command = DebloatCliCommand {
            action: DebloatCliAction::Remove,
            json: true,
            quiet: false,
            remove_all: true,
            package_names: Vec::new(),
            confirmation: Some("REMOVE BLOATWARE".to_owned()),
            remove_provisioned: false,
            provisioned_confirmation: None,
        };
        assert_eq!(
            select_packages(&command, &installed).unwrap(),
            ["microsoft.bingnews"]
        );
    }

    #[test]
    fn json_keeps_apps_count_and_marks_unavailable_size_unknown() {
        let app = KuduBloatwareCandidate {
            id: "contoso.example".to_owned(),
            name: "Example App".to_owned(),
            package_name: "contoso.example".to_owned(),
            publisher: "Contoso".to_owned(),
            category: "utility".to_owned(),
            description: "Example description".to_owned(),
        };

        let value = scan_json(&[app]);

        assert_eq!(value["count"], 1);
        assert_eq!(value["apps"][0]["name"], "Example App");
        assert_eq!(value["apps"][0]["packageName"], "contoso.example");
        assert_eq!(value["apps"][0]["publisher"], "Contoso");
        assert_eq!(value["apps"][0]["category"], "utility");
        assert_eq!(value["apps"][0]["size"], "Unknown");
        assert_eq!(value["apps"][0]["selected"], false);
    }

    #[test]
    fn text_uses_the_requested_scan_row_format() {
        let app = KuduBloatwareCandidate {
            id: "contoso.example".to_owned(),
            name: "Example App".to_owned(),
            package_name: "contoso.example".to_owned(),
            publisher: "Contoso".to_owned(),
            category: "utility".to_owned(),
            description: "Example description".to_owned(),
        };

        assert_eq!(
            app_text(&app),
            "[Example App] (contoso.example) — Unknown — Example description"
        );
    }
}
