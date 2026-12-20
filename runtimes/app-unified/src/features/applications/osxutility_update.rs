#[cfg(target_os = "macos")]
use crate::user_preferences::UpdateChannel;
use crate::user_preferences::UserPreferences;
use crate::{language, material_card};
use app_material::ThemeMode;
use eframe::egui;
#[cfg(target_os = "macos")]
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[cfg(target_os = "macos")]
use crate::applications::InstalledApp;
#[cfg(target_os = "macos")]
use crate::{osxutility_update_worker, sparkle_installer, sparkle_updates};

pub(crate) struct OSXUtilityUpdatePanel {
    #[cfg(target_os = "macos")]
    pending_check: Option<Receiver<Result<SelfUpdateCheckResult, SelfUpdateCheckError>>>,
    #[cfg(target_os = "macos")]
    checked_channel: Option<UpdateChannel>,
    #[cfg(target_os = "macos")]
    available_update: Option<sparkle_updates::SparkleUpdate>,
    #[cfg(target_os = "macos")]
    configuration_available: Option<bool>,
    #[cfg(target_os = "macos")]
    automatic_check_started: bool,
    #[cfg(target_os = "macos")]
    status_key: Option<&'static str>,
    #[cfg(target_os = "macos")]
    status_detail: Option<String>,
    #[cfg(target_os = "macos")]
    configured_feed_url: Option<String>,
}

#[cfg(target_os = "macos")]
struct SelfUpdateCheckResult {
    update: Option<sparkle_updates::SparkleUpdate>,
    feed_url: String,
}

#[cfg(target_os = "macos")]
struct SelfUpdateCheckError {
    key: &'static str,
    detail: String,
    configured: bool,
}

impl Default for OSXUtilityUpdatePanel {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        let (status_key, status_detail) = match osxutility_update_worker::take_status() {
            Some(status) if status.succeeded => (Some("self_update_installed"), None),
            Some(status) => {
                if let Some(detail) = status.message.strip_prefix("self_update_relaunch_failed: ") {
                    (Some("self_update_relaunch_failed"), Some(detail.to_owned()))
                } else if let Some(detail) =
                    status.message.strip_prefix("self_update_install_failed: ")
                {
                    (Some("self_update_install_failed"), Some(detail.to_owned()))
                } else {
                    (Some("self_update_install_failed"), Some(status.message))
                }
            }
            None => (None, None),
        };
        Self {
            #[cfg(target_os = "macos")]
            pending_check: None,
            #[cfg(target_os = "macos")]
            checked_channel: None,
            #[cfg(target_os = "macos")]
            available_update: None,
            #[cfg(target_os = "macos")]
            configuration_available: None,
            #[cfg(target_os = "macos")]
            automatic_check_started: false,
            #[cfg(target_os = "macos")]
            status_key,
            #[cfg(target_os = "macos")]
            status_detail,
            #[cfg(target_os = "macos")]
            configured_feed_url: None,
        }
    }
}

impl OSXUtilityUpdatePanel {
    pub(crate) fn poll(
        &mut self,
        context: &egui::Context,
        preferences: &mut UserPreferences,
    ) -> Option<String> {
        #[cfg(target_os = "macos")]
        {
            self.invalidate_other_channel(preferences.update_channel);
            let mut preferences_changed = false;
            if !self.automatic_check_started {
                self.automatic_check_started = true;
                if preferences.automatic_update_checks
                    && automatic_check_is_due(preferences.last_update_check_epoch_seconds)
                {
                    self.start_check(preferences.update_channel);
                    preferences.last_update_check_epoch_seconds = Some(current_epoch_seconds());
                    preferences_changed = true;
                }
            }
            if let Some(receiver) = &self.pending_check {
                match receiver.try_recv() {
                    Ok(Ok(result)) => {
                        self.configuration_available = Some(true);
                        self.configured_feed_url = Some(result.feed_url);
                        self.available_update = result.update;
                        self.status_key = Some(if self.available_update.is_some() {
                            "self_update_available"
                        } else {
                            "self_update_up_to_date"
                        });
                        self.status_detail = None;
                        self.pending_check = None;
                    }
                    Ok(Err(error)) => {
                        self.configuration_available = Some(error.configured);
                        self.status_key = Some(error.key);
                        self.status_detail = (!error.detail.is_empty()).then_some(error.detail);
                        self.pending_check = None;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.configuration_available.get_or_insert(true);
                        self.status_key = Some("self_update_check_failed");
                        self.status_detail =
                            Some("The update check stopped unexpectedly.".to_owned());
                        self.pending_check = None;
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            if self.pending_check.is_some() {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            if preferences_changed {
                return preferences.save().err();
            }
            return None;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (context, preferences);
            None
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        preferences: &mut UserPreferences,
    ) -> Option<String> {
        let previous_preferences = preferences.clone();
        material_card(ui, theme, |ui| {
            let language = preferences.language;
            ui.heading(language::text(language, "self_update_title"));
            ui.label(language::text(language, "self_update_description"));
            #[cfg(target_os = "macos")]
            self.show_macos(ui, preferences);
            #[cfg(not(target_os = "macos"))]
            ui.small(language::text(language, "self_update_macos_only"));
        });
        if *preferences != previous_preferences {
            preferences.save().err()
        } else {
            None
        }
    }

    #[cfg(target_os = "macos")]
    fn show_macos(&mut self, ui: &mut egui::Ui, preferences: &mut UserPreferences) {
        let language = preferences.language;
        let previous_channel = preferences.update_channel;
        let previous_automatic_checks = preferences.automatic_update_checks;
        let controls_enabled = self.configuration_available != Some(false);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(controls_enabled, |ui| {
                ui.checkbox(
                    &mut preferences.automatic_update_checks,
                    language::text(language, "self_update_automatic_checks"),
                );
                egui::ComboBox::from_id_salt("osxutility_update_channel")
                    .selected_text(language::text(
                        language,
                        match preferences.update_channel {
                            UpdateChannel::Stable => "self_update_channel_stable",
                            UpdateChannel::Beta => "self_update_channel_beta",
                            UpdateChannel::Nightly => "self_update_channel_nightly",
                        },
                    ))
                    .show_ui(ui, |ui| {
                        for (channel, key) in [
                            (UpdateChannel::Stable, "self_update_channel_stable"),
                            (UpdateChannel::Beta, "self_update_channel_beta"),
                            (UpdateChannel::Nightly, "self_update_channel_nightly"),
                        ] {
                            ui.selectable_value(
                                &mut preferences.update_channel,
                                channel,
                                language::text(language, key),
                            );
                        }
                    });
            });
            self.invalidate_other_channel(preferences.update_channel);
            if ui
                .add_enabled(
                    self.pending_check.is_none() && controls_enabled,
                    egui::Button::new(language::text(language, "self_update_check_now")),
                )
                .clicked()
            {
                preferences.last_update_check_epoch_seconds = Some(current_epoch_seconds());
                self.automatic_check_started = true;
                self.start_check(preferences.update_channel);
            }
        });
        if preferences.update_channel != previous_channel
            || (!previous_automatic_checks && preferences.automatic_update_checks)
        {
            preferences.last_update_check_epoch_seconds = None;
            self.automatic_check_started = false;
        } else if previous_automatic_checks && !preferences.automatic_update_checks {
            self.automatic_check_started = true;
        }

        if self.pending_check.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(language::text(language, "self_update_checking"));
            });
        }
        if let Some(key) = self.status_key {
            let color = if key.contains("failed") || key == "self_update_not_configured" {
                app_material::warning()
            } else if key == "self_update_available" {
                app_material::primary()
            } else {
                app_material::success()
            };
            ui.colored_label(color, language::text(language, key));
        }
        if let Some(detail) = self.status_detail.as_deref() {
            ui.small(detail);
        }
        if let Some(feed_url) = self.configured_feed_url.as_deref() {
            ui.small(language::text(language, "self_update_feed_url").replace("{url}", feed_url));
        }
        if self.configuration_available == Some(false) {
            return;
        }
        if let Some(update) = self.available_update.as_ref() {
            ui.horizontal_wrapped(|ui| {
                ui.strong(
                    language::text(language, "self_update_version_available")
                        .replace("{version}", &update.latest_version),
                );
                if let Some(url) = update.update_url.as_deref() {
                    ui.hyperlink_to(language::text(language, "self_update_release_notes"), url);
                }
            });
            if ui
                .add_enabled(
                    self.pending_check.is_none()
                        && self.checked_channel == Some(preferences.update_channel)
                        && sparkle_installer::can_install(&update.app, update),
                    egui::Button::new(language::text(language, "self_update_install_relaunch")),
                )
                .clicked()
            {
                match osxutility_update_worker::launch(update) {
                    Ok(()) => {
                        self.status_key = Some("self_update_handoff_started");
                        self.status_detail = None;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(error) => {
                        self.status_key = Some("self_update_install_failed");
                        self.status_detail = Some(error);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn invalidate_other_channel(&mut self, channel: UpdateChannel) {
        if self
            .checked_channel
            .is_some_and(|checked| checked != channel)
        {
            // Every check owns a fresh receiver. Dropping it also discards late replies.
            self.pending_check = None;
            self.checked_channel = None;
            self.available_update = None;
            self.configured_feed_url = None;
            self.status_key = None;
            self.status_detail = None;
            self.automatic_check_started = false;
        }
    }

    #[cfg(target_os = "macos")]
    fn start_check(&mut self, channel: UpdateChannel) {
        if self.pending_check.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = check_current_app_update(channel);
            let _ = sender.send(result);
        });
        self.checked_channel = Some(channel);
        self.available_update = None;
        self.status_key = Some("self_update_checking");
        self.status_detail = None;
        self.pending_check = Some(receiver);
    }
}

#[cfg(target_os = "macos")]
fn check_current_app_update(
    channel: UpdateChannel,
) -> Result<SelfUpdateCheckResult, SelfUpdateCheckError> {
    let app = current_app().map_err(|detail| SelfUpdateCheckError {
        key: "self_update_not_configured",
        detail,
        configured: false,
    })?;
    let feed_url = app.sparkle_feed_url.clone().unwrap_or_default();
    let report = sparkle_updates::check_with_allowed_channels(
        std::slice::from_ref(&app),
        channel.sparkle_channels(),
    );
    if report.failed > 0 {
        return Err(SelfUpdateCheckError {
            key: "self_update_check_failed",
            detail: report
                .errors
                .first()
                .cloned()
                .unwrap_or_else(|| "The configured update feed could not be checked.".to_owned()),
            configured: true,
        });
    }
    if report.checked == 0 && report.skipped > 0 {
        return Err(SelfUpdateCheckError {
            key: "self_update_check_failed",
            detail: "The update feed did not return a usable result.".to_owned(),
            configured: true,
        });
    }
    Ok(SelfUpdateCheckResult {
        update: report.updates.into_iter().next(),
        feed_url,
    })
}

#[cfg(target_os = "macos")]
fn current_app() -> Result<InstalledApp, String> {
    const BUNDLE_ID: &str = "com.yumore.osxutility.unified";
    let executable = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("Could not locate the running app: {error}"))?;
    let bundle = executable
        .ancestors()
        .find(|path| path.extension().and_then(|value| value.to_str()) == Some("app"))
        .ok_or_else(|| {
            "Self-updates require OSXUtility to run from a packaged .app bundle.".to_owned()
        })?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the OSXUtility bundle: {error}"))?;
    let info = sparkle_installer::read_bundle_info(&bundle)?;
    if sparkle_installer::value(&info, "CFBundleIdentifier") != Some(BUNDLE_ID) {
        return Err("The running app bundle identifier is not OSXUtility.".to_owned());
    }
    let feed_url = sparkle_installer::value(&info, "SUFeedURL")
        .filter(|value| value.len() <= 4096)
        .ok_or_else(|| "This build has no update feed URL.".to_owned())?;
    let feed = url::Url::parse(feed_url)
        .map_err(|_| "This build has an invalid update feed URL.".to_owned())?;
    if feed.scheme() != "https"
        || feed.host_str().is_none()
        || !feed.username().is_empty()
        || feed.password().is_some()
    {
        return Err("The update feed must use HTTPS without credentials.".to_owned());
    }
    let public_key = sparkle_installer::value(&info, "SUPublicEDKey")
        .filter(|value| !value.trim().is_empty() && value.len() <= 128)
        .ok_or_else(|| "This build has no Sparkle EdDSA public key.".to_owned())?;
    let key = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        public_key.trim(),
    )
    .map_err(|_| "This build has an invalid Sparkle EdDSA public key.".to_owned())?;
    if key.len() != 32 {
        return Err("The Sparkle EdDSA public key must contain 32 bytes.".to_owned());
    }
    let key_bytes: [u8; 32] = key
        .try_into()
        .map_err(|_| "The Sparkle EdDSA public key must contain 32 bytes.".to_owned())?;
    ed25519_dalek::VerifyingKey::from_bytes(&key_bytes)
        .map_err(|_| "This build has an invalid Sparkle EdDSA public key.".to_owned())?;
    let version = sparkle_installer::value(&info, "CFBundleShortVersionString")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "OSXUtility bundle version is unavailable.".to_owned())?;
    let build_version = sparkle_installer::value(&info, "CFBundleVersion").map(str::to_owned);
    let name = sparkle_installer::value(&info, "CFBundleDisplayName")
        .or_else(|| sparkle_installer::value(&info, "CFBundleName"))
        .unwrap_or("OSXUtility")
        .to_owned();
    Ok(InstalledApp {
        name,
        version: version.to_owned(),
        source: "OSXUtility",
        location: bundle.to_string_lossy().into_owned(),
        bundle_identifier: Some(BUNDLE_ID.to_owned()),
        build_version,
        sparkle_feed_url: Some(feed_url.trim().to_owned()),
        sparkle_public_key: Some(public_key.trim().to_owned()),
        has_app_store_receipt: false,
        port_name: None,
    })
}

#[cfg(target_os = "macos")]
fn current_epoch_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn automatic_check_is_due(last_check: Option<u64>) -> bool {
    let now = current_epoch_seconds();
    last_check.is_none_or(|last| now < last || now.saturating_sub(last) >= 24 * 60 * 60)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn switching_channel_detaches_old_request_and_invalidates_status() {
        let (sender, receiver) = mpsc::channel();
        let mut panel = OSXUtilityUpdatePanel {
            pending_check: Some(receiver),
            checked_channel: Some(UpdateChannel::Nightly),
            available_update: None,
            configuration_available: Some(true),
            automatic_check_started: true,
            status_key: Some("self_update_available"),
            status_detail: None,
            configured_feed_url: Some("nightly".into()),
        };
        panel.invalidate_other_channel(UpdateChannel::Nightly);
        assert!(panel.pending_check.is_some());
        panel.invalidate_other_channel(UpdateChannel::Stable);
        assert!(panel.pending_check.is_none());
        assert!(panel.checked_channel.is_none());
        assert!(panel.status_key.is_none());
        assert!(panel.configured_feed_url.is_none());
        assert!(!panel.automatic_check_started);
        assert!(sender
            .send(Ok(SelfUpdateCheckResult {
                update: None,
                feed_url: "stale".into(),
            }))
            .is_err());
    }
}
