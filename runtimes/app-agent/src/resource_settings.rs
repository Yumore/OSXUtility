use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static SETTINGS_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn save_global_resource_dirs(
    skill_dirs: &[String],
    prompt_dirs: &[String],
) -> Result<(), String> {
    update_global_settings(|object| {
        set_string_list(object, "skillDirs", "skills", skill_dirs);
        set_string_list(object, "promptDirs", "prompts", prompt_dirs);
        Ok(())
    })
}

/// Persist the harness retry policy, which the pinned upstream `save_settings`
/// currently parses but does not serialize.
pub fn save_global_retry_settings(
    enabled: bool,
    max_retries: u32,
    base_delay_ms: u64,
    max_agent_delay_ms: u64,
) -> Result<(), String> {
    update_global_settings(|object| {
        let retry = object
            .entry("retry".to_owned())
            .or_insert_with(|| serde_json::Value::Object(Default::default()))
            .as_object_mut()
            .ok_or_else(|| "retry setting must be a JSON object".to_owned())?;
        retry.insert("enabled".to_owned(), serde_json::Value::Bool(enabled));
        retry.insert(
            "maxRetries".to_owned(),
            serde_json::Value::Number(max_retries.into()),
        );
        retry.insert(
            "baseDelayMs".to_owned(),
            serde_json::Value::Number(base_delay_ms.into()),
        );
        retry.insert(
            "maxAgentDelayMs".to_owned(),
            serde_json::Value::Number(max_agent_delay_ms.into()),
        );
        Ok(())
    })
}

/// Persist harness automatic compaction settings without replacing unrelated
/// pi-rust settings fields.
pub fn save_global_compaction_settings(
    enabled: bool,
    reserve_tokens: i64,
    keep_recent_tokens: i64,
) -> Result<(), String> {
    update_global_settings(|object| {
        let compaction = object
            .entry("compaction".to_owned())
            .or_insert_with(|| serde_json::Value::Object(Default::default()))
            .as_object_mut()
            .ok_or_else(|| "compaction setting must be a JSON object".to_owned())?;
        compaction.insert("enabled".to_owned(), serde_json::Value::Bool(enabled));
        compaction.insert(
            "reserveTokens".to_owned(),
            serde_json::Value::Number(reserve_tokens.into()),
        );
        compaction.insert(
            "keepRecentTokens".to_owned(),
            serde_json::Value::Number(keep_recent_tokens.into()),
        );
        Ok(())
    })
}

/// Persist optional per-level token budgets without replacing unknown values
/// under `thinkingBudgets`. The pinned upstream settings serializer currently
/// reads this object but does not write it back.
pub fn save_global_thinking_budgets(budgets: rpi_ai::ThinkingBudgets) -> Result<(), String> {
    update_global_settings(|object| {
        let any_configured = [
            budgets.minimal,
            budgets.low,
            budgets.medium,
            budgets.high,
            budgets.xhigh,
            budgets.max,
        ]
        .into_iter()
        .any(|value| value.is_some());
        if !any_configured && !object.contains_key("thinkingBudgets") {
            return Ok(());
        }

        let is_empty = {
            let thinking_budgets = object
                .entry("thinkingBudgets".to_owned())
                .or_insert_with(|| serde_json::Value::Object(Default::default()))
                .as_object_mut()
                .ok_or_else(|| "thinkingBudgets setting must be a JSON object".to_owned())?;
            for (key, value) in [
                ("minimal", budgets.minimal),
                ("low", budgets.low),
                ("medium", budgets.medium),
                ("high", budgets.high),
                ("xhigh", budgets.xhigh),
                ("max", budgets.max),
            ] {
                match value {
                    Some(value) => {
                        thinking_budgets
                            .insert(key.to_owned(), serde_json::Value::Number(value.into()));
                    }
                    None => {
                        thinking_budgets.remove(key);
                    }
                }
            }
            thinking_budgets.is_empty()
        };
        if is_empty {
            object.remove("thinkingBudgets");
        }
        Ok(())
    })
}

fn update_global_settings(
    update: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<(), String>,
) -> Result<(), String> {
    let path = crate::cli::config::settings_path().map_err(|error| error.to_string())?;
    let mut settings = match fs::read_to_string(&path) {
        Ok(text) => parse_settings_value(&text).map_err(|error| {
            format!(
                "cannot parse existing settings file {}: {error}",
                path.display()
            )
        })?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            serde_json::Value::Object(Default::default())
        }
        Err(error) => {
            return Err(format!(
                "cannot read existing settings file {}: {error}",
                path.display()
            ));
        }
    };
    let object = settings
        .as_object_mut()
        .ok_or_else(|| format!("settings file {} is not a JSON object", path.display()))?;
    update(object).map_err(|error| format!("settings file {}: {error}", path.display()))?;
    let text = serde_json::to_vec_pretty(&settings).map_err(|error| error.to_string())?;
    atomic_write(&path, &text)
}

fn set_string_list(
    object: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    alias: &str,
    values: &[String],
) {
    object.remove(alias);
    if values.is_empty() {
        object.remove(key);
    } else {
        object.insert(
            key.to_owned(),
            serde_json::Value::Array(
                values
                    .iter()
                    .cloned()
                    .map(serde_json::Value::String)
                    .collect(),
            ),
        );
    }
}

fn parse_settings_value(text: &str) -> Result<serde_json::Value, serde_json::Error> {
    match serde_json::from_str(text) {
        Ok(value) => Ok(value),
        Err(first) => {
            let stripped = strip_line_comments(text);
            serde_json::from_str(&stripped).map_err(|_| first)
        }
    }
}

fn strip_line_comments(text: &str) -> String {
    text.lines()
        .map(|line| match find_line_comment(line) {
            Some(index) => line[..index].to_owned(),
            None => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn find_line_comment(line: &str) -> Option<usize> {
    let mut in_string = false;
    let mut escaped = false;
    for (index, character) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '/' if !in_string && line.as_bytes().get(index + 1) == Some(&b'/') => {
                return Some(index);
            }
            _ => {}
        }
    }
    None
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let directory = path
        .parent()
        .ok_or_else(|| format!("settings path {} has no parent", path.display()))?;
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("settings.json");
    let mut staging = None;
    for _ in 0..16 {
        let counter = SETTINGS_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temporary_path = directory.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            counter
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temporary_path) {
            Ok(file) => {
                staging = Some((temporary_path, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    let (temporary_path, mut file) =
        staging.ok_or_else(|| "could not allocate a temporary settings file".to_owned())?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(&temporary_path);
        return Err(error.to_string());
    }
    drop(file);
    if let Err(error) = fs::rename(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(error.to_string());
    }
    Ok(())
}
