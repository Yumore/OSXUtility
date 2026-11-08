use app_core::kudu_driver_manager::{
    validate_driver_package_name, KuduDriverActionResult, KuduDriverApplyRequest,
    KuduDriverCleanRequest, KuduDriverEnumerationMode, KuduDriverExportItemStatus,
    KuduDriverExportRequest, KuduDriverExportSelection, KuduDriverIgnoreResult,
    KuduDriverManagerProvider, KuduDriverPackage, KuduDriverProgress, KuduDriverScanResult,
    KuduDriverUpdate, KuduDriverUpdateScanResult, MAX_KUDU_DRIVER_EXPORT_COUNT,
};
use app_platform_windows::{
    resolve_kudu_driver_backup_root, WindowsKuduDriverManager, WindowsKuduSettingsStore,
};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DriversCliAction {
    Help,
    Version,
    Scan,
    Export,
    Clean,
    CheckUpdates,
    Update,
    Ignore,
    Unignore,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DriversCliCommand {
    action: DriversCliAction,
    json: bool,
    quiet: bool,
    all: bool,
    values: Vec<String>,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(()) => return report_usage_args(args),
    };
    if matches!(
        command.action,
        DriversCliAction::Scan | DriversCliAction::CheckUpdates
    ) && args.iter().any(|argument| argument == "--verbose")
        && args
            .iter()
            .any(|argument| argument == "--quiet" || argument == "-q")
    {
        return Err(reported_error(
            &command,
            2,
            "invalid_args",
            "--verbose and --quiet are mutually exclusive",
        ));
    }
    if matches!(command.action, DriversCliAction::Help) {
        println!("Usage: {DRIVERS_USAGE}");
        return Ok(());
    }
    if matches!(command.action, DriversCliAction::Version) {
        println!("Kudu v{}", crate::KUDU_CLI_VERSION);
        return Ok(());
    }

    let backup_root = if driver_clean_needs_backup_root(&command, cfg!(windows)) {
        // A missing or unreadable backup setting must never weaken the rollback requirement.
        // Passing an empty root lets the provider report a per-package failure in the legacy
        // result shape while refusing every removal that cannot be backed up.
        resolve_kudu_driver_backup_root(&WindowsKuduSettingsStore).unwrap_or_default()
    } else {
        PathBuf::new()
    };
    let provider = WindowsKuduDriverManager::new(Arc::new(WindowsKuduSettingsStore), backup_root);
    match command.action {
        DriversCliAction::Help | DriversCliAction::Version => unreachable!(),
        DriversCliAction::Scan => run_scan(&provider, &command),
        DriversCliAction::Export => run_export(&provider, &command, args),
        DriversCliAction::Clean => run_clean(&provider, &command),
        DriversCliAction::CheckUpdates => run_check_updates(&provider, &command),
        DriversCliAction::Update => run_update(&provider, &command),
        DriversCliAction::Ignore => run_ignore(&provider, &command, true),
        DriversCliAction::Unignore => run_ignore(&provider, &command, false),
    }
}

fn parse_command(args: &[String]) -> Result<DriversCliCommand, ()> {
    let mut json = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut all = false;
    let mut positional = Vec::with_capacity(args.len());
    for argument in args {
        match argument.as_str() {
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--all" => all = true,
            "--verbose" | "--include-cache-resets" | "--include-maintenance" => {}
            _ => positional.push(argument.clone()),
        }
    }
    let action = if help {
        DriversCliAction::Help
    } else if version {
        DriversCliAction::Version
    } else {
        match positional.first().map(String::as_str) {
            Some("scan") => DriversCliAction::Scan,
            Some("export") => DriversCliAction::Export,
            Some("clean") => DriversCliAction::Clean,
            Some("check-updates") => DriversCliAction::CheckUpdates,
            Some("update") => DriversCliAction::Update,
            Some("ignore") => DriversCliAction::Ignore,
            Some("unignore") => DriversCliAction::Unignore,
            _ => return Err(()),
        }
    };
    let values = positional
        .into_iter()
        .skip(1)
        .filter(|value| !value.starts_with("--"))
        .collect();
    Ok(DriversCliCommand {
        action,
        json,
        quiet,
        all,
        values,
    })
}

fn run_export(
    provider: &dyn KuduDriverManagerProvider,
    command: &DriversCliCommand,
    args: &[String],
) -> Result<(), (u8, String)> {
    if !cfg!(windows) {
        return Err(reported_error(
            command,
            1,
            "unsupported_platform",
            "Driver package export is available only on Windows.",
        ));
    }
    let (names_argument, target_argument, confirmed) = parse_export_args(args)
        .map_err(|message| reported_error(command, 2, "invalid_args", &message))?;
    let names = parse_export_names(&names_argument)
        .map_err(|message| reported_error(command, 2, "invalid_args", &message))?;
    let canonical_target = canonical_driver_export_target(&target_argument)
        .map_err(|message| reported_error(command, 2, "invalid_output_directory", &message))?;
    let output_directory = planned_driver_export_directory(&canonical_target)
        .map_err(|message| reported_error(command, 2, "invalid_output_directory", &message))?;

    cli_log(command.json, command.quiet, "Reading driver inventory...");
    let show_progress = !command.quiet && !command.json;
    let progress = |progress: KuduDriverProgress| {
        if show_progress {
            print!("\r  {}", progress.current_label);
            let _ = io::stdout().flush();
        }
    };
    let inventory = provider
        .scan_packages(&progress)
        .map_err(|error| reported_error(command, 1, "driver_scan_failed", &error))?;
    if show_progress {
        println!();
    }
    let packages = select_export_packages(&names, &inventory.packages).map_err(|message| {
        reported_error(command, 1, "driver_export_selection_failed", &message)
    })?;

    write_driver_export_preview(
        command,
        &packages,
        &canonical_target,
        &output_directory,
        confirmed,
    );
    if !confirmed {
        if !command.json && !command.quiet {
            println!("Preview only. Add --confirm and enter the exact phrase to export.");
        }
        return Ok(());
    }
    confirm_driver_export(&names, &output_directory)
        .map_err(|message| reported_error(command, 2, "confirmation_required", &message))?;

    let expected_count = packages.len();
    let progress = |progress: KuduDriverProgress| {
        if !command.quiet && !command.json {
            print!("\r  {}", progress.current_label);
            let _ = io::stdout().flush();
        }
    };
    let result = provider
        .export_packages(
            &KuduDriverExportRequest {
                confirmed: true,
                target_directory: canonical_target.to_string_lossy().into_owned(),
                output_directory: Some(output_directory.to_string_lossy().into_owned()),
                packages,
            },
            &progress,
            &|| false,
        )
        .map_err(|error| reported_error(command, 1, "driver_export_failed", &error))?;
    if !command.quiet && !command.json {
        println!();
    }
    if write_driver_export_result(&result, command, expected_count) {
        Ok(())
    } else if command.json {
        Err((1, String::new()))
    } else {
        Err((
            1,
            "驱动导出未全部完成；请检查逐项结果和保留的备份目录。".to_owned(),
        ))
    }
}

fn parse_export_args(args: &[String]) -> Result<(String, String, bool), String> {
    let mut action_seen = false;
    let mut names = None;
    let mut output = None;
    let mut confirmed = false;
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "export" if !action_seen => action_seen = true,
            "--json" | "--quiet" | "-q" => {}
            "--output" if action_seen => {
                if output.is_some() || index + 1 >= args.len() {
                    return Err(
                        "Use --output exactly once with an absolute existing directory.".to_owned(),
                    );
                }
                index += 1;
                let value = args[index].clone();
                if value.starts_with('-') {
                    return Err(
                        "Use --output exactly once with an absolute existing directory.".to_owned(),
                    );
                }
                output = Some(value);
            }
            "--confirm" if action_seen => {
                if confirmed {
                    return Err("--confirm may be supplied only once.".to_owned());
                }
                confirmed = true;
            }
            value if value.starts_with('-') => {
                return Err(format!("Unsupported export option: {value}"));
            }
            value if !action_seen => {
                return Err(format!("Expected 'export' before {value}."));
            }
            value => {
                if names.replace(value.to_owned()).is_some() {
                    return Err("Provide one comma-separated OEM INF list.".to_owned());
                }
            }
        }
        index += 1;
    }
    if !action_seen {
        return Err("Missing export action.".to_owned());
    }
    let names = names.ok_or_else(|| "Provide a comma-separated OEM INF list.".to_owned())?;
    let output =
        output.ok_or_else(|| "Use --output with an absolute existing directory.".to_owned())?;
    Ok((names, output, confirmed))
}

fn parse_export_names(value: &str) -> Result<Vec<String>, String> {
    let names = split_csv(value);
    if names.is_empty() || names.len() > MAX_KUDU_DRIVER_EXPORT_COUNT {
        return Err(format!(
            "Choose between 1 and {MAX_KUDU_DRIVER_EXPORT_COUNT} OEM INF names."
        ));
    }
    let mut seen = HashSet::new();
    for name in &names {
        if !validate_driver_package_name(name) || !seen.insert(name.to_ascii_lowercase()) {
            return Err(
                "The export list contains an invalid or duplicate OEM INF name.".to_owned(),
            );
        }
    }
    Ok(names)
}

fn canonical_driver_export_target(value: &str) -> Result<PathBuf, String> {
    if value.chars().any(char::is_control) {
        return Err("The output directory path cannot contain control characters.".to_owned());
    }
    let requested = PathBuf::from(value);
    if !requested.is_absolute() {
        return Err("The output directory must be an absolute path.".to_owned());
    }
    let canonical = std::fs::canonicalize(&requested)
        .map_err(|error| format!("The output directory is unavailable: {error}"))?;
    if !canonical.is_dir() {
        return Err("The output path must be an existing directory.".to_owned());
    }
    if canonical.to_string_lossy().chars().any(char::is_control) {
        return Err("The resolved output directory contains unsupported characters.".to_owned());
    }
    Ok(canonical)
}

fn planned_driver_export_directory(parent: &PathBuf) -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    for attempt in 0..16u8 {
        let candidate = parent.join(format!(
            "AntiDefender-Drivers-{}-{timestamp}-{attempt}",
            std::process::id()
        ));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("无法生成未占用的驱动导出目录名。".to_owned())
}

fn select_export_packages(
    names: &[String],
    inventory: &[KuduDriverPackage],
) -> Result<Vec<KuduDriverExportSelection>, String> {
    names
        .iter()
        .map(|name| {
            let mut matches = inventory
                .iter()
                .filter(|package| package.published_name.eq_ignore_ascii_case(name));
            let package = matches
                .next()
                .ok_or_else(|| format!("{name} is not present in the current driver inventory."))?;
            if matches.next().is_some() {
                return Err(format!(
                    "{name} is ambiguous in the current driver inventory."
                ));
            }
            Ok(KuduDriverExportSelection {
                published_name: package.published_name.clone(),
                original_name: package.original_name.clone(),
                provider: package.provider.clone(),
                class_name: package.class_name.clone(),
                version: package.version.clone(),
            })
        })
        .collect()
}

fn write_driver_export_preview(
    command: &DriversCliCommand,
    packages: &[KuduDriverExportSelection],
    parent_directory: &PathBuf,
    output_directory: &PathBuf,
    confirmed: bool,
) {
    let package_values = packages
        .iter()
        .map(|package| {
            json!({
                "publishedName": package.published_name,
                "originalName": package.original_name,
                "provider": package.provider,
                "className": package.class_name,
                "version": package.version,
            })
        })
        .collect::<Vec<_>>();
    if command.json && !confirmed {
        print_json(&json!({
            "action": "export",
            "status": "preview",
            "targetDirectory": output_directory,
            "parentDirectory": parent_directory,
            "confirmedRequired": true,
            "packages": package_values,
        }));
    } else if command.json && !command.quiet {
        eprintln!("Driver export preview");
        eprintln!("  Destination: {}", output_directory.display());
        for package in packages {
            eprintln!(
                "  {} | {} | {} | {} | {}",
                package.published_name,
                package.original_name,
                package.provider,
                package.class_name,
                package.version
            );
        }
    } else if !command.json && !command.quiet {
        println!("Driver export preview");
        println!("  Destination: {}", output_directory.display());
        println!("  Parent directory: {}", parent_directory.display());
        for package in packages {
            println!(
                "  {} | {} | {} | {} | {}",
                package.published_name,
                package.original_name,
                package.provider,
                package.class_name,
                package.version
            );
        }
    }
}

fn confirm_driver_export(names: &[String], output_directory: &PathBuf) -> Result<(), String> {
    let stdin = io::stdin();
    let stderr = io::stderr();
    if !stdin.is_terminal() || !stderr.is_terminal() {
        return Err(
            "--confirm requires an interactive terminal; no files were exported.".to_owned(),
        );
    }
    let phrase = format!(
        "EXPORT DRIVERS {} TO {}",
        names.join(","),
        output_directory.display()
    );
    eprintln!("Exact confirmation phrase: {phrase}");
    eprint!("Enter the full phrase to export these drivers: ");
    let _ = stderr.lock().flush();
    let mut input = String::new();
    match stdin.read_line(&mut input) {
        Ok(_)
            if input.trim_end_matches(|character| character == '\r' || character == '\n')
                == phrase =>
        {
            Ok(())
        }
        _ => Err("Confirmation phrase did not match; no files were exported.".to_owned()),
    }
}

fn write_driver_export_result(
    result: &app_core::kudu_driver_manager::KuduDriverExportResult,
    command: &DriversCliCommand,
    expected_count: usize,
) -> bool {
    let complete = !result.cancelled
        && result.items.len() == expected_count
        && !result.items.is_empty()
        && result
            .items
            .iter()
            .all(|item| item.status == KuduDriverExportItemStatus::Exported);
    let status = if complete {
        "completed"
    } else if result.cancelled {
        "cancelled"
    } else {
        "partial"
    };
    let items = result
        .items
        .iter()
        .map(|item| {
            json!({
                "publishedName": item.published_name,
                "status": match item.status {
                    KuduDriverExportItemStatus::Exported => "exported",
                    KuduDriverExportItemStatus::Failed => "failed",
                    KuduDriverExportItemStatus::SkippedChanged => "skipped_changed",
                    KuduDriverExportItemStatus::Cancelled => "cancelled",
                    KuduDriverExportItemStatus::NotAttempted => "not_attempted",
                },
                "outputDirectory": item.output_directory,
                "exportedInfPath": item.exported_inf_path,
                "error": item.error,
            })
        })
        .collect::<Vec<_>>();
    write_result_value(
        &json!({
            "status": status,
            "outputDirectory": result.output_directory,
            "cancelled": result.cancelled,
            "items": items,
        }),
        command,
    );
    complete
}

fn run_scan(
    provider: &dyn KuduDriverManagerProvider,
    command: &DriversCliCommand,
) -> Result<(), (u8, String)> {
    cli_log(command.json, command.quiet, "Scanning driver packages...");
    let show_progress = !command.quiet && !command.json;
    let progress = |progress: KuduDriverProgress| {
        if show_progress {
            print!("\r  {}", progress.current_label);
            let _ = std::io::Write::flush(&mut std::io::stdout());
        }
    };
    let result = match provider.scan_packages(&progress) {
        Ok(result) => result,
        Err(error) => {
            return Err(reported_error(command, 1, "driver_scan_failed", &error));
        }
    };
    if show_progress {
        println!();
    }
    write_scan_result(&result, command.json, command.quiet);
    Ok(())
}

fn run_clean(
    provider: &dyn KuduDriverManagerProvider,
    command: &DriversCliCommand,
) -> Result<(), (u8, String)> {
    let Some(name_argument) = command.values.first() else {
        return report_usage(command, "kudu --cli drivers clean <name1,name2,...>");
    };
    // The upstream driver-clean operation is Windows-only and returns an empty result elsewhere.
    // Avoid probing Windows tools or trying to resolve a Windows backup directory on other OSes.
    if !cfg!(windows) {
        write_driver_clean_result(&empty_driver_clean_result(), command);
        return Ok(());
    }
    let published_names = split_csv(name_argument);
    cli_log(
        command.json,
        command.quiet,
        &format!("Removing {} driver packages...", published_names.len()),
    );
    // Running this explicit command authorizes only the listed package names. The provider
    // revalidates each name and active hardware binding and requires an exported rollback copy.
    let progress = |_progress: KuduDriverProgress| {};
    let result = provider
        .clean_packages(
            &KuduDriverCleanRequest {
                confirmed: true,
                published_names,
            },
            &progress,
        )
        .map_err(|error| reported_error(command, 1, "clean_failed", &error))?;
    write_driver_clean_result(&result, command);
    Ok(())
}

fn driver_clean_needs_backup_root(command: &DriversCliCommand, is_windows: bool) -> bool {
    matches!(command.action, DriversCliAction::Clean)
        && is_windows
        && command.values.first().is_some_and(|value| {
            split_csv(value)
                .iter()
                .any(|name| validate_driver_package_name(name))
        })
}

fn empty_driver_clean_result() -> KuduDriverActionResult {
    KuduDriverActionResult {
        installed: 0,
        removed: 0,
        failed: 0,
        reboot_required: false,
        space_recovered: 0,
        space_recovered_complete: true,
        rollback_backups: Vec::new(),
        errors: Vec::new(),
    }
}

fn run_check_updates(
    provider: &dyn KuduDriverManagerProvider,
    command: &DriversCliCommand,
) -> Result<(), (u8, String)> {
    cli_log(
        command.json,
        command.quiet,
        "Checking for driver updates...",
    );
    let result = scan_updates(provider, !command.quiet && !command.json)
        .map_err(|error| reported_error(command, 1, "scan_failed", &error))?;
    write_update_scan_result(&result, command.json, command.quiet);
    Ok(())
}

fn scan_updates(
    provider: &dyn KuduDriverManagerProvider,
    show_progress: bool,
) -> Result<KuduDriverUpdateScanResult, String> {
    let progress = |progress: KuduDriverProgress| {
        if show_progress {
            print!("\r  {}", progress.current_label);
            let _ = std::io::Write::flush(&mut std::io::stdout());
        }
    };
    let result = provider.scan_updates(&progress);
    if show_progress {
        println!();
    }
    result
}

fn run_update(
    provider: &dyn KuduDriverManagerProvider,
    command: &DriversCliCommand,
) -> Result<(), (u8, String)> {
    cli_log(
        command.json,
        command.quiet,
        "Checking for driver updates...",
    );
    let result = scan_updates(provider, false)
        .map_err(|error| reported_error(command, 1, "scan_failed", &error))?;
    if result.updates.is_empty() {
        write_message(command, "No updates available", "Drivers are up to date.");
        return Ok(());
    }
    let (update_ids, ignored, not_offered) =
        select_driver_update_ids(&command.values, command.all, &result);
    if !ignored.is_empty() || !not_offered.is_empty() {
        let message = update_refusal_message(&ignored, &not_offered);
        if command.json {
            print_json(&json!({
                "error": "Refusing to install",
                "ignored": ignored,
                "notOffered": not_offered,
            }));
            return Err((2, String::new()));
        }
        return Err((2, message));
    }
    if update_ids.is_empty() {
        return report_usage(command, "kudu --cli drivers update <id,...> or --all");
    }
    cli_log(
        command.json,
        command.quiet,
        &format!("Installing {} driver updates...", update_ids.len()),
    );
    let show_progress = !command.quiet && !command.json;
    let progress = |progress: KuduDriverProgress| {
        if show_progress {
            print!("\r  {}", progress.current_label);
            let _ = std::io::Write::flush(&mut std::io::stdout());
        }
    };
    let result = provider
        .apply(
            &KuduDriverApplyRequest {
                confirmed: true,
                update_ids,
                stale_published_names: Vec::new(),
            },
            &progress,
        )
        .map_err(|error| reported_error(command, 1, "install_failed", &error))?;
    if show_progress {
        println!();
    }
    write_install_result(&result, command);
    Ok(())
}

fn select_driver_update_ids(
    values: &[String],
    all: bool,
    result: &KuduDriverUpdateScanResult,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let requested = if all {
        result
            .updates
            .iter()
            .map(|update| update.update_id.clone())
            .collect()
    } else {
        values
            .first()
            .map(|value| split_csv(value))
            .unwrap_or_default()
    };
    let offered = result
        .updates
        .iter()
        .map(|update| update.update_id.as_str())
        .collect::<HashSet<_>>();
    let ignored_ids = result
        .ignored_updates
        .iter()
        .map(|update| update.update_id.as_str())
        .collect::<HashSet<_>>();
    let mut selected = Vec::new();
    let mut ignored = Vec::new();
    let mut not_offered = Vec::new();
    for update_id in requested {
        if offered.contains(update_id.as_str()) {
            selected.push(update_id);
        } else if ignored_ids.contains(update_id.as_str()) {
            ignored.push(update_id);
        } else {
            not_offered.push(update_id);
        }
    }
    (selected, ignored, not_offered)
}

fn run_ignore(
    provider: &dyn KuduDriverManagerProvider,
    command: &DriversCliCommand,
    ignored: bool,
) -> Result<(), (u8, String)> {
    let action = if ignored { "ignore" } else { "unignore" };
    let Some(id_argument) = command.values.first() else {
        return report_usage(
            command,
            &format!("kudu --cli drivers {action} <update-id,...>"),
        );
    };
    let update_ids = split_csv(id_argument);
    if update_ids.is_empty() {
        return report_usage(
            command,
            &format!("kudu --cli drivers {action} <update-id,...>"),
        );
    }
    let mut results = serde_json::Map::new();
    for update_id in update_ids {
        let result = provider
            .set_update_ignored(&update_id, ignored)
            .map_err(|error| reported_error(command, 1, "ignore_failed", &error))?;
        if !command.json {
            let state = if ignored { "Ignored" } else { "Restored" };
            let windows_update = if result.windows_update_hidden {
                "(Windows Update updated)".to_owned()
            } else {
                format!(
                    "(Windows Update not changed: {})",
                    result.error.as_deref().unwrap_or("unknown")
                )
            };
            cli_log(
                command.json,
                command.quiet,
                &format!("{state} {update_id} {windows_update}"),
            );
        } else {
            results.insert(update_id, ignore_result_json(&result));
        }
    }
    if command.json {
        print_json(&Value::Object(results));
    }
    Ok(())
}

fn split_csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn write_update_scan_result(result: &KuduDriverUpdateScanResult, json_output: bool, quiet: bool) {
    if json_output {
        print_json(&json!({
            "updates": result.updates.iter().map(driver_update_json).collect::<Vec<_>>(),
            "count": result.updates.len(),
            "ignoredUpdates": result.ignored_updates.iter().map(driver_update_json).collect::<Vec<_>>(),
            "updatesDisabled": result.updates_disabled,
        }));
    } else if !quiet {
        if result.updates_disabled {
            println!("Windows driver-update policy is disabled; scan skipped.");
        } else {
            println!("Found {} driver updates", result.updates.len());
            for update in &result.updates {
                println!("  {} [{}]", update.update_title, update.update_id);
            }
            if !result.ignored_updates.is_empty() {
                println!("Ignored {} driver updates", result.ignored_updates.len());
                for update in &result.ignored_updates {
                    println!("  {} [{}]", update.update_title, update.update_id);
                }
            }
        }
    }
}

fn driver_update_json(update: &KuduDriverUpdate) -> Value {
    json!({
        "id": update.id,
        "updateId": update.update_id,
        "deviceName": update.device_name,
        "deviceId": update.device_id,
        "className": update.class_name,
        "currentVersion": update.current_version,
        "currentDate": update.current_date,
        "availableVersion": update.available_version,
        "availableDate": update.available_date,
        "provider": update.provider,
        "updateTitle": update.update_title,
        "downloadSize": update.download_size,
        "selected": update.selected,
        "isHidden": update.is_hidden,
    })
}

fn write_install_result(result: &KuduDriverActionResult, command: &DriversCliCommand) {
    let errors = result
        .errors
        .iter()
        .map(|error| json!({ "deviceName": error.item, "reason": error.reason }))
        .collect::<Vec<_>>();
    let output = json!({
        "installed": result.installed,
        "failed": result.failed,
        "rebootRequired": result.reboot_required,
        "errors": errors,
    });
    write_result_value(&output, command);
}

fn write_driver_clean_result(result: &KuduDriverActionResult, command: &DriversCliCommand) {
    write_result_value(&driver_clean_result_json(result), command);
}

fn driver_clean_result_json(result: &KuduDriverActionResult) -> Value {
    let errors = result
        .errors
        .iter()
        .map(|error| json!({ "publishedName": error.item, "reason": error.reason }))
        .collect::<Vec<_>>();
    json!({
        "removed": result.removed,
        "failed": result.failed,
        "removedPackageBytesEstimate": result.space_recovered,
        "removedPackageBytesEstimateComplete": result.space_recovered_complete,
        // Keep the established keys for existing CLI consumers; values are file-length estimates,
        // not a measurement of exclusive or actually reclaimed disk space.
        "spaceRecovered": result.space_recovered,
        "spaceRecoveredComplete": result.space_recovered_complete,
        "errors": errors,
    })
}

fn ignore_result_json(result: &KuduDriverIgnoreResult) -> Value {
    json!({
        "windowsUpdateHidden": result.windows_update_hidden,
        "error": result.error,
    })
}

fn write_result_value(value: &Value, command: &DriversCliCommand) {
    if command.json {
        print_json(value);
    } else if !command.quiet {
        if let Some(object) = value.as_object() {
            for (key, value) in object {
                let value = if value.is_array() || value.is_object() {
                    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
                } else {
                    value.to_string()
                };
                println!("  {key}: {value}");
            }
        } else {
            println!("{value}");
        }
    }
}

fn write_message(command: &DriversCliCommand, json_message: &str, text_message: &str) {
    if command.json {
        print_json(&json!({ "message": json_message }));
    } else if !command.quiet {
        println!("{text_message}");
    }
}

fn reported_error(
    command: &DriversCliCommand,
    code: u8,
    kind: &str,
    message: &str,
) -> (u8, String) {
    if command.json {
        println!("{}", json!({ "error": kind, "message": message }));
        (code, String::new())
    } else {
        (code, message.to_owned())
    }
}

fn report_usage(command: &DriversCliCommand, usage: &str) -> Result<(), (u8, String)> {
    if command.json {
        println!("{}", json!({ "error": "invalid_usage", "usage": usage }));
        Err((2, String::new()))
    } else {
        Err((2, format!("Usage: {usage}")))
    }
}

fn update_refusal_message(ignored: &[String], not_offered: &[String]) -> String {
    let mut parts = Vec::new();
    if !ignored.is_empty() {
        parts.push(format!(
            "ignored: {} (run \"drivers unignore\" first)",
            ignored.join(", ")
        ));
    }
    if !not_offered.is_empty() {
        parts.push(format!("not offered: {}", not_offered.join(", ")));
    }
    format!("Refusing to install — {}", parts.join("; "))
}

#[cfg(test)]
fn empty_scan_result() -> KuduDriverScanResult {
    KuduDriverScanResult {
        packages: Vec::new(),
        total_stale_size: 0,
        total_stale_count: 0,
        total_current_count: 0,
        enumeration_mode: KuduDriverEnumerationMode::Unknown,
    }
}

fn write_scan_result(result: &KuduDriverScanResult, json_output: bool, quiet: bool) {
    if json_output {
        let packages = result.packages.iter().map(package_json).collect::<Vec<_>>();
        let enumeration_mode = match result.enumeration_mode {
            KuduDriverEnumerationMode::StructuredXml => "structured_xml",
            KuduDriverEnumerationMode::LegacyTextFallback => "legacy_text_fallback",
            KuduDriverEnumerationMode::Unknown => "unknown",
        };
        print_json(&json!({
            "packages": packages,
            "count": result.packages.len(),
            "enumerationMode": enumeration_mode,
        }));
    } else if !quiet {
        println!("Found {} driver packages", result.packages.len());
        println!("Enumeration: {}", result.enumeration_mode.label());
        if result.enumeration_mode == KuduDriverEnumerationMode::LegacyTextFallback {
            println!("Warning: legacy localized text can be unreadable on non-English Windows.");
        }
        for package in &result.packages {
            println!(
                "  {} — {} — {}",
                package.published_name, package.class_name, package.version
            );
        }
    }
}

fn package_json(package: &KuduDriverPackage) -> Value {
    json!({
        "id": package.id,
        "publishedName": package.published_name,
        "originalName": package.original_name,
        "provider": package.provider,
        "className": package.class_name,
        "version": package.version,
        "date": package.date,
        "signer": package.signer,
        "folderPath": package.folder_path,
        "size": package.size_bytes,
        "sizeKnown": package.size_known,
        "bindingState": match package.binding_state {
            app_core::kudu_driver_manager::KuduDriverBindingState::BoundToDeviceRecord => "bound_to_device_record",
            app_core::kudu_driver_manager::KuduDriverBindingState::NoDeviceRecord => "no_device_record",
            app_core::kudu_driver_manager::KuduDriverBindingState::Unknown => "unknown",
        },
        "isCurrent": package.is_current,
        "selected": package.selected,
    })
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_owned())
    );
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

const DRIVERS_USAGE: &str =
    "kudu --cli drivers <scan|clean|check-updates|update|ignore|unignore> [names|ids|--all]\n  kudu --cli drivers export <oem.inf,...> --output <absolute-directory> [--confirm] [--json]";

fn report_usage_args(args: &[String]) -> Result<(), (u8, String)> {
    if args.iter().any(|argument| argument == "--json") {
        println!(
            "{}",
            json!({ "error": "invalid_usage", "usage": DRIVERS_USAGE })
        );
        Err((2, String::new()))
    } else {
        Err((2, format!("Usage: {DRIVERS_USAGE}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package() -> KuduDriverPackage {
        KuduDriverPackage {
            id: "oem42.inf-10.1.45.9".to_owned(),
            published_name: "oem42.inf".to_owned(),
            original_name: "sample.inf".to_owned(),
            provider: "Sample Vendor".to_owned(),
            class_name: "Net".to_owned(),
            version: "10.1.45.9".to_owned(),
            date: "07/18/1968".to_owned(),
            signer: "Sample Signer".to_owned(),
            folder_path: r"C:\Windows\System32\DriverStore\FileRepository\sample".to_owned(),
            size_bytes: 2048,
            size_known: true,
            binding_state:
                app_core::kudu_driver_manager::KuduDriverBindingState::BoundToDeviceRecord,
            is_current: true,
            selected: false,
        }
    }

    #[test]
    fn parses_supported_actions_including_driver_clean() {
        assert_eq!(
            parse_command(&["--json".to_owned(), "scan".to_owned(), "--quiet".to_owned(),])
                .unwrap(),
            DriversCliCommand {
                action: DriversCliAction::Scan,
                json: true,
                quiet: true,
                all: false,
                values: Vec::new(),
            }
        );
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            DriversCliAction::Help
        );
        assert_eq!(
            parse_command(&[
                "--all".to_owned(),
                "update".to_owned(),
                "id-1,id-2".to_owned(),
            ])
            .unwrap(),
            DriversCliCommand {
                action: DriversCliAction::Update,
                json: false,
                quiet: false,
                all: true,
                values: vec!["id-1,id-2".to_owned()],
            }
        );
        assert_eq!(
            parse_command(&["ignore".to_owned(), "id-1,id-2".to_owned()])
                .unwrap()
                .action,
            DriversCliAction::Ignore
        );
        assert_eq!(
            parse_command(&["check-updates".to_owned()]).unwrap().action,
            DriversCliAction::CheckUpdates
        );
        assert_eq!(
            parse_command(&[
                "clean".to_owned(),
                "oem42.inf,oem99.inf".to_owned(),
                "--json".to_owned(),
            ])
            .unwrap(),
            DriversCliCommand {
                action: DriversCliAction::Clean,
                json: true,
                quiet: false,
                all: false,
                values: vec!["oem42.inf,oem99.inf".to_owned()],
            }
        );
        assert_eq!(
            parse_command(&[
                "export".to_owned(),
                "oem42.inf".to_owned(),
                "--output".to_owned(),
                r"D:\drivers".to_owned(),
                "--confirm".to_owned(),
                "--json".to_owned(),
            ])
            .unwrap()
            .action,
            DriversCliAction::Export
        );
        assert_eq!(
            parse_command(&["scan".to_owned(), "--ignored-by-upstream".to_owned()])
                .unwrap()
                .action,
            DriversCliAction::Scan
        );
        assert!(parse_command(&["--unknown".to_owned(), "scan".to_owned()]).is_err());
    }

    #[test]
    fn driver_export_requires_one_explicit_list_and_destination() {
        assert_eq!(
            parse_export_args(&[
                "--json".to_owned(),
                "export".to_owned(),
                "oem42.inf,oem17.inf".to_owned(),
                "--output".to_owned(),
                r"D:\driver backups".to_owned(),
                "--confirm".to_owned(),
            ])
            .unwrap(),
            (
                "oem42.inf,oem17.inf".to_owned(),
                r"D:\driver backups".to_owned(),
                true
            )
        );
        assert!(parse_export_args(&[
            "export".to_owned(),
            "oem42.inf".to_owned(),
            "--output".to_owned(),
            r"D:\drivers".to_owned(),
            "--output".to_owned(),
            r"D:\other".to_owned(),
        ])
        .is_err());
        assert!(parse_export_args(&[
            "export".to_owned(),
            "oem42.inf".to_owned(),
            "--confirm".to_owned(),
        ])
        .is_err());
        assert!(parse_export_args(&[
            "export".to_owned(),
            "oem42.inf".to_owned(),
            "--output".to_owned(),
            r"D:\drivers".to_owned(),
            "--unknown".to_owned(),
        ])
        .is_err());
        assert!(parse_export_names("oem42.inf,OEM42.INF").is_err());
        assert!(parse_export_names("../oem42.inf").is_err());
    }

    #[test]
    fn driver_export_selection_carries_exact_inventory_identity() {
        let selected = select_export_packages(&["oem42.inf".to_owned()], &[package()]).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].published_name, "oem42.inf");
        assert_eq!(selected[0].original_name, "sample.inf");
        assert_eq!(selected[0].provider, "Sample Vendor");
        assert_eq!(selected[0].class_name, "Net");
        assert_eq!(selected[0].version, "10.1.45.9");
        assert!(select_export_packages(&["oem3.inf".to_owned()], &[package()]).is_err());
    }

    #[test]
    fn driver_clean_resolves_rollback_root_only_for_valid_windows_oem_names() {
        let clean = parse_command(&["clean".to_owned(), "bad.inf,oem42.inf".to_owned()]).unwrap();
        assert!(driver_clean_needs_backup_root(&clean, true));
        assert!(!driver_clean_needs_backup_root(&clean, false));

        let invalid_only =
            parse_command(&["clean".to_owned(), "bad.inf,../oem3.inf".to_owned()]).unwrap();
        assert!(!driver_clean_needs_backup_root(&invalid_only, true));

        let scan = parse_command(&["scan".to_owned(), "oem42.inf".to_owned()]).unwrap();
        assert!(!driver_clean_needs_backup_root(&scan, true));
    }

    #[test]
    fn json_matches_upstream_driver_scan_projection() {
        let value = package_json(&package());
        assert_eq!(value["publishedName"], "oem42.inf");
        assert_eq!(value["className"], "Net");
        assert_eq!(
            value["folderPath"],
            r"C:\Windows\System32\DriverStore\FileRepository\sample"
        );
        assert_eq!(value["size"], 2048);
        assert_eq!(value["sizeKnown"], true);
        assert_eq!(value["bindingState"], "bound_to_device_record");
        assert_eq!(value["isCurrent"], true);
        assert_eq!(value["selected"], false);
        assert!(value.get("class_name").is_none());
    }

    #[test]
    fn driver_clean_json_keeps_upstream_result_shape_and_published_name_errors() {
        let result = KuduDriverActionResult {
            installed: 0,
            removed: 1,
            failed: 1,
            reboot_required: false,
            space_recovered: 2048,
            space_recovered_complete: true,
            rollback_backups: vec![
                r"C:\Kudu Backups\driver-rollback-1\oem42.inf\sample.inf".to_owned()
            ],
            errors: vec![app_core::kudu_driver_manager::KuduDriverActionError {
                item: "../invalid.inf".to_owned(),
                reason: "Invalid driver package name".to_owned(),
            }],
        };
        let value = driver_clean_result_json(&result);
        assert_eq!(value["removed"], 1);
        assert_eq!(value["failed"], 1);
        assert_eq!(value["spaceRecovered"], 2048);
        assert_eq!(value["spaceRecoveredComplete"], true);
        assert_eq!(value["errors"][0]["publishedName"], "../invalid.inf");
        assert!(value.get("rollbackBackups").is_none());
    }

    fn update(update_id: &str, hidden: bool) -> KuduDriverUpdate {
        KuduDriverUpdate {
            id: format!("{update_id}-1.0"),
            update_id: update_id.to_owned(),
            device_name: "Test device".to_owned(),
            device_id: "PCI\\VEN_1234".to_owned(),
            class_name: "Display".to_owned(),
            current_version: "1.0".to_owned(),
            current_date: "2025-01-01".to_owned(),
            available_version: "2.0".to_owned(),
            available_date: "2026-01-01".to_owned(),
            provider: "Test Vendor".to_owned(),
            update_title: "Test driver 2.0".to_owned(),
            download_size: "1 MB".to_owned(),
            selected: !hidden,
            is_hidden: hidden,
        }
    }

    #[test]
    fn json_driver_update_fields_keep_the_upstream_camel_case_shape() {
        let value = driver_update_json(&update("update-1", false));
        assert_eq!(value["updateId"], "update-1");
        assert_eq!(value["deviceName"], "Test device");
        assert_eq!(value["currentVersion"], "1.0");
        assert_eq!(value["availableVersion"], "2.0");
        assert_eq!(value["isHidden"], false);
        assert!(value.get("update_id").is_none());
    }

    #[test]
    fn update_selection_rejects_ignored_and_unoffered_ids_and_all_uses_offered_only() {
        let result = KuduDriverUpdateScanResult {
            updates: vec![update("offered", false)],
            ignored_updates: vec![update("ignored", true)],
            total_available: 1,
            scan_duration_ms: 0,
            updates_disabled: false,
        };
        assert_eq!(
            select_driver_update_ids(&["offered,ignored,unknown".to_owned()], false, &result),
            (
                vec!["offered".to_owned()],
                vec!["ignored".to_owned()],
                vec!["unknown".to_owned()],
            )
        );
        assert_eq!(
            select_driver_update_ids(&[], true, &result),
            (vec!["offered".to_owned()], Vec::new(), Vec::new())
        );
    }

    #[test]
    fn scan_output_keeps_upstream_count_and_empty_failure_shape() {
        let result = empty_scan_result();
        assert_eq!(result.packages.len(), 0);
        assert_eq!(result.total_stale_count, 0);
        assert_eq!(result.total_current_count, 0);
        let value = json!({ "packages": result.packages.iter().map(package_json).collect::<Vec<_>>(), "count": result.packages.len() });
        assert_eq!(value, json!({ "packages": [], "count": 0 }));
    }
}
