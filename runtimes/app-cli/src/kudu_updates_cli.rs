use app_core::cancellation::CancellationToken;
use app_core::kudu_software_updater::{
    KuduSoftwareUpdaterProvider, SoftwarePackageManager, SoftwareUpdateCheckResult,
    SoftwareUpdateFailure, SoftwareUpdateProgress, SoftwareUpdateProgressStatus,
    SoftwareUpdateRequestItem, SoftwareUpdateRunResult, SoftwareUpdateSeverity, UpToDateSoftware,
    UpdatableSoftware, WINDOWS_SOFTWARE_MANAGERS,
};
use app_platform_windows::WindowsKuduSoftwareUpdater;
use serde_json::{json, Value};

const USAGE: &str = "kudu --cli updates <check|run> [id,...|--all]";

#[derive(Clone, Debug, Eq, PartialEq)]
enum UpdatesCliAction {
    Help,
    Version,
    Check,
    Run(UpdateSelection),
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum UpdateSelection {
    All,
    Ids(Vec<String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct UpdatesCliCommand {
    action: UpdatesCliAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(_) => return Err(report_usage(args)),
    };
    match command.action.clone() {
        UpdatesCliAction::Help => println!("Usage: {USAGE}"),
        UpdatesCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        UpdatesCliAction::Check | UpdatesCliAction::Run(_) => {
            let provider = WindowsKuduSoftwareUpdater::default();
            run_with_provider(command, &provider)?;
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<UpdatesCliCommand, String> {
    let mut json_output = false;
    let mut quiet = false;
    let mut verbose = false;
    let mut help = false;
    let mut version = false;
    let mut all = false;
    let mut positional = Vec::with_capacity(args.len());

    for argument in args {
        match argument.as_str() {
            "--json" => json_output = true,
            "--quiet" | "-q" => quiet = true,
            "--verbose" => verbose = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--all" => all = true,
            "--include-cache-resets" | "--include-maintenance" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 updates 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }

    if quiet && verbose {
        return Err("--verbose and --quiet are mutually exclusive".to_owned());
    }

    let action = if help {
        UpdatesCliAction::Help
    } else if version {
        UpdatesCliAction::Version
    } else {
        match positional.as_slice() {
            ["check"] if !all => UpdatesCliAction::Check,
            ["run", ..] => {
                let id_arguments = &positional[1..];
                if all {
                    UpdatesCliAction::Run(UpdateSelection::All)
                } else if let Some(id_argument) = id_arguments.first() {
                    let ids = id_argument
                        .split(',')
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    UpdatesCliAction::Run(UpdateSelection::Ids(ids))
                } else {
                    // Upstream scans first and returns success when nothing is
                    // available, even if the caller omitted IDs.
                    UpdatesCliAction::Run(UpdateSelection::Ids(Vec::new()))
                }
            }
            _ => return Err(format!("用法：{USAGE}")),
        }
    };

    Ok(UpdatesCliCommand {
        action,
        json: json_output,
        quiet,
    })
}

fn run_with_provider(
    command: UpdatesCliCommand,
    provider: &dyn KuduSoftwareUpdaterProvider,
) -> Result<(), (u8, String)> {
    let cancellation = CancellationToken::default();
    match command.action.clone() {
        UpdatesCliAction::Check => {
            cli_log(&command, "Checking for software updates...");
            let result = provider
                .check_for_updates(&WINDOWS_SOFTWARE_MANAGERS, &cancellation)
                .map_err(|error| report_error(command.json, 1, &error.to_string()))?;
            if command.json {
                print_json(&check_result_json(&result));
            } else if !command.quiet {
                print_text_result(&result);
            }
        }
        UpdatesCliAction::Run(selection) => {
            cli_log(&command, "Checking for software updates...");
            let check = provider
                .check_for_updates(&WINDOWS_SOFTWARE_MANAGERS, &cancellation)
                .map_err(|error| report_error(command.json, 1, &error.to_string()))?;
            if check.apps.is_empty() {
                print_up_to_date(command);
                return Ok(());
            }
            let items = update_request_items(selection, &check);
            if items.is_empty() {
                return Err(report_usage_for_json(command.json));
            }
            cli_log(&command, &format!("Updating {} apps...", items.len()));
            let result = provider
                .update_selected(&items, &cancellation, &mut |progress| {
                    cli_log(&command, &progress_text(&progress));
                })
                .map_err(|error| report_error(command.json, 1, &error.to_string()))?;
            print_update_result(command, &result);
        }
        UpdatesCliAction::Help | UpdatesCliAction::Version => {
            unreachable!("help and version are handled before invoking the provider")
        }
    }
    Ok(())
}

fn update_request_items(
    selection: UpdateSelection,
    check: &SoftwareUpdateCheckResult,
) -> Vec<SoftwareUpdateRequestItem> {
    match selection {
        UpdateSelection::All => check
            .apps
            .iter()
            .map(|app| SoftwareUpdateRequestItem {
                id: app.id.clone(),
                source: app.source.clone(),
            })
            .collect(),
        UpdateSelection::Ids(ids) => {
            // JavaScript Map construction upstream means the last scanned row
            // for duplicate IDs supplies the source for explicit requests.
            let mut source_by_id = std::collections::BTreeMap::new();
            for app in &check.apps {
                source_by_id.insert(app.id.as_str(), app.source.as_str());
            }
            let fallback = check
                .package_manager_name
                .map(SoftwarePackageManager::as_str)
                .unwrap_or("winget");
            ids.into_iter()
                .map(|id| SoftwareUpdateRequestItem {
                    source: source_by_id
                        .get(id.as_str())
                        .copied()
                        .unwrap_or(fallback)
                        .to_owned(),
                    id,
                })
                .collect()
        }
    }
}

fn print_up_to_date(command: UpdatesCliCommand) {
    if command.json {
        print_json(&json!({ "message": "Everything up to date" }));
    } else if !command.quiet {
        println!("All software is up to date.");
    }
}

fn progress_text(progress: &SoftwareUpdateProgress) -> String {
    let status = match progress.status {
        SoftwareUpdateProgressStatus::InProgress => "in-progress",
        SoftwareUpdateProgressStatus::Done => "done",
        SoftwareUpdateProgressStatus::Failed => "failed",
    };
    format!(
        "  [{}/{}] {}: {}",
        progress.current, progress.total, progress.current_app, status
    )
}

fn update_result_json(result: &SoftwareUpdateRunResult) -> Value {
    json!({
        "succeeded": result.succeeded,
        "failed": result.failed,
        "errors": result.errors.iter().map(update_failure_json).collect::<Vec<_>>(),
    })
}

fn update_failure_json(error: &SoftwareUpdateFailure) -> Value {
    let mut value = json!({
        "appId": error.app_id,
        "name": error.name,
        "reason": error.reason,
        "suggestedCommands": error.suggested_commands,
    });
    if let Some(source) = error.source.as_deref() {
        value["source"] = json!(source);
    }
    value
}

fn print_update_result(command: UpdatesCliCommand, result: &SoftwareUpdateRunResult) {
    if command.json {
        print_json(&update_result_json(result));
    } else if !command.quiet {
        for line in update_result_text_lines(result) {
            println!("{line}");
        }
    }
}

fn update_result_text_lines(result: &SoftwareUpdateRunResult) -> Vec<String> {
    let errors = update_result_json(result)["errors"].clone();
    vec![
        format!("  succeeded: {}", result.succeeded),
        format!("  failed: {}", result.failed),
        format!(
            "  errors: {}",
            serde_json::to_string(&errors).expect("update errors serialization")
        ),
    ]
}

fn check_result_json(result: &SoftwareUpdateCheckResult) -> Value {
    json!({
        "apps": result.apps.iter().map(updatable_software_json).collect::<Vec<_>>(),
        "upToDate": result.up_to_date.iter().map(up_to_date_software_json).collect::<Vec<_>>(),
        "totalCount": result.total_count,
        "majorCount": result.major_count,
        "minorCount": result.minor_count,
        "patchCount": result.patch_count,
        "packageManagerAvailable": result.package_manager_available,
        "packageManagerName": result.package_manager_name.map(SoftwarePackageManager::as_str),
        "managers": result.managers.iter().map(|manager| {
            let mut value = json!({
                "name": manager.name.as_str(),
                "available": manager.available,
                "outdatedCount": manager.outdated_count,
            });
            if let Some(error) = manager.error.as_deref() {
                value["error"] = json!(error);
            } else if !manager.available {
                // The upstream checker reports a missing executable as a manager error.
                value["error"] = json!("command not found");
            }
            value
        }).collect::<Vec<_>>(),
    })
}

fn updatable_software_json(app: &UpdatableSoftware) -> Value {
    json!({
        "id": app.id,
        "name": app.name,
        "currentVersion": app.current_version,
        "availableVersion": app.available_version,
        "source": app.source,
        "severity": severity_label(app.severity),
        "selected": app.selected,
    })
}

fn up_to_date_software_json(app: &UpToDateSoftware) -> Value {
    json!({
        "id": app.id,
        "name": app.name,
        "version": app.version,
        "source": app.source,
    })
}

fn severity_label(severity: SoftwareUpdateSeverity) -> &'static str {
    match severity {
        SoftwareUpdateSeverity::Major => "major",
        SoftwareUpdateSeverity::Minor => "minor",
        SoftwareUpdateSeverity::Patch => "patch",
        SoftwareUpdateSeverity::Unknown => "unknown",
    }
}

fn print_text_result(result: &SoftwareUpdateCheckResult) {
    for line in text_result_lines(result) {
        println!("{line}");
    }
}

fn text_result_lines(result: &SoftwareUpdateCheckResult) -> Vec<String> {
    if !result.package_manager_available {
        return vec![format!(
            "  {} is not available on this system",
            result
                .package_manager_name
                .map(SoftwarePackageManager::label)
                .unwrap_or("package manager")
        )];
    }
    let mut lines = result
        .managers
        .iter()
        .filter_map(|manager| {
            manager
                .error
                .as_deref()
                .or_else(|| (!manager.available).then_some("command not found"))
                .map(|error| {
                    format!(
                        "  warning: {} could not be scanned — {error}",
                        manager.name.as_str()
                    )
                })
        })
        .collect::<Vec<_>>();
    lines.push(format!(
        "Found {} available updates, {} up to date",
        result.apps.len(),
        result.up_to_date.len()
    ));
    lines.extend(result.apps.iter().map(|app| {
        format!(
            "  {}: {} → {} ({})",
            app.name,
            app.current_version,
            app.available_version,
            severity_label(app.severity)
        )
    }));
    lines
}

fn cli_log(command: &UpdatesCliCommand, message: &str) {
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

fn error_json(message: &str) -> Value {
    json!({ "error": message })
}

fn report_error(json_output: bool, code: u8, message: &str) -> (u8, String) {
    if json_output {
        print_json(&error_json(message));
        (code, String::new())
    } else {
        (code, format!("Error: {message}"))
    }
}

fn report_usage(args: &[String]) -> (u8, String) {
    report_usage_for_json(args.iter().any(|argument| argument == "--json"))
}

fn report_usage_for_json(json_output: bool) -> (u8, String) {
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
        check_result_json, error_json, parse_command, progress_text, run_with_provider,
        severity_label, text_result_lines, update_request_items, update_result_json,
        update_result_text_lines, UpdateSelection, UpdatesCliAction, UpdatesCliCommand,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::error::AppError;
    use app_core::kudu_software_updater::{
        KuduSoftwareUpdaterProvider, SoftwarePackageManager, SoftwarePackageManagerStatus,
        SoftwareUpdateCheckResult, SoftwareUpdateFailure, SoftwareUpdateProgress,
        SoftwareUpdateProgressPhase, SoftwareUpdateProgressStatus, SoftwareUpdateRequestItem,
        SoftwareUpdateRunResult, SoftwareUpdateSeverity, UpToDateSoftware, UpdatableSoftware,
        WINDOWS_SOFTWARE_MANAGERS,
    };
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeUpdater {
        requested_managers: Mutex<Vec<SoftwarePackageManager>>,
    }

    impl KuduSoftwareUpdaterProvider for FakeUpdater {
        fn check_for_updates(
            &self,
            managers: &[SoftwarePackageManager],
            _cancellation: &CancellationToken,
        ) -> Result<SoftwareUpdateCheckResult, AppError> {
            *self.requested_managers.lock().unwrap() = managers.to_vec();
            Ok(sample_result())
        }

        fn update_selected(
            &self,
            _items: &[SoftwareUpdateRequestItem],
            _cancellation: &CancellationToken,
            _on_progress: &mut dyn FnMut(SoftwareUpdateProgress),
        ) -> Result<SoftwareUpdateRunResult, AppError> {
            panic!("read-only updates check must not invoke update_selected")
        }
    }

    struct FakeRunUpdater {
        check: SoftwareUpdateCheckResult,
        operations: Mutex<Vec<&'static str>>,
        requests: Mutex<Vec<SoftwareUpdateRequestItem>>,
        fail_update: bool,
    }

    impl FakeRunUpdater {
        fn new(check: SoftwareUpdateCheckResult) -> Self {
            Self {
                check,
                operations: Mutex::new(Vec::new()),
                requests: Mutex::new(Vec::new()),
                fail_update: false,
            }
        }

        fn failing_update(check: SoftwareUpdateCheckResult) -> Self {
            Self {
                fail_update: true,
                ..Self::new(check)
            }
        }
    }

    impl KuduSoftwareUpdaterProvider for FakeRunUpdater {
        fn check_for_updates(
            &self,
            _managers: &[SoftwarePackageManager],
            _cancellation: &CancellationToken,
        ) -> Result<SoftwareUpdateCheckResult, AppError> {
            self.operations.lock().unwrap().push("check");
            Ok(self.check.clone())
        }

        fn update_selected(
            &self,
            items: &[SoftwareUpdateRequestItem],
            _cancellation: &CancellationToken,
            on_progress: &mut dyn FnMut(SoftwareUpdateProgress),
        ) -> Result<SoftwareUpdateRunResult, AppError> {
            self.operations.lock().unwrap().push("update");
            self.requests.lock().unwrap().extend_from_slice(items);
            on_progress(SoftwareUpdateProgress {
                phase: SoftwareUpdateProgressPhase::Updating,
                current: 1,
                total: items.len(),
                current_app: items[0].id.clone(),
                percent: 0,
                status: SoftwareUpdateProgressStatus::InProgress,
            });
            if self.fail_update {
                return Err(AppError::new("fake provider write failed"));
            }
            Ok(sample_run_result())
        }
    }

    fn sample_result() -> SoftwareUpdateCheckResult {
        SoftwareUpdateCheckResult {
            apps: vec![UpdatableSoftware {
                id: "Example.App".to_owned(),
                name: "Example App".to_owned(),
                current_version: "1.2.0".to_owned(),
                available_version: "2.0.0".to_owned(),
                source: "winget".to_owned(),
                severity: SoftwareUpdateSeverity::Major,
                selected: false,
            }],
            up_to_date: vec![UpToDateSoftware {
                id: "Stable.App".to_owned(),
                name: "Stable App".to_owned(),
                version: "3.4".to_owned(),
                source: "choco".to_owned(),
            }],
            total_count: 1,
            major_count: 1,
            minor_count: 0,
            patch_count: 0,
            package_manager_available: true,
            package_manager_name: Some(SoftwarePackageManager::WinGet),
            managers: vec![
                SoftwarePackageManagerStatus {
                    name: SoftwarePackageManager::WinGet,
                    available: true,
                    outdated_count: 1,
                    error: None,
                },
                SoftwarePackageManagerStatus {
                    name: SoftwarePackageManager::Chocolatey,
                    available: false,
                    outdated_count: 0,
                    error: None,
                },
            ],
        }
    }

    fn duplicate_source_result() -> SoftwareUpdateCheckResult {
        SoftwareUpdateCheckResult::from_managers([
            (
                SoftwarePackageManager::Chocolatey,
                true,
                vec![updatable("same", "choco")],
                Vec::new(),
                None,
            ),
            (
                SoftwarePackageManager::Scoop,
                true,
                vec![updatable("same", "scoop")],
                Vec::new(),
                None,
            ),
        ])
    }

    fn updatable(id: &str, source: &str) -> UpdatableSoftware {
        UpdatableSoftware {
            id: id.to_owned(),
            name: id.to_owned(),
            current_version: "1".to_owned(),
            available_version: "2".to_owned(),
            source: source.to_owned(),
            severity: SoftwareUpdateSeverity::Major,
            selected: false,
        }
    }

    fn sample_run_result() -> SoftwareUpdateRunResult {
        SoftwareUpdateRunResult {
            succeeded: 1,
            failed: 1,
            errors: vec![SoftwareUpdateFailure {
                app_id: "bad.pkg".to_owned(),
                name: "Bad Package".to_owned(),
                reason: "update failed".to_owned(),
                source: Some("scoop".to_owned()),
                suggested_commands: vec!["scoop update bad.pkg".to_owned()],
            }],
        }
    }

    #[test]
    fn parses_check_run_and_known_global_flags() {
        let command = parse_command(&[
            "--json".to_owned(),
            "check".to_owned(),
            "--quiet".to_owned(),
        ])
        .unwrap();
        assert_eq!(command.action, UpdatesCliAction::Check);
        assert!(command.json && command.quiet);
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            UpdatesCliAction::Help
        );
        assert_eq!(
            parse_command(&["run".to_owned(), "pkg-a,pkg-b".to_owned()])
                .unwrap()
                .action,
            UpdatesCliAction::Run(UpdateSelection::Ids(vec![
                "pkg-a".to_owned(),
                "pkg-b".to_owned()
            ]))
        );
        assert_eq!(
            parse_command(&["run".to_owned(), "--all".to_owned()])
                .unwrap()
                .action,
            UpdatesCliAction::Run(UpdateSelection::All)
        );
        assert_eq!(
            parse_command(&["run".to_owned()]).unwrap().action,
            UpdatesCliAction::Run(UpdateSelection::Ids(Vec::new()))
        );
        assert_eq!(
            parse_command(&["run".to_owned(), "".to_owned()])
                .unwrap()
                .action,
            UpdatesCliAction::Run(UpdateSelection::Ids(Vec::new()))
        );
        assert_eq!(
            parse_command(&["run".to_owned(), "pkg-a,,pkg-b".to_owned()])
                .unwrap()
                .action,
            UpdatesCliAction::Run(UpdateSelection::Ids(vec![
                "pkg-a".to_owned(),
                "pkg-b".to_owned()
            ]))
        );
        assert_eq!(
            parse_command(&[
                "run".to_owned(),
                "pkg-a".to_owned(),
                "ignored-extra".to_owned()
            ])
            .unwrap()
            .action,
            UpdatesCliAction::Run(UpdateSelection::Ids(vec!["pkg-a".to_owned()]))
        );
        assert!(
            parse_command(&["run".to_owned(), "--all".to_owned(), "--json".to_owned()]).is_ok()
        );
        assert!(parse_command(&["check".to_owned(), "--all".to_owned()]).is_err());
        assert!(parse_command(&["check".to_owned(), "--output=json".to_owned()]).is_err());
        assert!(parse_command(&["check".to_owned(), "unexpected".to_owned()]).is_err());
        assert!(parse_command(&[
            "check".to_owned(),
            "--verbose".to_owned(),
            "--quiet".to_owned(),
        ])
        .is_err());
    }

    #[test]
    fn json_result_matches_upstream_camel_case_contract() {
        let value = check_result_json(&sample_result());
        assert_eq!(
            value,
            json!({
                "apps": [{
                    "id": "Example.App",
                    "name": "Example App",
                    "currentVersion": "1.2.0",
                    "availableVersion": "2.0.0",
                    "source": "winget",
                    "severity": "major",
                    "selected": false
                }],
                "upToDate": [{
                    "id": "Stable.App",
                    "name": "Stable App",
                    "version": "3.4",
                    "source": "choco"
                }],
                "totalCount": 1,
                "majorCount": 1,
                "minorCount": 0,
                "patchCount": 0,
                "packageManagerAvailable": true,
                "packageManagerName": "winget",
                "managers": [
                    {"name": "winget", "available": true, "outdatedCount": 1},
                    {"name": "choco", "available": false, "outdatedCount": 0, "error": "command not found"}
                ]
            })
        );
        assert_eq!(severity_label(SoftwareUpdateSeverity::Unknown), "unknown");
    }

    #[test]
    fn text_result_keeps_upstream_count_and_item_format() {
        let result = sample_result();
        assert_eq!(
            text_result_lines(&result),
            vec![
                "  warning: choco could not be scanned — command not found".to_owned(),
                "Found 1 available updates, 1 up to date".to_owned(),
                "  Example App: 1.2.0 → 2.0.0 (major)".to_owned(),
            ]
        );
        let mut unavailable = sample_result();
        unavailable.package_manager_available = false;
        unavailable.package_manager_name = None;
        assert_eq!(
            text_result_lines(&unavailable),
            vec!["  package manager is not available on this system".to_owned()]
        );
    }

    #[test]
    fn check_uses_all_windows_managers_and_never_applies_updates() {
        let updater = FakeUpdater::default();
        let command = UpdatesCliCommand {
            action: UpdatesCliAction::Check,
            json: true,
            quiet: true,
        };
        assert!(run_with_provider(command, &updater).is_ok());
        assert_eq!(
            *updater.requested_managers.lock().unwrap(),
            WINDOWS_SOFTWARE_MANAGERS.to_vec()
        );
    }

    #[test]
    fn all_updates_rescan_then_preserve_duplicate_sources_for_provider() {
        let updater = FakeRunUpdater::new(duplicate_source_result());
        let command = UpdatesCliCommand {
            action: UpdatesCliAction::Run(UpdateSelection::All),
            json: true,
            quiet: true,
        };
        assert!(run_with_provider(command, &updater).is_ok());
        assert_eq!(*updater.operations.lock().unwrap(), vec!["check", "update"]);
        assert_eq!(
            *updater.requests.lock().unwrap(),
            vec![
                SoftwareUpdateRequestItem {
                    id: "same".to_owned(),
                    source: "choco".to_owned(),
                },
                SoftwareUpdateRequestItem {
                    id: "same".to_owned(),
                    source: "scoop".to_owned(),
                }
            ]
        );
    }

    #[test]
    fn explicit_ids_use_last_scanned_source_and_primary_manager_fallback() {
        let check = duplicate_source_result();
        assert_eq!(
            update_request_items(
                UpdateSelection::Ids(vec!["same".to_owned(), "unlisted".to_owned()]),
                &check
            ),
            vec![
                SoftwareUpdateRequestItem {
                    id: "same".to_owned(),
                    source: "scoop".to_owned(),
                },
                SoftwareUpdateRequestItem {
                    id: "unlisted".to_owned(),
                    source: "choco".to_owned(),
                }
            ]
        );
    }

    #[test]
    fn empty_scan_reports_up_to_date_without_calling_update_provider() {
        let mut check = sample_result();
        check.apps.clear();
        let updater = FakeRunUpdater::new(check);
        let command = UpdatesCliCommand {
            action: UpdatesCliAction::Run(UpdateSelection::All),
            json: true,
            quiet: true,
        };
        assert!(run_with_provider(command, &updater).is_ok());
        assert_eq!(*updater.operations.lock().unwrap(), vec!["check"]);
        assert!(updater.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn run_without_ids_checks_empty_inventory_before_reporting_usage() {
        let mut check = sample_result();
        check.apps.clear();
        let updater = FakeRunUpdater::new(check);
        let command = UpdatesCliCommand {
            action: UpdatesCliAction::Run(UpdateSelection::Ids(Vec::new())),
            json: true,
            quiet: true,
        };
        assert!(run_with_provider(command, &updater).is_ok());
        assert_eq!(*updater.operations.lock().unwrap(), vec!["check"]);
        assert!(updater.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn run_without_ids_reports_usage_after_updates_are_found() {
        let updater = FakeRunUpdater::new(sample_result());
        let command = UpdatesCliCommand {
            action: UpdatesCliAction::Run(UpdateSelection::Ids(Vec::new())),
            json: true,
            quiet: true,
        };
        let error = run_with_provider(command, &updater).unwrap_err();
        assert_eq!(error.0, 2);
        assert_eq!(*updater.operations.lock().unwrap(), vec!["check"]);
        assert!(updater.requests.lock().unwrap().is_empty());
    }

    #[test]
    fn provider_json_errors_match_upstream_shape() {
        assert_eq!(error_json("scan failed"), json!({ "error": "scan failed" }));
    }

    #[test]
    fn provider_update_error_returns_general_error_code() {
        let updater = FakeRunUpdater::failing_update(sample_result());
        let command = UpdatesCliCommand {
            action: UpdatesCliAction::Run(UpdateSelection::All),
            json: true,
            quiet: true,
        };
        let error = run_with_provider(command, &updater).unwrap_err();
        assert_eq!(error.0, 1);
        assert_eq!(*updater.operations.lock().unwrap(), vec!["check", "update"]);
    }

    #[test]
    fn run_progress_and_result_fields_match_upstream_contract() {
        let progress = SoftwareUpdateProgress {
            phase: SoftwareUpdateProgressPhase::Updating,
            current: 2,
            total: 3,
            current_app: "Vendor.Tool".to_owned(),
            percent: 50,
            status: SoftwareUpdateProgressStatus::Done,
        };
        assert_eq!(progress_text(&progress), "  [2/3] Vendor.Tool: done");
        let result = sample_run_result();
        assert_eq!(
            update_result_json(&result),
            json!({
                "succeeded": 1,
                "failed": 1,
                "errors": [{
                    "appId": "bad.pkg",
                    "name": "Bad Package",
                    "reason": "update failed",
                    "source": "scoop",
                    "suggestedCommands": ["scoop update bad.pkg"]
                }]
            })
        );
        let text_lines = update_result_text_lines(&result);
        assert_eq!(
            &text_lines[..2],
            &["  succeeded: 1".to_owned(), "  failed: 1".to_owned()]
        );
        let errors_line = text_lines
            .get(2)
            .and_then(|line| line.strip_prefix("  errors: "))
            .expect("text result includes a JSON errors array");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(errors_line)
                .expect("errors line is valid JSON"),
            json!([{
                "appId": "bad.pkg",
                "name": "Bad Package",
                "reason": "update failed",
                "source": "scoop",
                "suggestedCommands": ["scoop update bad.pkg"]
            }])
        );
    }
}
