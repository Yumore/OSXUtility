use app_core::kudu_cloud::validate_cloud_api_key;
use app_core::kudu_config::{
    resolve_settings_for_locale, setting_at_path, update_config_setting, KuduSettingsProvider,
};
use app_platform_windows::WindowsKuduSettingsStore;
use serde_json::{json, Map, Value};
use std::io::{IsTerminal, Read};
use zeroize::Zeroize;

const CLOUD_API_KEY_SETTING: &str = "cloud.apiKey";
const MAX_CLOUD_API_KEY_STDIN_BYTES: u64 = 4096;

struct SensitiveBytes(Vec<u8>);

impl Drop for SensitiveBytes {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ConfigAction {
    Help,
    Version,
    Get(Option<String>),
    SetCloudApiKeyFromStdin,
    SetCloudApiKeyArgumentRejected,
    Set { key: String, raw_value: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ConfigCommand {
    action: ConfigAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    run_with_provider(args, &WindowsKuduSettingsStore)
}

fn run_with_provider(
    args: &[String],
    provider: &dyn KuduSettingsProvider,
) -> Result<(), (u8, String)> {
    let stdin = std::io::stdin();
    let stdin_is_terminal = stdin.is_terminal();
    let mut stdin = stdin.lock();
    run_with_provider_and_stdin(args, provider, &mut stdin, stdin_is_terminal)
}

fn run_with_provider_and_stdin(
    args: &[String],
    provider: &dyn KuduSettingsProvider,
    stdin: &mut dyn Read,
    stdin_is_terminal: bool,
) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => {
            if is_cloud_api_key_set_intent(args) {
                return report_error(args, 2, api_key_stdin_required_error());
            }
            return report_error(args, 2, json!({"error":"invalid_usage", "message":message}));
        }
    };
    match command.action {
        ConfigAction::Help => println!(
            "Usage: kudu --cli config <get [key]|set <key> <value>|set cloud.apiKey --stdin>"
        ),
        ConfigAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        ConfigAction::Get(key) => {
            let config = provider.read_config().map_err(|message| {
                reported_error(
                    args,
                    1,
                    json!({"error":"operation_failed", "message":message}),
                )
            })?;
            let default_locale = if config.is_none() {
                provider.system_locale()
            } else {
                None
            };
            let settings = resolve_settings_for_locale(config, default_locale.as_deref()).map_err(
                |message| {
                    reported_error(
                        args,
                        1,
                        json!({"error":"operation_failed", "message":message}),
                    )
                },
            )?;
            let output = match key.as_deref() {
                Some(key) => match setting_at_path(&settings, key) {
                    Some(value) => {
                        let mut output = Map::new();
                        output.insert(key.to_owned(), value.clone());
                        Value::Object(output)
                    }
                    None => {
                        return report_error(
                            args,
                            2,
                            json!({"error":"unknown_setting", "key":key}),
                        );
                    }
                },
                None => settings.clone(),
            };
            write_output(&output, key.as_deref(), command.json, command.quiet);
        }
        ConfigAction::SetCloudApiKeyFromStdin => {
            if let Err(error) = store_cloud_api_key_from_stdin(stdin, provider, stdin_is_terminal) {
                return match error {
                    CloudApiKeyInputError::Invalid => {
                        report_error(args, 2, api_key_invalid_usage_error())
                    }
                    CloudApiKeyInputError::Interactive => {
                        report_error(args, 2, api_key_interactive_input_error())
                    }
                    CloudApiKeyInputError::Store => report_error(args, 1, api_key_store_error()),
                };
            }
            if let Some(output) = api_key_set_success_output(command.json, command.quiet) {
                println!("{output}");
            }
        }
        ConfigAction::SetCloudApiKeyArgumentRejected => {
            return report_error(args, 2, api_key_stdin_required_error());
        }
        ConfigAction::Set { key, raw_value } => {
            if key.to_ascii_lowercase().contains("apikey") {
                return report_error(
                    args,
                    2,
                    json!({
                        "error": "invalid_usage",
                        "message": "API 密钥只能通过 `config set cloud.apiKey --stdin` 提供；未修改配置。"
                    }),
                );
            }
            let value = parse_setting_value(&raw_value);
            if let Err(message) = update_config_setting(None, None, &key, value.clone()) {
                let error = if message.contains("apiKey") {
                    json!({
                        "error": "invalid_usage",
                        "message": "API 密钥只能通过 `config set cloud.apiKey --stdin` 提供；未修改配置。"
                    })
                } else {
                    json!({"error":"invalid_usage", "message":message})
                };
                return report_error(args, 2, error);
            }
            provider
                .update_setting(&key, value.clone())
                .map_err(|message| {
                    reported_error(
                        args,
                        1,
                        json!({"error":"operation_failed", "message":message}),
                    )
                })?;
            if command.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "success": true,
                        "key": key,
                        "value": value
                    }))
                    .unwrap_or_else(|_| "{}".to_owned())
                );
            } else if !command.quiet {
                println!("  Set {key} = {}", display_set_value(&value));
            }
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<ConfigCommand, String> {
    let mut json_output = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut stdin_input = false;
    let mut positional = Vec::new();
    for argument in args {
        match argument.as_str() {
            "--json" => json_output = true,
            "--quiet" | "-q" => quiet = true,
            "--stdin" => stdin_input = true,
            "--verbose" | "--include-cache-resets" | "--include-maintenance" => {}
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            value if value.starts_with('-') => {
                return Err(format!("不支持的 config 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    if stdin_input
        && !help
        && !version
        && !matches!(positional.as_slice(), ["set", key] if is_cloud_api_key_setting(key))
    {
        return Err("--stdin 仅用于 config set cloud.apiKey。".to_owned());
    }
    let action = if help {
        ConfigAction::Help
    } else if version {
        ConfigAction::Version
    } else {
        match positional.as_slice() {
            ["set", key] if stdin_input && is_cloud_api_key_setting(key) => {
                ConfigAction::SetCloudApiKeyFromStdin
            }
            ["set", key, values @ ..]
                if !key.is_empty() && !values.is_empty() && is_cloud_api_key_key(key) =>
            {
                ConfigAction::SetCloudApiKeyArgumentRejected
            }
            ["get"] => ConfigAction::Get(None),
            ["get", ""] => ConfigAction::Get(None),
            ["get", key] if !key.is_empty() => ConfigAction::Get(Some((*key).to_owned())),
            ["set", key, values @ ..] if !key.is_empty() && !values.is_empty() => {
                if stdin_input {
                    return Err("--stdin 仅用于设置 cloud.apiKey，且不能同时提供值。".to_owned());
                }
                let raw_value = values.join(" ");
                if raw_value.is_empty() {
                    return Err("用法：kudu --cli config set <key> <value>".to_owned());
                }
                ConfigAction::Set {
                    key: (*key).to_owned(),
                    raw_value,
                }
            }
            ["set", key] if stdin_input && is_cloud_api_key_key(key) => {
                return Err("--stdin 仅适用于精确设置 cloud.apiKey。".to_owned());
            }
            ["set", ..] => {
                return Err("用法：kudu --cli config set <key> <value>".to_owned());
            }
            _ if stdin_input => {
                return Err("--stdin 仅用于 config set cloud.apiKey。".to_owned());
            }
            _ => return Err(
                "用法：kudu --cli config <get [key]|set <key> <value>|set cloud.apiKey --stdin>"
                    .to_owned(),
            ),
        }
    };
    Ok(ConfigCommand {
        action,
        json: json_output,
        quiet,
    })
}

fn parse_setting_value(raw_value: &str) -> Value {
    if let Ok(value) = serde_json::from_str(raw_value) {
        return value;
    }
    if raw_value == "true" {
        return Value::Bool(true);
    }
    if raw_value == "false" {
        return Value::Bool(false);
    }
    if !raw_value.is_empty()
        && raw_value
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        if let Ok(value) = raw_value.parse::<u64>() {
            return json!(value);
        }
    }
    Value::String(raw_value.to_owned())
}

fn is_cloud_api_key_setting(key: &str) -> bool {
    key.eq_ignore_ascii_case(CLOUD_API_KEY_SETTING)
}

fn is_cloud_api_key_key(key: &str) -> bool {
    key.to_ascii_lowercase().contains("apikey")
}

enum CloudApiKeyInputError {
    Invalid,
    Interactive,
    Store,
}

fn store_cloud_api_key_from_stdin(
    stdin: &mut dyn Read,
    provider: &dyn KuduSettingsProvider,
    stdin_is_terminal: bool,
) -> Result<(), CloudApiKeyInputError> {
    if stdin_is_terminal {
        return Err(CloudApiKeyInputError::Interactive);
    }
    let mut input = SensitiveBytes(Vec::with_capacity(
        MAX_CLOUD_API_KEY_STDIN_BYTES as usize + 1,
    ));
    stdin
        .take(MAX_CLOUD_API_KEY_STDIN_BYTES + 1)
        .read_to_end(&mut input.0)
        .map_err(|_| CloudApiKeyInputError::Invalid)?;
    if input.0.len() as u64 > MAX_CLOUD_API_KEY_STDIN_BYTES {
        return Err(CloudApiKeyInputError::Invalid);
    }
    let input = std::str::from_utf8(&input.0).map_err(|_| CloudApiKeyInputError::Invalid)?;
    let key = input
        .strip_suffix("\r\n")
        .or_else(|| input.strip_suffix('\n'))
        .or_else(|| input.strip_suffix('\r'))
        .unwrap_or(input);
    if key
        .chars()
        .any(|character| character == '\r' || character == '\n')
        || validate_cloud_api_key(key).is_err()
    {
        return Err(CloudApiKeyInputError::Invalid);
    }
    provider
        .store_cloud_api_key(key)
        .map_err(|_| CloudApiKeyInputError::Store)
}

fn is_cloud_api_key_set_intent(args: &[String]) -> bool {
    args.iter().any(|argument| argument == "set")
        && args
            .iter()
            .any(|argument| is_cloud_api_key_setting(argument))
}

fn api_key_invalid_usage_error() -> Value {
    json!({
        "error": "invalid_usage",
        "key": CLOUD_API_KEY_SETTING,
        "message": "云端 API 密钥必须是有效的字符串密钥。"
    })
}

fn api_key_stdin_required_error() -> Value {
    json!({
        "error": "invalid_usage",
        "key": CLOUD_API_KEY_SETTING,
        "message": "为避免密钥进入进程命令行，请使用 `config set cloud.apiKey --stdin` 从标准输入提供。"
    })
}

fn api_key_interactive_input_error() -> Value {
    json!({
        "error": "invalid_usage",
        "key": CLOUD_API_KEY_SETTING,
        "message": "标准输入连接到交互式控制台；为避免密钥回显，请改用管道或重定向输入。"
    })
}

fn api_key_store_error() -> Value {
    json!({
        "error": "operation_failed",
        "message": "云端 API 密钥无法安全保存；配置未更新。"
    })
}

fn api_key_set_success_output(json_output: bool, quiet: bool) -> Option<String> {
    if json_output {
        Some(
            serde_json::to_string_pretty(&json!({
                "success": true,
                "key": CLOUD_API_KEY_SETTING,
                "value": "****"
            }))
            .unwrap_or_else(|_| "{}".to_owned()),
        )
    } else if quiet {
        None
    } else {
        Some(format!("  Set {CLOUD_API_KEY_SETTING} = ****"))
    }
}

fn write_output(value: &Value, selected_key: Option<&str>, json_output: bool, quiet: bool) {
    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_owned())
        );
    } else if !quiet {
        match selected_key {
            Some(key) => println!(
                "  {key}: {}",
                display_value(value.get(key).unwrap_or(value))
            ),
            None => {
                if let Some(settings) = value.as_object() {
                    for (key, setting) in settings {
                        println!("  {key}: {}", display_value(setting));
                    }
                }
            }
        }
    }
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        _ => serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
    }
}

fn display_set_value(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Array(items) => items
            .iter()
            .map(display_array_item)
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
        Value::Null => "null".to_owned(),
        _ => serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
    }
}

fn display_array_item(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Array(items) => items
            .iter()
            .map(display_array_item)
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
        _ => display_set_value(value),
    }
}

fn report_error<T>(args: &[String], code: u8, error: Value) -> Result<T, (u8, String)> {
    Err(reported_error(args, code, error))
}

fn reported_error(args: &[String], code: u8, error: Value) -> (u8, String) {
    if args.iter().any(|argument| argument == "--json") {
        println!(
            "{}",
            serde_json::to_string(&error).unwrap_or_else(|_| "{}".to_owned())
        );
        (code, String::new())
    } else {
        if error.get("error").and_then(Value::as_str) == Some("unknown_setting") {
            return (
                code,
                format!(
                    "Unknown setting: {}",
                    error.get("key").and_then(Value::as_str).unwrap_or_default()
                ),
            );
        }
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.get("key").and_then(Value::as_str))
            .unwrap_or("Kudu config 命令失败。");
        (code, message.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        api_key_interactive_input_error, api_key_invalid_usage_error, api_key_set_success_output,
        api_key_stdin_required_error, api_key_store_error, display_set_value, display_value,
        parse_command, parse_setting_value, run_with_provider, run_with_provider_and_stdin,
        ConfigAction, CLOUD_API_KEY_SETTING,
    };
    use app_core::kudu_cloud::validate_cloud_api_key;
    use app_core::kudu_config::KuduSettingsProvider;
    use serde_json::json;
    use std::io::Cursor;
    use std::sync::Mutex;

    fn run_api_key_stdin(
        provider: &dyn KuduSettingsProvider,
        input: &[u8],
    ) -> Result<(), (u8, String)> {
        let args = [
            "set".to_owned(),
            CLOUD_API_KEY_SETTING.to_owned(),
            "--stdin".to_owned(),
        ];
        run_with_provider_and_stdin(&args, provider, &mut Cursor::new(input), false)
    }

    #[derive(Default)]
    struct FakeSettingsProvider {
        config: Mutex<Option<serde_json::Value>>,
        read_count: Mutex<usize>,
        write_count: Mutex<usize>,
        store_count: Mutex<usize>,
        encrypted_api_key: Mutex<Option<String>>,
        stored_key_matches_expected: Mutex<bool>,
        return_api_key_as_store_error: bool,
        network_call_count: Mutex<usize>,
        locale: Option<String>,
    }

    impl KuduSettingsProvider for FakeSettingsProvider {
        fn system_locale(&self) -> Option<String> {
            self.locale.clone()
        }

        fn read_config(&self) -> Result<Option<serde_json::Value>, String> {
            *self.read_count.lock().unwrap() += 1;
            Ok(self.config.lock().unwrap().clone())
        }

        fn write_config(&self, config: &serde_json::Value) -> Result<(), String> {
            *self.write_count.lock().unwrap() += 1;
            *self.config.lock().unwrap() = Some(config.clone());
            Ok(())
        }

        fn store_cloud_api_key(&self, api_key: &str) -> Result<(), String> {
            validate_cloud_api_key(api_key)?;
            *self.store_count.lock().unwrap() += 1;
            *self.stored_key_matches_expected.lock().unwrap() = api_key == "synthetic-test-key";
            if self.return_api_key_as_store_error {
                return Err(api_key.to_owned());
            }
            *self.encrypted_api_key.lock().unwrap() =
                Some("v1:enc:synthetic-ciphertext".to_owned());
            Ok(())
        }
    }

    #[test]
    fn parses_config_get_and_global_flags() {
        assert_eq!(
            parse_command(&[
                "--json".to_owned(),
                "get".to_owned(),
                "cloud.apiKey".to_owned()
            ])
            .unwrap(),
            super::ConfigCommand {
                action: ConfigAction::Get(Some("cloud.apiKey".to_owned())),
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&["--quiet".to_owned(), "get".to_owned()])
                .unwrap()
                .action,
            ConfigAction::Get(None)
        );
        assert_eq!(
            parse_command(&["get".to_owned(), String::new()])
                .unwrap()
                .action,
            ConfigAction::Get(None)
        );
        assert!(
            parse_command(&["get".to_owned(), "theme".to_owned(), "extra".to_owned()]).is_err()
        );
    }

    #[test]
    fn parses_setting_updates_and_guards_cloud_secrets() {
        assert_eq!(
            parse_command(&[
                "set".to_owned(),
                "cloud.apiKey".to_owned(),
                "--stdin".to_owned(),
            ])
            .unwrap()
            .action,
            ConfigAction::SetCloudApiKeyFromStdin
        );
        assert_eq!(
            parse_command(&[
                "set".to_owned(),
                "cloud.apiKey".to_owned(),
                "synthetic-secret-value".to_owned(),
            ])
            .unwrap()
            .action,
            ConfigAction::SetCloudApiKeyArgumentRejected
        );
        assert!(parse_command(&["set".to_owned(), "theme".to_owned()]).is_err());
        assert_eq!(parse_setting_value("false"), json!(false));
        assert_eq!(parse_setting_value("123"), json!(123));
        assert_eq!(parse_setting_value("dark mode"), json!("dark mode"));
    }

    #[test]
    fn setting_command_updates_regular_settings_without_changing_behavior() {
        let provider = FakeSettingsProvider {
            locale: Some("fr-FR".to_owned()),
            ..FakeSettingsProvider::default()
        };
        run_with_provider(
            &[
                "set".to_owned(),
                "cleaner.secureDelete".to_owned(),
                "true".to_owned(),
            ],
            &provider,
        )
        .unwrap();
        assert_eq!(
            provider.config.lock().unwrap().as_ref().unwrap()["settings"]["language"],
            "fr"
        );
        assert_eq!(
            provider.config.lock().unwrap().as_ref().unwrap()["settings"]["cleaner"]
                ["secureDelete"],
            true
        );
        assert_eq!(*provider.read_count.lock().unwrap(), 1);
        assert_eq!(*provider.write_count.lock().unwrap(), 1);
    }

    #[test]
    fn cloud_api_key_set_uses_only_the_encrypted_store_and_redacts_success_output() {
        let provider = FakeSettingsProvider::default();
        run_api_key_stdin(&provider, b"synthetic-test-key\r\n").unwrap();

        assert_eq!(*provider.store_count.lock().unwrap(), 1);
        assert_eq!(
            provider.encrypted_api_key.lock().unwrap().as_deref(),
            Some("v1:enc:synthetic-ciphertext")
        );
        assert!(*provider.stored_key_matches_expected.lock().unwrap());
        assert_eq!(*provider.read_count.lock().unwrap(), 0);
        assert_eq!(*provider.write_count.lock().unwrap(), 0);
        assert_eq!(*provider.network_call_count.lock().unwrap(), 0);
        assert!(provider.config.lock().unwrap().is_none());

        let text = api_key_set_success_output(false, false).unwrap();
        let json = api_key_set_success_output(true, false).unwrap();
        assert_eq!(text, "  Set cloud.apiKey = ****");
        assert!(json.contains("\"value\": \"****\""));
        assert!(!text.contains("synthetic-test-key"));
        assert!(!json.contains("synthetic-test-key"));
        assert_eq!(api_key_set_success_output(false, true), None);
        assert!(api_key_set_success_output(true, true).is_some());
    }

    #[test]
    fn cloud_api_key_set_validates_before_secure_storage_and_redacts_errors() {
        let provider = FakeSettingsProvider::default();
        let result = run_api_key_stdin(&provider, b"short\n");
        let (code, error_text) = result.unwrap_err();
        assert_eq!(code, 2);
        assert!(!error_text.contains("short"));
        assert_eq!(*provider.store_count.lock().unwrap(), 0);
        assert_eq!(*provider.read_count.lock().unwrap(), 0);
        assert_eq!(*provider.write_count.lock().unwrap(), 0);
        assert_eq!(*provider.network_call_count.lock().unwrap(), 0);
        assert!(provider.encrypted_api_key.lock().unwrap().is_none());

        let result = run_api_key_stdin(&provider, b"123456789\n");
        assert_eq!(result.unwrap_err().0, 2);
        assert_eq!(*provider.store_count.lock().unwrap(), 0);

        let provider = FakeSettingsProvider {
            return_api_key_as_store_error: true,
            ..FakeSettingsProvider::default()
        };
        let result = run_api_key_stdin(&provider, b"synthetic-test-key\n");
        let (code, error_text) = result.unwrap_err();
        assert_eq!(code, 1);
        assert!(!error_text.contains("synthetic-test-key"));
        assert!(!serde_json::to_string(&api_key_store_error())
            .unwrap()
            .contains("synthetic-test-key"));
        assert_eq!(*provider.store_count.lock().unwrap(), 1);
        assert_eq!(*provider.network_call_count.lock().unwrap(), 0);
        assert!(provider.encrypted_api_key.lock().unwrap().is_none());
    }

    #[test]
    fn malformed_api_key_arguments_do_not_echo_the_secret() {
        let provider = FakeSettingsProvider::default();
        let result = run_with_provider(
            &[
                "set".to_owned(),
                CLOUD_API_KEY_SETTING.to_owned(),
                "--synthetic-secret-value".to_owned(),
            ],
            &provider,
        );
        let (code, error_text) = result.unwrap_err();
        assert_eq!(code, 2);
        assert!(!error_text.contains("synthetic-secret-value"));
        assert!(error_text.contains("--stdin"));
        assert_eq!(*provider.store_count.lock().unwrap(), 0);
        assert_eq!(*provider.network_call_count.lock().unwrap(), 0);
        let json_error = serde_json::to_string(&api_key_invalid_usage_error()).unwrap();
        assert!(!json_error.contains("synthetic-secret-value"));
    }

    #[test]
    fn cloud_api_key_stdin_rejects_extra_lines_and_oversized_input() {
        let provider = FakeSettingsProvider::default();
        let multiline = run_api_key_stdin(&provider, b"synthetic-test-key\nsecond-line\n");
        assert_eq!(multiline.unwrap_err().0, 2);
        let oversized = vec![b'a'; super::MAX_CLOUD_API_KEY_STDIN_BYTES as usize + 1];
        let result = run_api_key_stdin(&provider, &oversized);
        assert_eq!(result.unwrap_err().0, 2);
        assert_eq!(*provider.store_count.lock().unwrap(), 0);
    }

    #[test]
    fn cloud_api_key_stdin_rejects_interactive_console_input() {
        let provider = FakeSettingsProvider::default();
        let args = [
            "set".to_owned(),
            CLOUD_API_KEY_SETTING.to_owned(),
            "--stdin".to_owned(),
        ];
        let result = run_with_provider_and_stdin(
            &args,
            &provider,
            &mut Cursor::new(b"synthetic-test-key"),
            true,
        );
        let (code, error_text) = result.unwrap_err();
        assert_eq!(code, 2);
        assert!(error_text.contains("管道或重定向"));
        assert!(!error_text.contains("synthetic-test-key"));
        assert_eq!(*provider.store_count.lock().unwrap(), 0);
        let json_error = serde_json::to_string(&api_key_interactive_input_error()).unwrap();
        assert!(!json_error.contains("synthetic-test-key"));
    }

    #[test]
    fn cloud_api_key_set_errors_never_include_input() {
        let stdin_error = serde_json::to_string(&api_key_stdin_required_error()).unwrap();
        assert!(!stdin_error.contains("synthetic-test-key"));
        let invalid_error = serde_json::to_string(&api_key_invalid_usage_error()).unwrap();
        assert!(!invalid_error.contains("synthetic-test-key"));
        let store_error = serde_json::to_string(&api_key_store_error()).unwrap();
        assert!(!store_error.contains("synthetic-test-key"));
    }

    #[test]
    fn formats_nested_settings_and_scalars_for_text_output() {
        assert_eq!(display_value(&json!("system")), "system");
        assert_eq!(display_value(&json!(["one", "two"])), "[\"one\",\"two\"]");
        assert_eq!(
            display_value(&json!({"enabled":true})),
            "{\"enabled\":true}"
        );
        assert_eq!(
            display_set_value(&json!(["winget", "choco"])),
            "winget,choco"
        );
        assert_eq!(
            display_set_value(&json!({"enabled":true})),
            "[object Object]"
        );
    }
}
