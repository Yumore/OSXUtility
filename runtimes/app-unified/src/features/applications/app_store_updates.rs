#[cfg(target_os = "macos")]
use crate::applications::InstalledApp;
#[cfg(target_os = "macos")]
use crate::platform;
#[cfg(target_os = "macos")]
use crate::user_preferences::AppStoreRegion;
#[cfg(target_os = "macos")]
use serde_json::Value;
#[cfg(target_os = "macos")]
use std::process::Command;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
#[cfg(target_os = "macos")]
use std::sync::{Arc, Mutex};

#[cfg(target_os = "macos")]
const MAX_CANDIDATES: usize = 500;
#[cfg(target_os = "macos")]
const MAX_CONCURRENT_CHECKS: usize = 6;
#[cfg(target_os = "macos")]
const MAX_RESPONSE_BYTES: usize = 4_000_000;
#[cfg(target_os = "macos")]
const MAX_DISPLAY_ERRORS: usize = 20;

#[cfg(target_os = "macos")]
#[derive(Clone)]
pub(crate) struct AppStoreUpdate {
    pub(crate) app: InstalledApp,
    pub(crate) latest_version: String,
    pub(crate) track_id: Option<u64>,
    pub(crate) store_url: Option<String>,
}

#[cfg(target_os = "macos")]
#[derive(Clone, Default)]
pub(crate) struct AppStoreCheckReport {
    pub(crate) checked: usize,
    pub(crate) current: usize,
    pub(crate) failed: usize,
    pub(crate) skipped: usize,
    pub(crate) errors: Vec<String>,
    pub(crate) updates: Vec<AppStoreUpdate>,
}

#[cfg(target_os = "macos")]
enum CheckOutcome {
    Update(AppStoreUpdate),
    Current,
    Failed(String),
}

#[cfg(target_os = "macos")]
pub(crate) fn check(applications: &[InstalledApp], region: AppStoreRegion) -> AppStoreCheckReport {
    let candidates = applications
        .iter()
        .filter(|app| app.has_app_store_receipt)
        .cloned()
        .collect::<Vec<_>>();
    let skipped = candidates.len().saturating_sub(MAX_CANDIDATES);
    let candidates = Arc::new(
        candidates
            .into_iter()
            .take(MAX_CANDIDATES)
            .collect::<Vec<_>>(),
    );
    let next = AtomicUsize::new(0);
    let current = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let updates = Mutex::new(Vec::new());
    let errors = Mutex::new(Vec::new());
    let worker_count = MAX_CONCURRENT_CHECKS.min(candidates.len());

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let candidates = Arc::clone(&candidates);
            let next = &next;
            let current = &current;
            let failed = &failed;
            let updates = &updates;
            let errors = &errors;
            scope.spawn(move || loop {
                let index = next.fetch_add(1, AtomicOrdering::Relaxed);
                let Some(application) = candidates.get(index) else {
                    break;
                };
                match check_one(application, region) {
                    CheckOutcome::Update(update) => {
                        if let Ok(mut updates) = updates.lock() {
                            updates.push(update);
                        }
                    }
                    CheckOutcome::Current => {
                        current.fetch_add(1, AtomicOrdering::Relaxed);
                    }
                    CheckOutcome::Failed(error) => {
                        failed.fetch_add(1, AtomicOrdering::Relaxed);
                        if let Ok(mut errors) = errors.lock() {
                            if errors.len() < MAX_DISPLAY_ERRORS {
                                errors.push(error);
                            }
                        }
                    }
                }
            });
        }
    });

    let mut updates = updates.into_inner().unwrap_or_default();
    updates.sort_by(|left, right| {
        left.app
            .name
            .to_lowercase()
            .cmp(&right.app.name.to_lowercase())
    });
    AppStoreCheckReport {
        checked: candidates.len(),
        current: current.load(AtomicOrdering::Relaxed),
        failed: failed.load(AtomicOrdering::Relaxed),
        skipped,
        errors: errors.into_inner().unwrap_or_default(),
        updates,
    }
}

#[cfg(target_os = "macos")]
fn check_one(application: &InstalledApp, region: AppStoreRegion) -> CheckOutcome {
    let Some(bundle_identifier) = application.bundle_identifier.as_deref() else {
        return CheckOutcome::Failed(format!(
            "{}: App Store receipt has no bundle identifier.",
            application.name
        ));
    };
    let installed_version = application.version.as_str();
    if installed_version.is_empty() {
        return CheckOutcome::Failed(format!(
            "{}: application has no version to compare.",
            application.name
        ));
    }
    let Some(curl) = platform::curl_executable() else {
        return CheckOutcome::Failed("curl is unavailable on this system.".to_owned());
    };
    let output = Command::new(curl)
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "3",
            "--connect-timeout",
            "5",
            "--max-time",
            "20",
            "--max-filesize",
            "4000000",
            "--get",
            "--data-urlencode",
            &format!("bundleId={bundle_identifier}"),
            "--data-urlencode",
            &format!("country={}", region.code()),
            "https://itunes.apple.com/lookup",
        ])
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            return CheckOutcome::Failed(format!(
                "{}: could not query App Store: {error}",
                application.name
            ));
        }
    };
    if output.stdout.len() > MAX_RESPONSE_BYTES || output.stderr.len() > MAX_RESPONSE_BYTES {
        return CheckOutcome::Failed(format!(
            "{}: App Store response exceeded 4 MB.",
            application.name
        ));
    }
    if !output.status.success() {
        return CheckOutcome::Failed(format!(
            "{}: App Store lookup failed: {}",
            application.name,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let payload: Value = match serde_json::from_slice(&output.stdout) {
        Ok(payload) => payload,
        Err(error) => {
            return CheckOutcome::Failed(format!(
                "{}: could not parse App Store response: {error}",
                application.name
            ));
        }
    };
    let Some(record) = payload
        .get("results")
        .and_then(Value::as_array)
        .and_then(|records| {
            records.iter().find(|record| {
                record
                    .get("bundleId")
                    .and_then(Value::as_str)
                    .is_some_and(|value| value.eq_ignore_ascii_case(bundle_identifier))
            })
        })
    else {
        return CheckOutcome::Failed(format!(
            "{}: App Store returned no matching application record.",
            application.name
        ));
    };
    let Some(latest_version) = record.get("version").and_then(Value::as_str) else {
        return CheckOutcome::Failed(format!(
            "{}: App Store returned no version.",
            application.name
        ));
    };
    let Some(order) = crate::sparkle_updates::compare_versions(latest_version, installed_version)
    else {
        return CheckOutcome::Failed(format!(
            "{}: App Store returned a version that cannot be compared safely.",
            application.name
        ));
    };
    if order != std::cmp::Ordering::Greater {
        return CheckOutcome::Current;
    }
    let track_id = record
        .get("trackId")
        .and_then(Value::as_u64)
        .filter(|id| *id > 0);
    let store_url = record
        .get("trackViewUrl")
        .and_then(Value::as_str)
        .and_then(https_url);
    CheckOutcome::Update(AppStoreUpdate {
        app: application.clone(),
        latest_version: latest_version.to_owned(),
        track_id,
        store_url,
    })
}

#[cfg(target_os = "macos")]
fn https_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    (url.scheme() == "https"
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}
