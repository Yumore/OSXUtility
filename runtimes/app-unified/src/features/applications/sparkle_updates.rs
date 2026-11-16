#[cfg(target_os = "macos")]
use crate::applications::{self, InstalledApp};
#[cfg(target_os = "macos")]
use std::cmp::Ordering;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
#[cfg(target_os = "macos")]
use std::sync::{Arc, Mutex};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
const MAX_CANDIDATES: usize = 100;
#[cfg(target_os = "macos")]
const MAX_CONCURRENT_CHECKS: usize = 6;
#[cfg(target_os = "macos")]
const MAX_CHECK_TIME: Duration = Duration::from_secs(60);
#[cfg(target_os = "macos")]
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
#[cfg(target_os = "macos")]
const MAX_FEED_BYTES: usize = 5_000_000;
#[cfg(target_os = "macos")]
const MAX_APPCAST_ITEMS: usize = 10_000;
#[cfg(target_os = "macos")]
const MAX_APPCAST_FIELD_BYTES: usize = 4_096;
#[cfg(target_os = "macos")]
const MAX_DISPLAY_ERRORS: usize = 20;

#[cfg(target_os = "macos")]
#[derive(Clone)]
pub(super) struct SparkleUpdate {
    pub(super) app: InstalledApp,
    pub(super) name: String,
    pub(super) installed_version: String,
    pub(super) latest_version: String,
    pub(super) archive_build_version: String,
    pub(super) update_url: Option<String>,
    pub(super) download_url: Option<String>,
    pub(super) archive_signature: Option<String>,
    pub(super) archive_length: Option<u64>,
}

#[cfg(target_os = "macos")]
#[derive(Clone)]
pub(super) struct SparkleCheckReport {
    pub(super) checked: usize,
    pub(super) current: usize,
    pub(super) failed: usize,
    pub(super) skipped: usize,
    pub(super) errors: Vec<String>,
    pub(super) updates: Vec<SparkleUpdate>,
}

#[cfg(target_os = "macos")]
enum CheckOutcome {
    Available(SparkleUpdate),
    Current,
    Failed(String),
    Skipped,
}

#[cfg(target_os = "macos")]
struct AppcastItem {
    channel: Option<String>,
    version: Option<String>,
    short_version: Option<String>,
    download_url: Option<String>,
    release_notes_url: Option<String>,
    web_page_url: Option<String>,
    minimum_system_version: Option<String>,
    archive_signature: Option<String>,
    archive_length: Option<u64>,
}

#[cfg(target_os = "macos")]
impl Default for AppcastItem {
    fn default() -> Self {
        Self {
            channel: None,
            version: None,
            short_version: None,
            download_url: None,
            release_notes_url: None,
            web_page_url: None,
            minimum_system_version: None,
            archive_signature: None,
            archive_length: None,
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn check(apps: &[InstalledApp]) -> SparkleCheckReport {
    check_with_channels(apps, None)
}

#[cfg(target_os = "macos")]
pub(super) fn check_with_allowed_channels(
    apps: &[InstalledApp],
    allowed_channels: &[&str],
) -> SparkleCheckReport {
    check_with_channels(apps, Some(allowed_channels))
}

#[cfg(target_os = "macos")]
fn check_with_channels(
    apps: &[InstalledApp],
    allowed_channels: Option<&[&str]>,
) -> SparkleCheckReport {
    let candidates = apps
        .iter()
        .filter(|app| app.sparkle_feed_url.is_some())
        .cloned()
        .collect::<Vec<_>>();
    let skipped_by_limit = candidates.len().saturating_sub(MAX_CANDIDATES);
    let candidates = Arc::new(
        candidates
            .into_iter()
            .take(MAX_CANDIDATES)
            .collect::<Vec<_>>(),
    );
    let mut report = SparkleCheckReport {
        checked: 0,
        current: 0,
        failed: 0,
        skipped: skipped_by_limit,
        errors: Vec::new(),
        updates: Vec::new(),
    };
    if candidates.is_empty() {
        return report;
    }

    let Some(curl) = crate::platform::curl_executable() else {
        report.failed = candidates.len();
        report
            .errors
            .push("curl is unavailable on this system.".to_owned());
        return report;
    };
    let started = Instant::now();
    let system_version = match current_system_version() {
        Ok(version) => version,
        Err(error) => {
            report.failed = candidates.len();
            report.errors.push(error);
            return report;
        }
    };

    let next = Arc::new(AtomicUsize::new(0));
    let report = Arc::new(Mutex::new(report));
    let worker_count = MAX_CONCURRENT_CHECKS.min(candidates.len());
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let candidates = Arc::clone(&candidates);
            let next = Arc::clone(&next);
            let report = Arc::clone(&report);
            let curl = curl.clone();
            let system_version = system_version.clone();
            scope.spawn(move || loop {
                let index = next.fetch_add(1, AtomicOrdering::Relaxed);
                let Some(app) = candidates.get(index) else {
                    break;
                };
                if started.elapsed() >= MAX_CHECK_TIME {
                    record_outcome(&report, CheckOutcome::Skipped);
                    continue;
                }
                let outcome = check_one(
                    app,
                    &curl,
                    &system_version,
                    started,
                    allowed_channels,
                );
                record_outcome(&report, outcome);
            });
        }
    });

    let mut report = match Arc::try_unwrap(report) {
        Ok(report) => report.into_inner().unwrap_or_else(|_| SparkleCheckReport {
            checked: 0,
            current: 0,
            failed: candidates.len(),
            skipped: skipped_by_limit,
            errors: vec!["Sparkle update results could not be collected.".to_owned()],
            updates: Vec::new(),
        }),
        Err(report) => report
            .lock()
            .map(|report| report.clone())
            .unwrap_or_else(|_| SparkleCheckReport {
                checked: 0,
                current: 0,
                failed: candidates.len(),
                skipped: skipped_by_limit,
                errors: vec!["Sparkle update results could not be collected.".to_owned()],
                updates: Vec::new(),
            }),
    };
    report
        .updates
        .sort_by(|left, right| left.name.cmp(&right.name));
    report.errors.sort();
    report
}

#[cfg(target_os = "macos")]
fn record_outcome(report: &Mutex<SparkleCheckReport>, outcome: CheckOutcome) {
    let Ok(mut report) = report.lock() else {
        return;
    };
    match outcome {
        CheckOutcome::Available(update) => {
            report.checked += 1;
            report.updates.push(update);
        }
        CheckOutcome::Current => {
            report.checked += 1;
            report.current += 1;
        }
        CheckOutcome::Failed(error) => {
            report.checked += 1;
            report.failed += 1;
            if report.errors.len() < MAX_DISPLAY_ERRORS {
                report.errors.push(error);
            }
        }
        CheckOutcome::Skipped => report.skipped += 1,
    }
}

#[cfg(target_os = "macos")]
fn check_one(
    app: &InstalledApp,
    curl: &std::path::Path,
    system_version: &str,
    started: Instant,
    allowed_channels: Option<&[&str]>,
) -> CheckOutcome {
    let fail = |message: String| CheckOutcome::Failed(format!("{}: {message}", app.name));
    let Some(installed_version) = app
        .build_version
        .as_deref()
        .filter(|version| !version.is_empty())
        .or_else(|| (!app.version.is_empty()).then_some(app.version.as_str()))
    else {
        return fail("no installed version is available for comparison".to_owned());
    };
    let Some(feed) = app.sparkle_feed_url.as_deref() else {
        return CheckOutcome::Skipped;
    };
    let Ok(feed_url) = url::Url::parse(feed) else {
        return fail("Sparkle feed URL is invalid".to_owned());
    };
    if feed_url.scheme() != "https"
        || feed_url.host_str().is_none()
        || !feed_url.username().is_empty()
        || feed_url.password().is_some()
    {
        return fail("Sparkle feed must be an HTTPS URL without credentials".to_owned());
    }

    let remaining = MAX_CHECK_TIME.saturating_sub(started.elapsed());
    if remaining.is_zero() {
        return CheckOutcome::Skipped;
    }
    let timeout = REQUEST_TIMEOUT.min(remaining);
    let mut command = std::process::Command::new(curl);
    command.args([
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
        &timeout.as_secs().max(1).to_string(),
        "--max-filesize",
        "5000000",
        "--user-agent",
        "OSXUtility",
        "--header",
        "Accept: application/rss+xml, application/xml, text/xml",
        feed_url.as_str(),
    ]);
    let output = match applications::run_bounded_command(&mut command, timeout, MAX_FEED_BYTES) {
        Ok(output) if output.status.success() && !output.truncated => output.stdout,
        Ok(_) => return fail("Sparkle feed request failed or exceeded its size limit".to_owned()),
        Err(error) => return fail(error),
    };
    let items = match parse_appcast(&output) {
        Ok(items) => items,
        Err(error) => return fail(error),
    };
    let compatible = items
        .into_iter()
        .filter(|item| {
            item.channel.as_deref().is_none_or(|channel| {
                allowed_channels.is_none_or(|allowed| {
                    allowed
                        .iter()
                        .any(|candidate| candidate.eq_ignore_ascii_case(channel))
                })
            })
        })
        .filter(|item| {
            item.minimum_system_version
                .as_deref()
                .is_none_or(|minimum| {
                    compare_versions(system_version, minimum)
                        .is_some_and(|order| order != Ordering::Less)
                })
        })
        .filter(|item| item.version.is_some())
        .collect::<Vec<_>>();
    let Some(latest) =
        compatible
            .into_iter()
            .max_by(|left, right| match (&left.version, &right.version) {
                (Some(left), Some(right)) => {
                    compare_versions(left, right).unwrap_or(Ordering::Equal)
                }
                _ => Ordering::Equal,
            })
    else {
        return CheckOutcome::Current;
    };
    let Some(latest_build) = latest.version.as_deref() else {
        return CheckOutcome::Current;
    };
    let Some(order) = compare_versions(latest_build, installed_version) else {
        return fail("Sparkle feed returned a version that cannot be compared safely".to_owned());
    };
    if order != Ordering::Greater {
        return CheckOutcome::Current;
    }
    let update_url = latest
        .web_page_url
        .or(latest.release_notes_url)
        .or(latest.download_url.clone());
    CheckOutcome::Available(SparkleUpdate {
        app: app.clone(),
        name: app.name.clone(),
        installed_version: installed_version.to_owned(),
        latest_version: latest
            .short_version
            .clone()
            .unwrap_or_else(|| latest_build.to_owned()),
        archive_build_version: latest_build.to_owned(),
        update_url,
        download_url: latest.download_url,
        archive_signature: latest.archive_signature,
        archive_length: latest.archive_length,
    })
}

#[cfg(target_os = "macos")]
fn current_system_version() -> Result<String, String> {
    let mut command = std::process::Command::new("/usr/bin/sw_vers");
    command.arg("-productVersion");
    let output = applications::run_bounded_command(&mut command, Duration::from_secs(2), 256)?;
    if !output.status.success() || output.truncated {
        return Err("Could not read the current macOS version.".to_owned());
    }
    let version = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if version.is_empty() || compare_versions(&version, &version).is_none() {
        return Err("macOS returned an invalid version string.".to_owned());
    }
    Ok(version)
}

#[cfg(target_os = "macos")]
fn parse_appcast(bytes: &[u8]) -> Result<Vec<AppcastItem>, String> {
    use quick_xml::events::Event;
    use quick_xml::Reader;

    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);
    let mut buffer = Vec::new();
    let mut current = None;
    let mut active_field: Option<String> = None;
    let mut field_text = String::new();
    let mut deltas_depth = 0usize;
    let mut items = Vec::new();

    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => {
                let name = local_name(element.local_name().as_ref());
                if name == "item" {
                    if items.len() >= MAX_APPCAST_ITEMS {
                        return Err("Sparkle update feed contains too many items.".to_owned());
                    }
                    current = Some(AppcastItem::default());
                } else if name == "deltas" {
                    deltas_depth += 1;
                } else if name == "enclosure" && deltas_depth == 0 {
                    if let Some(item) = current.as_mut() {
                        let decoder = reader.decoder();
                        item.download_url = attribute(&element, "url", decoder)
                            .and_then(|value| secure_https_url(&value));
                        item.version = attribute(&element, "version", decoder);
                        item.short_version = attribute(&element, "shortVersionString", decoder);
                        item.minimum_system_version =
                            attribute(&element, "minimumSystemVersion", decoder);
                        item.archive_signature = attribute(&element, "edSignature", decoder);
                        item.archive_length = attribute(&element, "length", decoder)
                            .map(|value| value.parse::<u64>().unwrap_or(0));
                    }
                } else if current.is_some() && is_text_field(&name) {
                    active_field = Some(name);
                    field_text.clear();
                }
            }
            Ok(Event::Empty(element)) => {
                let name = local_name(element.local_name().as_ref());
                if name == "enclosure" && deltas_depth == 0 {
                    if let Some(item) = current.as_mut() {
                        let decoder = reader.decoder();
                        item.download_url = attribute(&element, "url", decoder)
                            .and_then(|value| secure_https_url(&value));
                        item.version = attribute(&element, "version", decoder);
                        item.short_version = attribute(&element, "shortVersionString", decoder);
                        item.minimum_system_version =
                            attribute(&element, "minimumSystemVersion", decoder);
                        item.archive_signature = attribute(&element, "edSignature", decoder);
                        item.archive_length = attribute(&element, "length", decoder)
                            .map(|value| value.parse::<u64>().unwrap_or(0));
                    }
                }
            }
            Ok(Event::Text(text)) => {
                if active_field.is_some() {
                    let decoded = text.decode().map_err(|error| error.to_string())?;
                    let unescaped =
                        quick_xml::escape::unescape(&decoded).map_err(|error| error.to_string())?;
                    append_field_text(&mut field_text, &unescaped)?;
                }
            }
            Ok(Event::CData(text)) => {
                if active_field.is_some() {
                    let decoded = text.decode().map_err(|error| error.to_string())?;
                    append_field_text(&mut field_text, &decoded)?;
                }
            }
            Ok(Event::End(element)) => {
                let name = local_name(element.local_name().as_ref());
                if name == "deltas" {
                    deltas_depth = deltas_depth.saturating_sub(1);
                } else if name == "item" {
                    if let Some(item) = current.take() {
                        if items.len() >= MAX_APPCAST_ITEMS {
                            return Err("Sparkle update feed contains too many items.".to_owned());
                        }
                        items.push(item);
                    }
                } else if active_field.as_deref() == Some(name.as_str()) {
                    if let Some(item) = current.as_mut() {
                        let value = field_text.trim().to_owned();
                        match name.as_str() {
                            "channel" => item.channel = nonempty(value),
                            "version" => item.version = nonempty(value),
                            "shortVersionString" => item.short_version = nonempty(value),
                            "minimumSystemVersion" => item.minimum_system_version = nonempty(value),
                            "releaseNotesLink" => item.release_notes_url = secure_https_url(&value),
                            "link" => item.web_page_url = secure_https_url(&value),
                            _ => {}
                        }
                    }
                    active_field = None;
                    field_text.clear();
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(format!("Sparkle update feed is invalid XML: {error}")),
        }
        buffer.clear();
    }
    if current.is_some() {
        return Err("Sparkle update feed contains an incomplete item.".to_owned());
    }
    Ok(items)
}

#[cfg(target_os = "macos")]
fn attribute(
    element: &quick_xml::events::BytesStart<'_>,
    expected: &str,
    decoder: quick_xml::encoding::Decoder,
) -> Option<String> {
    element
        .attributes()
        .with_checks(false)
        .filter_map(Result::ok)
        .find(|attribute| {
            attribute.key.local_name().as_ref() == expected.as_bytes()
                && attribute.value.len() <= MAX_APPCAST_FIELD_BYTES
        })
        .and_then(|attribute| {
            attribute
                .decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, decoder)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        })
}

#[cfg(target_os = "macos")]
fn append_field_text(output: &mut String, text: &str) -> Result<(), String> {
    if output.len().saturating_add(text.len()) > MAX_APPCAST_FIELD_BYTES {
        return Err("Sparkle update feed contains an oversized field.".to_owned());
    }
    output.push_str(text);
    Ok(())
}

#[cfg(target_os = "macos")]
fn local_name(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}

#[cfg(target_os = "macos")]
fn is_text_field(name: &str) -> bool {
    matches!(
        name,
        "channel"
            | "version"
            | "shortVersionString"
            | "minimumSystemVersion"
            | "releaseNotesLink"
            | "link"
    )
}

#[cfg(target_os = "macos")]
fn secure_https_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value.trim()).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

#[cfg(target_os = "macos")]
fn nonempty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

#[cfg(target_os = "macos")]
pub(crate) fn compare_versions(left: &str, right: &str) -> Option<Ordering> {
    #[derive(PartialEq, Eq)]
    enum Part {
        Number(String),
        Text(String),
    }

    fn parts(version: &str) -> Option<Vec<Part>> {
        if !version.chars().any(|character| character.is_ascii_digit()) {
            return None;
        }
        let mut result = Vec::new();
        let mut current = String::new();
        let mut current_is_number = None;
        for character in version.chars() {
            let is_number = character.is_ascii_digit();
            if character.is_ascii_alphanumeric() {
                if current_is_number.is_some_and(|previous| previous != is_number) {
                    push_part(&mut result, &mut current, current_is_number.take());
                }
                current_is_number = Some(is_number);
                current.push(character);
            } else if !current.is_empty() {
                push_part(&mut result, &mut current, current_is_number.take());
            }
        }
        if !current.is_empty() {
            push_part(&mut result, &mut current, current_is_number);
        }
        Some(result)
    }

    fn push_part(parts: &mut Vec<Part>, value: &mut String, is_number: Option<bool>) {
        let Some(is_number) = is_number else { return };
        if is_number {
            let normalized = value.trim_start_matches('0');
            parts.push(Part::Number(if normalized.is_empty() {
                "0".to_owned()
            } else {
                normalized.to_owned()
            }));
        } else {
            parts.push(Part::Text(value.to_ascii_lowercase()));
        }
        value.clear();
    }

    let left_parts = parts(left)?;
    let right_parts = parts(right)?;
    for index in 0..left_parts.len().max(right_parts.len()) {
        let left = left_parts.get(index);
        let right = right_parts.get(index);
        let order = match (left, right) {
            (Some(Part::Number(left)), Some(Part::Number(right))) => {
                left.len().cmp(&right.len()).then_with(|| left.cmp(right))
            }
            (Some(Part::Text(left)), Some(Part::Text(right))) => left.cmp(right),
            (Some(Part::Number(_)), Some(Part::Text(_))) => Ordering::Greater,
            (Some(Part::Text(_)), Some(Part::Number(_))) => Ordering::Less,
            (Some(Part::Number(left)), None) => {
                if left.chars().all(|character| character == '0') {
                    Ordering::Equal
                } else {
                    Ordering::Greater
                }
            }
            (Some(Part::Text(_)), None) => Ordering::Less,
            (None, Some(Part::Number(right))) => {
                if right.chars().all(|character| character == '0') {
                    Ordering::Equal
                } else {
                    Ordering::Less
                }
            }
            (None, Some(Part::Text(_))) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        if order != Ordering::Equal {
            return Some(order);
        }
    }
    Some(Ordering::Equal)
}
