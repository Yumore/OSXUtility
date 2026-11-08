use app_core::kudu_privacy_shield::{
    KuduPrivacyApplyResult, KuduPrivacyScanProgress, KuduPrivacySetting, KuduPrivacyShieldProvider,
    KuduPrivacyShieldState,
};
use app_platform_windows::{
    kudu_user_data_directory, WindowsKuduPrivacyShield, WindowsKuduRecovery,
};
use serde_json::{json, Value};
use std::sync::Arc;

const USAGE: &str = "kudu --cli privacy <scan|apply> [--all]";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PrivacyCliAction {
    Help,
    Version,
    Scan,
    Apply,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct PrivacyCliCommand {
    action: PrivacyCliAction,
    all: bool,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(_) => {
            let json_output = args.iter().any(|argument| argument == "--json");
            return Err(report_usage(json_output));
        }
    };
    match command.action {
        PrivacyCliAction::Help => println!("Usage: {USAGE}"),
        PrivacyCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        PrivacyCliAction::Scan | PrivacyCliAction::Apply => {
            let user_data_directory = kudu_user_data_directory()
                .map_err(|message| report_error(command.json, 1, "operation_failed", &message))?;
            let provider = WindowsKuduPrivacyShield::new(
                Arc::new(WindowsKuduRecovery),
                user_data_directory,
            )
            .map_err(|message| report_error(command.json, 1, "operation_failed", &message))?;
            run_with_provider(command, &provider)?;
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<PrivacyCliCommand, String> {
    let mut all = false;
    let mut json_output = false;
    let mut quiet = false;
    let mut verbose = false;
    let mut help = false;
    let mut version = false;
    let mut positional = Vec::new();

    for argument in args {
        match argument.as_str() {
            "--all" => all = true,
            "--json" => json_output = true,
            "--quiet" | "-q" => quiet = true,
            "--verbose" => verbose = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--include-cache-resets" | "--include-maintenance" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 privacy 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }

    if quiet && verbose {
        return Err("--verbose and --quiet are mutually exclusive".to_owned());
    }

    let action = if help {
        PrivacyCliAction::Help
    } else if version {
        PrivacyCliAction::Version
    } else {
        match positional.as_slice() {
            ["scan"] => PrivacyCliAction::Scan,
            ["apply"] => PrivacyCliAction::Apply,
            _ => return Err(format!("用法：{USAGE}")),
        }
    };

    Ok(PrivacyCliCommand {
        action,
        all,
        json: json_output,
        quiet,
    })
}

fn run_with_provider(
    command: PrivacyCliCommand,
    provider: &dyn KuduPrivacyShieldProvider,
) -> Result<(), (u8, String)> {
    match command.action {
        PrivacyCliAction::Help | PrivacyCliAction::Version => Ok(()),
        PrivacyCliAction::Scan => {
            cli_log(command, "Scanning privacy settings...");
            let state = scan(provider, command)?;
            write_scan(&state, command);
            Ok(())
        }
        PrivacyCliAction::Apply => {
            cli_log(command, "Scanning privacy settings...");
            let state = scan(provider, command)?;
            let skipped_unknown = unknown_setting_count(&state.settings);
            let ids = select_apply_ids(&state.settings, command.all);
            if ids.is_empty() {
                if command.json {
                    report_skipped_unknown(command, skipped_unknown);
                    print_json(&json!({ "message": "Nothing to apply" }));
                } else if !command.quiet {
                    println!("{}", empty_apply_text(skipped_unknown));
                }
                return Ok(());
            }

            report_skipped_unknown(command, skipped_unknown);
            cli_log(
                command,
                &format!("Applying {} privacy settings...", ids.len()),
            );
            let result = provider.apply(&ids);
            write_apply_result(&result, command);
            // The frozen Kudu CLI reports per-setting failures in its result
            // payload but leaves the command exit status successful.
            Ok(())
        }
    }
}

fn scan(
    provider: &dyn KuduPrivacyShieldProvider,
    command: PrivacyCliCommand,
) -> Result<KuduPrivacyShieldState, (u8, String)> {
    let mut ignore_progress = |_progress: KuduPrivacyScanProgress| {};
    provider
        .scan(&mut ignore_progress)
        .map_err(|message| report_error(command.json, 1, "operation_failed", &message))
}

fn select_apply_ids(settings: &[KuduPrivacySetting], all: bool) -> Vec<String> {
    settings
        .iter()
        .filter(|setting| setting.scan_error.is_none() && (all || !setting.enabled))
        .map(|setting| setting.id.to_owned())
        .collect()
}

fn unknown_setting_count(settings: &[KuduPrivacySetting]) -> usize {
    settings
        .iter()
        .filter(|setting| setting.scan_error.is_some())
        .count()
}

fn report_skipped_unknown(command: PrivacyCliCommand, count: usize) {
    if let Some(message) = skipped_unknown_message(count) {
        cli_log(command, &message);
    }
}

fn skipped_unknown_message(count: usize) -> Option<String> {
    (count > 0).then(|| format!("Skipped {count} privacy settings with unknown status."))
}

fn empty_apply_text(skipped_unknown: usize) -> String {
    if skipped_unknown == 0 {
        "All recommended settings already applied.".to_owned()
    } else {
        format!("Nothing to apply; skipped {skipped_unknown} privacy settings with unknown status.")
    }
}

fn write_scan(state: &KuduPrivacyShieldState, command: PrivacyCliCommand) {
    if command.json {
        print_json(&scan_json(state));
    } else if !command.quiet {
        println!("Found {} privacy settings", state.settings.len());
        for setting in &state.settings {
            println!("{}", setting_text(setting));
        }
    }
}

fn scan_json(state: &KuduPrivacyShieldState) -> Value {
    let settings = state.settings.iter().map(setting_json).collect::<Vec<_>>();
    json!({ "settings": settings, "count": state.settings.len() })
}

fn setting_json(setting: &KuduPrivacySetting) -> Value {
    let mut value = json!({
        "id": setting.id,
        "category": setting.category.key(),
        "label": setting.label,
        "description": setting.description,
        "enabled": setting.enabled,
        "reversible": setting.reversible,
        "requiresAdmin": setting.requires_admin,
    });
    if let Some(scan_error) = setting.scan_error.as_deref() {
        value["scanError"] = json!(scan_error);
    }
    if let Some(depends_on) = setting.depends_on {
        value["dependsOn"] = json!(depends_on);
    }
    value
}

fn setting_status(setting: &KuduPrivacySetting) -> &'static str {
    if setting.scan_error.is_some() {
        "UNKNOWN"
    } else if setting.enabled {
        "ON"
    } else {
        "OFF"
    }
}

fn setting_text(setting: &KuduPrivacySetting) -> String {
    let scan_error = setting
        .scan_error
        .as_deref()
        .map(|reason| format!(" (scan error: {reason})"))
        .unwrap_or_default();
    format!(
        "  [{}] {} — {}{}",
        setting_status(setting),
        setting.label,
        setting.description,
        scan_error
    )
}

fn apply_result_json(result: &KuduPrivacyApplyResult) -> Value {
    let errors = result
        .errors
        .iter()
        .map(|error| {
            json!({
                "id": error.id,
                "label": error.label,
                "reason": error.reason,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "succeeded": result.succeeded,
        "failed": result.failed,
        "errors": errors,
    })
}

fn write_apply_result(result: &KuduPrivacyApplyResult, command: PrivacyCliCommand) {
    if command.json {
        print_json(&apply_result_json(result));
    } else if !command.quiet {
        println!("  succeeded: {}", result.succeeded);
        println!("  failed: {}", result.failed);
        let errors = apply_result_json(result)["errors"].to_string();
        println!("  errors: {errors}");
    }
}

fn cli_log(command: PrivacyCliCommand, message: &str) {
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
        // Match the upstream CLI: usage remains visible even in quiet mode.
        println!("Usage: {USAGE}");
    }
    (2, String::new())
}

#[cfg(test)]
mod tests {
    use super::{
        apply_result_json, empty_apply_text, parse_command, run_with_provider, scan_json,
        select_apply_ids, setting_json, setting_status, setting_text, skipped_unknown_message,
        unknown_setting_count, PrivacyCliAction, PrivacyCliCommand,
    };
    use app_core::kudu_privacy_shield::{
        KuduPrivacyApplyError, KuduPrivacyApplyResult, KuduPrivacyCategory,
        KuduPrivacyScanProgress, KuduPrivacySetting, KuduPrivacyShieldProvider,
        KuduPrivacyShieldState,
    };
    use std::sync::Mutex;

    struct FakePrivacyProvider {
        state: KuduPrivacyShieldState,
        apply_result: KuduPrivacyApplyResult,
        applied_ids: Mutex<Vec<String>>,
    }

    impl KuduPrivacyShieldProvider for FakePrivacyProvider {
        fn scan(
            &self,
            _on_progress: &mut dyn FnMut(KuduPrivacyScanProgress),
        ) -> Result<KuduPrivacyShieldState, String> {
            Ok(self.state.clone())
        }

        fn apply(&self, ids: &[String]) -> KuduPrivacyApplyResult {
            *self.applied_ids.lock().unwrap() = ids.to_vec();
            self.apply_result.clone()
        }

        fn revert(&self, _ids: &[String]) -> KuduPrivacyApplyResult {
            KuduPrivacyApplyResult::default()
        }
    }

    fn setting(
        id: &'static str,
        enabled: bool,
        scan_error: Option<&str>,
        depends_on: Option<&'static str>,
    ) -> KuduPrivacySetting {
        KuduPrivacySetting {
            id,
            category: KuduPrivacyCategory::Telemetry,
            label: "Sample privacy setting",
            description: "A sample privacy description",
            enabled,
            reversible: true,
            scan_error: scan_error.map(str::to_owned),
            requires_admin: true,
            depends_on,
        }
    }

    fn provider(
        state: Vec<KuduPrivacySetting>,
        result: KuduPrivacyApplyResult,
    ) -> FakePrivacyProvider {
        FakePrivacyProvider {
            state: KuduPrivacyShieldState {
                settings: state,
                ..KuduPrivacyShieldState::default()
            },
            apply_result: result,
            applied_ids: Mutex::new(Vec::new()),
        }
    }

    #[test]
    fn parses_scan_apply_all_json_and_rejects_extra_arguments() {
        let scan = parse_command(&["scan".to_owned(), "--json".to_owned()]).unwrap();
        assert_eq!(scan.action, PrivacyCliAction::Scan);
        assert!(scan.json);
        assert!(!scan.all);

        let apply = parse_command(&["--all".to_owned(), "apply".to_owned()]).unwrap();
        assert_eq!(apply.action, PrivacyCliAction::Apply);
        assert!(apply.all);

        assert!(parse_command(&["apply".to_owned(), "unexpected".to_owned()]).is_err());
        assert!(parse_command(&["apply".to_owned(), "--unknown".to_owned()]).is_err());
        assert!(parse_command(&[
            "scan".to_owned(),
            "--quiet".to_owned(),
            "--verbose".to_owned()
        ])
        .is_err());
    }

    #[test]
    fn default_and_all_selection_never_include_unknown_settings() {
        let settings = vec![
            setting("unprotected", false, None, None),
            setting("protected", true, None, None),
            setting("unknown", false, Some("access denied"), None),
        ];
        assert_eq!(
            select_apply_ids(&settings, false),
            vec!["unprotected".to_owned()]
        );
        assert_eq!(
            select_apply_ids(&settings, true),
            vec!["unprotected".to_owned(), "protected".to_owned()]
        );
    }

    #[test]
    fn apply_all_never_passes_unknown_ids_to_provider() {
        let provider = provider(
            vec![
                setting("known", false, None, None),
                setting("unknown", false, Some("scan error"), None),
            ],
            KuduPrivacyApplyResult::default(),
        );
        let command = PrivacyCliCommand {
            action: PrivacyCliAction::Apply,
            all: true,
            json: true,
            quiet: false,
        };

        assert!(run_with_provider(command, &provider).is_ok());
        assert_eq!(
            *provider.applied_ids.lock().unwrap(),
            vec!["known".to_owned()]
        );
    }

    #[test]
    fn scan_json_setting_fields_match_upstream_camel_case_shape() {
        let scanned_setting = setting("sample", true, Some("not exposed"), Some("base"));
        assert_eq!(
            setting_json(&scanned_setting),
            serde_json::json!({
                "id": "sample",
                "category": "telemetry",
                "label": "Sample privacy setting",
                "description": "A sample privacy description",
                "enabled": true,
                "reversible": true,
                "requiresAdmin": true,
                "scanError": "not exposed",
                "dependsOn": "base"
            })
        );
        assert!(setting_json(&scanned_setting).get("scan_error").is_none());
        assert_eq!(setting_json(&scanned_setting)["scanError"], "not exposed");
        assert_eq!(setting_status(&scanned_setting), "UNKNOWN");
        assert_eq!(
            setting_text(&scanned_setting),
            "  [UNKNOWN] Sample privacy setting — A sample privacy description (scan error: not exposed)"
        );
        assert_eq!(
            setting_status(&setting("known-off", false, None, None)),
            "OFF"
        );
        assert_eq!(setting_status(&setting("known-on", true, None, None)), "ON");
    }

    #[test]
    fn scan_json_preserves_settings_and_count_fields_and_marks_unknown_state() {
        let state = KuduPrivacyShieldState {
            settings: vec![setting("sample", false, Some("unknown"), None)],
            score: 42,
            total: 12,
            protected: 5,
        };
        assert_eq!(
            scan_json(&state),
            serde_json::json!({
                "settings": [{
                    "id": "sample",
                    "category": "telemetry",
                    "label": "Sample privacy setting",
                    "description": "A sample privacy description",
                    "enabled": false,
                    "reversible": true,
                    "requiresAdmin": true,
                    "scanError": "unknown"
                }],
                "count": 1
            })
        );
    }

    #[test]
    fn apply_reports_the_number_of_skipped_unknown_settings() {
        let settings = vec![
            setting("known", false, None, None),
            setting("unknown-a", false, Some("access denied"), None),
            setting("unknown-b", true, Some("read failed"), None),
        ];
        assert_eq!(unknown_setting_count(&settings), 2);
        assert_eq!(
            skipped_unknown_message(2).as_deref(),
            Some("Skipped 2 privacy settings with unknown status.")
        );
        assert_eq!(skipped_unknown_message(0), None);
        assert_eq!(
            empty_apply_text(2),
            "Nothing to apply; skipped 2 privacy settings with unknown status."
        );
        assert_eq!(
            empty_apply_text(0),
            "All recommended settings already applied."
        );
    }

    #[test]
    fn apply_json_preserves_result_fields_and_error_shape() {
        let result = KuduPrivacyApplyResult {
            succeeded: 1,
            failed: 1,
            errors: vec![KuduPrivacyApplyError {
                id: "setting-a".to_owned(),
                label: "Setting A".to_owned(),
                reason: "access denied".to_owned(),
            }],
        };
        assert_eq!(
            apply_result_json(&result),
            serde_json::json!({
                "succeeded": 1,
                "failed": 1,
                "errors": [{
                    "id": "setting-a",
                    "label": "Setting A",
                    "reason": "access denied"
                }]
            })
        );
    }

    #[test]
    fn partial_apply_failure_preserves_upstream_success_exit_status() {
        let provider = provider(
            vec![setting("setting-a", false, None, None)],
            KuduPrivacyApplyResult {
                succeeded: 0,
                failed: 1,
                errors: vec![KuduPrivacyApplyError {
                    id: "setting-a".to_owned(),
                    label: "Setting A".to_owned(),
                    reason: "access denied".to_owned(),
                }],
            },
        );
        let command = PrivacyCliCommand {
            action: PrivacyCliAction::Apply,
            all: false,
            json: true,
            quiet: false,
        };

        assert!(run_with_provider(command, &provider).is_ok());
    }

    #[test]
    fn zero_selection_does_not_call_provider_apply() {
        let provider = provider(
            vec![
                setting("protected", true, None, None),
                setting("unknown", false, Some("access denied"), None),
            ],
            KuduPrivacyApplyResult::default(),
        );
        let command = PrivacyCliCommand {
            action: PrivacyCliAction::Apply,
            all: false,
            json: false,
            quiet: true,
        };

        assert!(run_with_provider(command, &provider).is_ok());
        assert!(provider.applied_ids.lock().unwrap().is_empty());
    }
}
