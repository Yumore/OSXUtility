use crate::applications::{self, InstalledApp};
use crate::homebrew;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

const CASK_CATALOG_TIMEOUT: Duration = Duration::from_secs(30);
const OUTDATED_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_CASK_CATALOG_BYTES: usize = 32 * 1024 * 1024;
const MAX_OUTDATED_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct CaskApplicationUpdate {
    pub(super) app: InstalledApp,
    pub(super) token: String,
    pub(super) installed_version: String,
    pub(super) latest_version: String,
    pub(super) homepage: Option<String>,
}

#[derive(Clone, Default)]
pub(super) struct CaskUpdateReport {
    pub(super) checked: usize,
    pub(super) current: usize,
    pub(super) failed: usize,
    pub(super) errors: Vec<String>,
    pub(super) updates: Vec<CaskApplicationUpdate>,
}

struct CaskInfo {
    token: String,
    homepage: Option<String>,
    app_filenames: BTreeSet<String>,
    bundle_identifiers: BTreeSet<String>,
}

pub(super) fn check(apps: &[InstalledApp]) -> CaskUpdateReport {
    if apps.is_empty() {
        return CaskUpdateReport::default();
    }
    let executable = match homebrew::resolve_executable() {
        Ok(executable) => executable,
        Err(error) => {
            return failed_report(error);
        }
    };
    let outdated = match read_outdated_casks(&executable) {
        Ok(outdated) => outdated,
        Err(error) => return failed_report(error),
    };
    let casks = match read_installed_casks(&executable) {
        Ok(casks) => casks,
        Err(error) => return failed_report(error),
    };

    let mut report = CaskUpdateReport::default();
    for app in apps {
        if app.has_app_store_receipt || app.port_name.is_some() {
            continue;
        }
        let Some(cask) = match_cask(app, &casks) else {
            continue;
        };
        report.checked += 1;
        if let Some(latest_version) = outdated.get(&cask.token) {
            report.updates.push(CaskApplicationUpdate {
                app: app.clone(),
                token: cask.token.clone(),
                installed_version: app.version.clone(),
                latest_version: latest_version.clone(),
                homepage: cask.homepage.clone(),
            });
        } else {
            report.current += 1;
        }
    }
    report
        .updates
        .sort_by(|left, right| left.app.name.cmp(&right.app.name));
    report
}

fn failed_report(error: String) -> CaskUpdateReport {
    CaskUpdateReport {
        failed: 1,
        errors: vec![error],
        ..CaskUpdateReport::default()
    }
}

fn read_outdated_casks(executable: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut command = homebrew::brew_command(executable);
    command.args(["outdated", "--cask", "--greedy", "--json=v2"]);
    let output =
        applications::run_bounded_command(&mut command, OUTDATED_TIMEOUT, MAX_OUTDATED_BYTES)?;
    if !output.status.success() || output.truncated {
        return Err(format!(
            "Homebrew could not return a bounded Cask update list: {}",
            diagnostic(&output.stderr)
        ));
    }
    let payload: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Homebrew returned invalid Cask update JSON: {error}"))?;
    let casks = payload
        .get("casks")
        .and_then(Value::as_array)
        .ok_or_else(|| "Homebrew update JSON did not contain a Cask list.".to_owned())?;
    if casks.len() > 500 {
        return Err("Homebrew returned more than 500 outdated Casks.".to_owned());
    }
    let mut updates = BTreeMap::new();
    for item in casks {
        let Some(token) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(version) = item.get("current_version").and_then(Value::as_str) else {
            continue;
        };
        if valid_cask_token(token) && !version.trim().is_empty() {
            updates.insert(token.to_owned(), version.to_owned());
        }
    }
    Ok(updates)
}

fn read_installed_casks(executable: &Path) -> Result<Vec<CaskInfo>, String> {
    let mut command = homebrew::brew_command(executable);
    command.args(["info", "--cask", "--json=v2", "--installed"]);
    let output = applications::run_bounded_command(
        &mut command,
        CASK_CATALOG_TIMEOUT,
        MAX_CASK_CATALOG_BYTES,
    )?;
    if !output.status.success() || output.truncated {
        return Err(format!(
            "Homebrew could not return a bounded installed-package catalog: {}",
            diagnostic(&output.stderr)
        ));
    }
    let payload: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Homebrew returned invalid installed-package JSON: {error}"))?;
    let casks = payload
        .get("casks")
        .and_then(Value::as_array)
        .ok_or_else(|| "Homebrew installed-package JSON did not contain a Cask list.".to_owned())?;
    if casks.len() > 2_000 {
        return Err("Homebrew returned more than 2,000 installed Casks.".to_owned());
    }
    Ok(casks.iter().filter_map(parse_cask_info).collect())
}

fn parse_cask_info(item: &Value) -> Option<CaskInfo> {
    let token = item.get("token").and_then(Value::as_str)?;
    if !valid_cask_token(token) {
        return None;
    }
    let mut app_filenames = BTreeSet::new();
    let mut bundle_identifiers = BTreeSet::new();
    if let Some(artifacts) = item.get("artifacts").and_then(Value::as_array) {
        for artifact in artifacts {
            if let Some(app_artifact) = artifact.get("app") {
                for path in values_as_strings(app_artifact) {
                    if let Some(filename) = path.rsplit('/').next() {
                        if filename.to_ascii_lowercase().ends_with(".app") {
                            app_filenames.insert(filename.to_ascii_lowercase());
                        }
                    }
                }
            }
            for key in ["uninstall", "zap"] {
                let Some(actions) = artifact.get(key).and_then(Value::as_array) else {
                    continue;
                };
                for action in actions {
                    for item_key in ["quit", "trash"] {
                        if let Some(value) = action.get(item_key) {
                            for path in values_as_strings(value) {
                                if let Some(identifier) = normalized_identifier(&path) {
                                    bundle_identifiers.insert(identifier);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if app_filenames.is_empty() {
        return None;
    }
    Some(CaskInfo {
        token: token.to_owned(),
        homepage: item
            .get("homepage")
            .and_then(Value::as_str)
            .and_then(secure_https_url),
        app_filenames,
        bundle_identifiers,
    })
}

fn values_as_strings(value: &Value) -> Vec<String> {
    match value {
        Value::String(value) => vec![value.clone()],
        Value::Array(values) => values.iter().flat_map(values_as_strings).collect(),
        Value::Object(values) => values.values().flat_map(values_as_strings).collect(),
        _ => Vec::new(),
    }
}

fn normalized_identifier(value: &str) -> Option<String> {
    let leaf = value.rsplit('/').next()?.trim();
    let leaf = leaf.strip_suffix(".plist").unwrap_or(leaf);
    (!leaf.is_empty()).then(|| leaf.to_ascii_lowercase())
}

fn match_cask<'a>(app: &InstalledApp, casks: &'a [CaskInfo]) -> Option<&'a CaskInfo> {
    let bundle_identifier = app
        .bundle_identifier
        .as_deref()
        .map(str::to_ascii_lowercase);
    let app_filename = Path::new(&app.location)
        .file_name()
        .map(|filename| filename.to_string_lossy().to_ascii_lowercase());
    let mut scored = casks
        .iter()
        .filter_map(|cask| {
            let score = if bundle_identifier
                .as_ref()
                .is_some_and(|identifier| cask.bundle_identifiers.contains(identifier))
            {
                2
            } else if app_filename
                .as_ref()
                .is_some_and(|filename| cask.app_filenames.contains(filename))
            {
                1
            } else {
                0
            };
            (score > 0).then_some((cask, score))
        })
        .collect::<Vec<_>>();
    scored.sort_by(|left, right| right.1.cmp(&left.1));
    let (first, score) = *scored.first()?;
    (scored.get(1).is_none_or(|candidate| candidate.1 != score)).then_some(first)
}

fn valid_cask_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 255
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
}

fn secure_https_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value.trim()).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

fn diagnostic(bytes: &[u8]) -> String {
    let message = String::from_utf8_lossy(&bytes[..bytes.len().min(2_048)])
        .trim()
        .to_owned();
    if message.is_empty() {
        "no diagnostic was provided".to_owned()
    } else {
        message
    }
}
