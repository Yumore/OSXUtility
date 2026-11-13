use crate::material_card;
use app_material::ThemeMode;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_HISTORY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_HISTORY_RECORDS: usize = 2_000;
const MAX_RECORD_ITEMS: usize = 4_000;
const MAX_HISTORY_ITEMS: usize = 20_000;
const MAX_TEXT_BYTES: usize = 4_096;
const SWIFT_REFERENCE_UNIX_OFFSET: f64 = 978_307_200.0;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UninstallRecord {
    pub(super) id: String,
    pub(super) bundle_identifier: String,
    pub(super) application_name: String,
    pub(super) application_version: String,
    pub(super) uninstalled_at: f64,
    pub(super) items: Vec<UninstallItem>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UninstallItem {
    pub(super) original_path: String,
    pub(super) trashed_path: Option<String>,
    pub(super) kind: UninstallItemKind,
    pub(super) display_name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum UninstallItemKind {
    Application,
    Leftover,
}

enum HistoryCommand {
    Refresh,
    Forget { record_id: String, name: String },
    Restore { record_id: String, name: String },
}

enum HistoryCommandResult {
    Loaded {
        records: Vec<UninstallRecord>,
        availability: HashMap<String, HashMap<String, ItemAvailability>>,
    },
    Updated {
        records: Vec<UninstallRecord>,
        availability: HashMap<String, HashMap<String, ItemAvailability>>,
        notice: HistoryNotice,
        event: Option<(String, String, String)>,
    },
}

#[derive(Clone)]
enum HistoryNotice {
    Forgotten {
        app_name: String,
    },
    Restored {
        app_name: String,
        restored_items: usize,
        failed_items: usize,
    },
}

#[derive(Clone)]
struct ItemAvailability {
    is_available: bool,
    explanation: String,
}

pub(super) struct UninstallHistoryPanel {
    attempted: bool,
    records: Vec<UninstallRecord>,
    availability: HashMap<String, HashMap<String, ItemAvailability>>,
    receiver: Option<Receiver<Result<HistoryCommandResult, String>>>,
    error: Option<String>,
    notice: Option<HistoryNotice>,
    history_events: Vec<(String, String, String)>,
}

impl UninstallHistoryPanel {
    pub(super) fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn refresh(&mut self) {
        self.attempted = true;
        self.start(HistoryCommand::Refresh);
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        other_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.attempted {
            self.refresh();
        }
        material_card(ui, theme, |ui| {
            ui.heading(crate::language::text(language, "uninstall_history_title"));
            ui.label(crate::language::text(language, "uninstall_history_intro"));
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            "uninstall_history_refresh",
                        )),
                    )
                    .clicked()
                {
                    self.start(HistoryCommand::Refresh);
                }
                if self.busy() {
                    crate::loading(
                        ui,
                        crate::language::text(language, "uninstall_history_loading"),
                    );
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(
                    app_material::success(),
                    format_history_notice(language, notice),
                );
            }
            if self.records.is_empty() && !self.busy() && self.error.is_none() {
                ui.label(crate::language::text(language, "uninstall_history_empty"));
            }

            let mut selected = None;
            egui::ScrollArea::vertical()
                .id_salt("unified_application_uninstall_history")
                .max_height(560.0)
                .show(ui, |ui| {
                    for record in &self.records {
                        material_card(ui, theme, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.strong(&record.application_name);
                                    ui.small(format!(
                                        "{} · {} {} · {}",
                                        record.bundle_identifier,
                                        crate::language::text(language, "apps_version"),
                                        display_text(
                                            &record.application_version,
                                            crate::language::text(language, "apps_unknown_version"),
                                        ),
                                        format_date(record.uninstalled_at),
                                    ));
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add_enabled(
                                                !self.busy() && !other_busy,
                                                egui::Button::new(crate::language::text(
                                                    language,
                                                    "uninstall_history_forget",
                                                )),
                                            )
                                            .clicked()
                                        {
                                            selected = Some(HistoryCommand::Forget {
                                                record_id: record.id.clone(),
                                                name: record.application_name.clone(),
                                            });
                                        }
                                        if ui
                                            .add_enabled(
                                                !self.busy()
                                                    && !other_busy
                                                    && record.items.iter().any(|item| {
                                                        self.availability
                                                            .get(&record.id)
                                                            .and_then(|items| {
                                                                items.get(&item.original_path)
                                                            })
                                                            .is_some_and(|status| {
                                                                status.is_available
                                                            })
                                                    }),
                                                egui::Button::new(crate::language::text(
                                                    language,
                                                    "uninstall_history_restore_available",
                                                )),
                                            )
                                            .clicked()
                                        {
                                            selected = Some(HistoryCommand::Restore {
                                                record_id: record.id.clone(),
                                                name: record.application_name.clone(),
                                            });
                                        }
                                    },
                                );
                            });
                            ui.separator();
                            for item in &record.items {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            crate::macos_app_uninstall_ui::localized_residual_text(
                                                language,
                                                &item.display_name,
                                            ),
                                        );
                                        ui.small(item.original_path.clone());
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| match self
                                            .availability
                                            .get(&record.id)
                                            .and_then(|items| items.get(&item.original_path))
                                        {
                                            Some(status) if status.is_available => {
                                                ui.colored_label(
                                                    app_material::success(),
                                                    crate::language::text(
                                                        language,
                                                        "uninstall_history_available",
                                                    ),
                                                );
                                            }
                                            Some(status) => {
                                                ui.small(localized_availability_reason(
                                                    language,
                                                    &status.explanation,
                                                ));
                                            }
                                            None => {
                                                ui.small(crate::language::text(
                                                    language,
                                                    "uninstall_history_not_checked",
                                                ));
                                            }
                                        },
                                    );
                                });
                            }
                        });
                        ui.add_space(8.0);
                    }
                });
            if let Some(command) = selected {
                self.start(command);
            }
        });
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let result = self.receiver.as_ref().map(Receiver::try_recv);
        match result {
            Some(Ok(Ok(HistoryCommandResult::Loaded {
                records,
                availability,
            }))) => {
                self.records = records;
                self.availability = availability;
                self.error = None;
                self.receiver = None;
            }
            Some(Ok(Ok(HistoryCommandResult::Updated {
                records,
                availability,
                notice,
                event,
            }))) => {
                self.records = records;
                self.availability = availability;
                self.error = None;
                self.notice = Some(notice);
                if let Some(event) = event {
                    self.history_events.push(event);
                }
                self.receiver = None;
            }
            Some(Ok(Err(error))) => {
                self.error = Some(error);
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.error = Some(
                    crate::language::text(language, "uninstall_history_operation_stopped")
                        .to_owned(),
                );
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(120));
            }
            None => {}
        }
    }

    fn start(&mut self, command: HistoryCommand) {
        if self.busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = match command {
                HistoryCommand::Refresh => load_history_view().map(|(records, availability)| {
                    HistoryCommandResult::Loaded {
                        records,
                        availability,
                    }
                }),
                HistoryCommand::Forget { record_id, name } => {
                    forget_record(&record_id).and_then(|_| {
                        load_history_view().map(|(records, availability)| {
                            HistoryCommandResult::Updated {
                                records,
                                availability,
                                notice: HistoryNotice::Forgotten {
                                    app_name: name.clone(),
                                },
                                event: Some((
                                    "Forget uninstall history".to_owned(),
                                    name,
                                    "Removed the local uninstall history record.".to_owned(),
                                )),
                            }
                        })
                    })
                }
                HistoryCommand::Restore { record_id, name } => {
                    restore_record(&record_id).and_then(|report| {
                        load_history_view().map(|(records, availability)| {
                            HistoryCommandResult::Updated {
                                records,
                                availability,
                                notice: report.notice,
                                event: Some((
                                    "Restore application from Trash".to_owned(),
                                    name,
                                    report.detail,
                                )),
                            }
                        })
                    })
                }
            };
            let _ = sender.send(result);
        });
        self.error = None;
        self.notice = None;
        self.receiver = Some(receiver);
    }
}

#[derive(Clone)]
struct RestoreReport {
    notice: HistoryNotice,
    detail: String,
}

fn load_records() -> Result<Vec<UninstallRecord>, String> {
    let file = history_file()?;
    let metadata = match fs::symlink_metadata(&file) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Could not inspect uninstall history: {error}")),
    };
    if !metadata.file_type().is_file() {
        return Err("Uninstall history is not a regular file.".to_owned());
    }
    let owner = current_uid()?;
    if metadata.uid() != owner {
        return Err("Uninstall history is owned by another user; it was not opened.".to_owned());
    }
    if metadata.len() > MAX_HISTORY_BYTES {
        return Err("Uninstall history exceeds the 8 MiB safety limit.".to_owned());
    }
    let bytes =
        fs::read(&file).map_err(|error| format!("Could not read uninstall history: {error}"))?;
    if bytes.len() as u64 > MAX_HISTORY_BYTES {
        return Err("Uninstall history grew beyond the 8 MiB safety limit.".to_owned());
    }
    let mut records: Vec<UninstallRecord> = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Uninstall history could not be parsed: {error}"))?;
    validate_records(&records)?;
    records.sort_by(|left, right| right.uninstalled_at.total_cmp(&left.uninstalled_at));
    Ok(records)
}

fn load_history_view() -> Result<
    (
        Vec<UninstallRecord>,
        HashMap<String, HashMap<String, ItemAvailability>>,
    ),
    String,
> {
    let records = load_records()?;
    let home = home_directory()?;
    let owner_uid = current_uid()?;
    let mut availability = HashMap::new();
    for record in &records {
        for item in &record.items {
            let status = match restorable_item_with_home(item, &home, owner_uid) {
                Ok(_) => ItemAvailability {
                    is_available: true,
                    explanation: "Available in Trash".to_owned(),
                },
                Err(explanation) => ItemAvailability {
                    is_available: false,
                    explanation,
                },
            };
            availability
                .entry(record.id.clone())
                .or_insert_with(HashMap::new)
                .insert(item.original_path.clone(), status);
        }
    }
    Ok((records, availability))
}

fn forget_record(record_id: &str) -> Result<(), String> {
    let mut records = load_records()?;
    let previous = records.len();
    records.retain(|record| record.id != record_id);
    if records.len() == previous {
        return Err(
            "The uninstall history record no longer exists. Refresh and try again.".to_owned(),
        );
    }
    save_records(&records)
}

pub(super) fn upsert_record(record: UninstallRecord) -> Result<(), String> {
    let mut records = load_records()?;
    if let Some(existing) = records.iter_mut().find(|value| value.id == record.id) {
        *existing = record;
    } else {
        records.push(record);
    }
    save_records(&records)
}

pub(super) fn remove_record(record_id: &str) -> Result<(), String> {
    forget_record(record_id)
}

fn restore_record(record_id: &str) -> Result<RestoreReport, String> {
    let mut records = load_records()?;
    let index = records
        .iter()
        .position(|record| record.id == record_id)
        .ok_or_else(|| {
            "The uninstall history record no longer exists. Refresh and try again.".to_owned()
        })?;
    let mut record = records[index].clone();
    let mut restored = 0usize;
    let mut failures = Vec::new();
    let items = record.items.clone();
    let home = home_directory()?;
    let owner_uid = current_uid()?;
    for item in items {
        let paths = match restorable_item_with_home(&item, &home, owner_uid) {
            Ok(paths) => paths,
            Err(reason) => {
                failures.push(format!("{}: {reason}", item.display_name));
                continue;
            }
        };
        match move_from_trash(
            &paths.source,
            &paths.destination,
            paths.owner_uid,
            paths.allow_admin,
        ) {
            Ok(()) => {
                record
                    .items
                    .retain(|remaining| remaining.original_path != item.original_path);
                restored += 1;
                if record.items.is_empty() {
                    records.remove(index);
                } else {
                    records[index] = record.clone();
                }
                save_records(&records).map_err(|error| {
                    format!(
                        "Restored {} but could not update history: {error}",
                        item.display_name
                    )
                })?;
            }
            Err(error) => failures.push(format!("{}: {error}", item.display_name)),
        }
    }
    let app_name = record.application_name;
    let notice = HistoryNotice::Restored {
        app_name: app_name.clone(),
        restored_items: restored,
        failed_items: failures.len(),
    };
    let mut detail = if failures.is_empty() {
        format!("Restored {restored} item(s) for {app_name}.")
    } else {
        format!(
            "Restored {} item(s) for {}. {} item(s) remain unavailable or failed.",
            restored,
            app_name,
            failures.len()
        )
    };
    for failure in failures.iter().take(10) {
        detail.push_str("\n");
        detail.push_str(failure);
    }
    if failures.len() > 10 {
        detail.push_str(&format!("\n{} more item(s) omitted.", failures.len() - 10));
    }
    Ok(RestoreReport { notice, detail })
}

struct RestorePaths {
    source: PathBuf,
    destination: PathBuf,
    owner_uid: u32,
    allow_admin: bool,
}

fn restorable_item_with_home(
    item: &UninstallItem,
    home: &Path,
    owner_uid: u32,
) -> Result<RestorePaths, String> {
    let source = PathBuf::from(
        item.trashed_path
            .as_deref()
            .ok_or_else(|| "No Trash location was recorded for this item.".to_owned())?,
    );
    let destination = PathBuf::from(&item.original_path);
    if !source.is_absolute() || !destination.is_absolute() || source == destination {
        return Err("The recorded paths are invalid.".to_owned());
    }
    let source_metadata =
        fs::symlink_metadata(&source).map_err(|_| "The item is no longer in Trash.".to_owned())?;
    if source_metadata.file_type().is_symlink()
        || !(source_metadata.is_file() || source_metadata.is_dir())
    {
        return Err("The Trash item is not a regular file or directory.".to_owned());
    }
    let source_parent = source
        .parent()
        .ok_or_else(|| "The recorded Trash path has no parent.".to_owned())?
        .canonicalize()
        .map_err(|_| "The recorded Trash directory is unavailable.".to_owned())?;
    let trash_directory_metadata = fs::metadata(&source_parent)
        .map_err(|_| "The recorded Trash directory is unavailable.".to_owned())?;
    if trash_directory_metadata.uid() != owner_uid {
        return Err("The recorded Trash directory is owned by another user.".to_owned());
    }
    let canonical_source = source_parent.join(
        source
            .file_name()
            .ok_or_else(|| "The recorded Trash path has no file name.".to_owned())?,
    );
    if !is_owned_trash_path(&canonical_source, home, owner_uid) {
        return Err("The item is outside this user's Trash.".to_owned());
    }
    let destination_parent = destination
        .parent()
        .ok_or_else(|| "The original destination has no parent.".to_owned())?
        .canonicalize()
        .map_err(|_| "The original destination folder is unavailable.".to_owned())?;
    validate_destination(&destination, &destination_parent, home, item.kind)?;
    if fs::symlink_metadata(&destination).is_ok() {
        return Err("The original destination already exists.".to_owned());
    }
    Ok(RestorePaths {
        source: canonical_source,
        destination: destination_parent.join(
            destination
                .file_name()
                .ok_or_else(|| "The original destination has no file name.".to_owned())?,
        ),
        owner_uid,
        allow_admin: matches!(item.kind, UninstallItemKind::Application)
            && Path::new("/Applications")
                .canonicalize()
                .is_ok_and(|root| destination_parent == root),
    })
}

fn validate_destination(
    destination: &Path,
    canonical_parent: &Path,
    home: &Path,
    kind: UninstallItemKind,
) -> Result<(), String> {
    match kind {
        UninstallItemKind::Application => {
            if destination.extension().and_then(|value| value.to_str()) != Some("app") {
                return Err("The application restore path is not an .app bundle.".to_owned());
            }
            let allowed = [
                Path::new("/Applications").to_path_buf(),
                home.join("Applications"),
            ];
            if allowed.iter().any(|root| {
                root.canonicalize()
                    .is_ok_and(|canonical_root| canonical_parent == canonical_root)
            }) {
                Ok(())
            } else {
                Err("Applications can only be restored directly into /Applications or this user's Applications folder.".to_owned())
            }
        }
        UninstallItemKind::Leftover => {
            let library = home
                .join("Library")
                .canonicalize()
                .map_err(|_| "This user's Library folder is unavailable.".to_owned())?;
            if canonical_parent.starts_with(&library) {
                Ok(())
            } else {
                Err(
                    "Application leftovers can only be restored within this user's Library."
                        .to_owned(),
                )
            }
        }
    }
}

fn move_from_trash(
    source: &Path,
    destination: &Path,
    owner_uid: u32,
    allow_admin: bool,
) -> Result<(), String> {
    let output = Command::new("/bin/mv")
        .args(["-n", "--"])
        .arg(source)
        .arg(destination)
        .output()
        .map_err(|error| format!("Could not start restore: {error}"))?;
    let source_still_exists = fs::symlink_metadata(source).is_ok();
    let destination_exists = fs::symlink_metadata(destination).is_ok();
    if !source_still_exists && destination_exists {
        return Ok(());
    }
    if source_still_exists && destination_exists {
        return Err(
            "The original destination appeared during restore; nothing was overwritten.".to_owned(),
        );
    }
    if !output.status.success() || source_still_exists {
        if !allow_admin {
            return Err("Restore requires permissions this application cannot safely request for this destination.".to_owned());
        }
        let shell_command = format!(
            "/bin/mv -n -- {} {} && test ! -e {} && /usr/sbin/chown -R {} {}",
            shell_quote(&source.to_string_lossy()),
            shell_quote(&destination.to_string_lossy()),
            shell_quote(&source.to_string_lossy()),
            owner_uid,
            shell_quote(&destination.to_string_lossy()),
        );
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            applescript_escape(&shell_command)
        );
        let elevated = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
            .map_err(|error| format!("Could not request administrator authorization: {error}"))?;
        if !elevated.status.success() {
            let message = String::from_utf8_lossy(&elevated.stderr);
            return Err(format!(
                "Restore was not authorized or failed: {}",
                truncate(&message, 1_000)
            ));
        }
    }
    if fs::symlink_metadata(source).is_ok() || fs::symlink_metadata(destination).is_err() {
        return Err("Restore did not complete; the Trash item was kept.".to_owned());
    }
    Ok(())
}

fn is_owned_trash_path(path: &Path, home: &Path, owner_uid: u32) -> bool {
    if let Ok(trash) = home.join(".Trash").canonicalize() {
        if path.starts_with(trash) {
            return true;
        }
    }
    let components = path.components().collect::<Vec<_>>();
    for (index, component) in components.iter().enumerate() {
        if *component != Component::Normal(std::ffi::OsStr::new(".Trashes")) {
            continue;
        }
        let volume_rooted = index == 1
            || (index == 3
                && components.get(1) == Some(&Component::Normal(std::ffi::OsStr::new("Volumes"))));
        let user_owned = components.get(index + 1).is_some_and(|part| {
            *part == Component::Normal(std::ffi::OsStr::new(&owner_uid.to_string()))
        });
        if volume_rooted && user_owned && components.len() > index + 2 {
            return true;
        }
    }
    false
}

fn history_file() -> Result<PathBuf, String> {
    let home = home_directory()?;
    let directory = home.join("Library/Application Support/OSXUtility");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not prepare uninstall history directory: {error}"))?;
    let metadata = fs::symlink_metadata(&directory)
        .map_err(|error| format!("Could not inspect uninstall history directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Uninstall history directory is not a regular directory.".to_owned());
    }
    let canonical_directory = directory
        .canonicalize()
        .map_err(|error| format!("Could not resolve uninstall history directory: {error}"))?;
    if !canonical_directory.starts_with(&home) || metadata.uid() != current_uid()? {
        return Err(
            "Uninstall history directory is outside this user's home or has a different owner."
                .to_owned(),
        );
    }
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Could not secure uninstall history directory: {error}"))?;
    Ok(directory.join("uninstall-history.json"))
}

fn save_records(records: &[UninstallRecord]) -> Result<(), String> {
    validate_records(records)?;
    let file = history_file()?;
    if let Ok(metadata) = fs::symlink_metadata(&file) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("Uninstall history destination is not a regular file.".to_owned());
        }
        if metadata.uid() != current_uid()? {
            return Err("Uninstall history destination is owned by another user.".to_owned());
        }
    }
    let bytes = serde_json::to_vec_pretty(records)
        .map_err(|error| format!("Could not encode uninstall history: {error}"))?;
    if bytes.len() as u64 > MAX_HISTORY_BYTES {
        return Err("Updated uninstall history would exceed the 8 MiB safety limit.".to_owned());
    }
    let parent = file
        .parent()
        .ok_or_else(|| "Uninstall history has no parent directory.".to_owned())?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = parent.join(format!(
        "uninstall-history.json.tmp-{}-{nonce}",
        std::process::id()
    ));
    let result = (|| {
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .map_err(|error| format!("Could not create temporary uninstall history: {error}"))?;
        output
            .write_all(&bytes)
            .map_err(|error| format!("Could not write uninstall history: {error}"))?;
        output
            .sync_all()
            .map_err(|error| format!("Could not sync uninstall history: {error}"))?;
        drop(output);
        fs::rename(&temporary, &file)
            .map_err(|error| format!("Could not replace uninstall history: {error}"))?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("Could not secure uninstall history file: {error}"))?;
        if let Ok(directory) = OpenOptions::new().read(true).open(parent) {
            let _ = directory.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn validate_records(records: &[UninstallRecord]) -> Result<(), String> {
    if records.len() > MAX_HISTORY_RECORDS {
        return Err("Uninstall history contains too many records.".to_owned());
    }
    let mut total_items = 0usize;
    for record in records {
        total_items = total_items.saturating_add(record.items.len());
        if total_items > MAX_HISTORY_ITEMS {
            return Err("Uninstall history contains too many individual items.".to_owned());
        }
        if record.id.is_empty()
            || record.id.len() > 64
            || record.bundle_identifier.len() > MAX_TEXT_BYTES
            || record.application_name.is_empty()
            || record.application_name.len() > MAX_TEXT_BYTES
            || record.application_version.len() > MAX_TEXT_BYTES
            || !record.uninstalled_at.is_finite()
            || record.items.len() > MAX_RECORD_ITEMS
            || [
                record.id.as_str(),
                record.bundle_identifier.as_str(),
                record.application_name.as_str(),
                record.application_version.as_str(),
            ]
            .iter()
            .any(|value| value.chars().any(char::is_control))
        {
            return Err("Uninstall history contains invalid application metadata.".to_owned());
        }
        for item in &record.items {
            if item.original_path.len() > MAX_TEXT_BYTES
                || item.display_name.is_empty()
                || item.display_name.len() > MAX_TEXT_BYTES
                || item.display_name.chars().any(char::is_control)
                || item.trashed_path.as_ref().is_some_and(|path| {
                    path.len() > MAX_TEXT_BYTES || path.chars().any(char::is_control)
                })
            {
                return Err("Uninstall history contains an invalid item.".to_owned());
            }
        }
    }
    Ok(())
}

fn home_directory() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "Could not determine the current user's home directory.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))
}

fn current_uid() -> Result<u32, String> {
    let output = Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .map_err(|error| format!("Could not determine the current user's ID: {error}"))?;
    if !output.status.success() {
        return Err("Could not determine the current user's ID.".to_owned());
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|error| format!("Could not parse the current user's ID: {error}"))
}

fn format_date(reference_seconds: f64) -> String {
    let unix_seconds = (reference_seconds + SWIFT_REFERENCE_UNIX_OFFSET).floor() as i64;
    let days = unix_seconds.div_euclid(86_400);
    let day_seconds = unix_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        day_seconds / 3_600,
        (day_seconds % 3_600) / 60
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 }.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month as u32, day as u32)
}

fn display_text<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.is_empty() {
        fallback
    } else {
        value
    }
}

fn format_history_notice(language: crate::language::Language, notice: &HistoryNotice) -> String {
    let (key, app_name, restored_items, failed_items) = match notice {
        HistoryNotice::Forgotten { app_name } => {
            ("uninstall_history_forgotten", app_name, None, None)
        }
        HistoryNotice::Restored {
            app_name,
            restored_items,
            failed_items,
        } => (
            if *failed_items == 0 {
                "uninstall_history_restored"
            } else {
                "uninstall_history_restored_partial"
            },
            app_name,
            Some(*restored_items),
            Some(*failed_items),
        ),
    };
    let mut message = crate::language::text(language, key).to_owned();
    if let Some(restored_items) = restored_items {
        message = message.replace("{restored}", &restored_items.to_string());
    }
    if let Some(failed_items) = failed_items {
        message = message.replace("{failed}", &failed_items.to_string());
    }
    message.replace("{app}", app_name)
}

fn localized_availability_reason(language: crate::language::Language, reason: &str) -> String {
    let key = match reason {
        "No Trash location was recorded for this item." => "uninstall_history_reason_no_trash_path",
        "The recorded paths are invalid." => "uninstall_history_reason_invalid_paths",
        "The item is no longer in Trash." => "uninstall_history_reason_not_in_trash",
        "The Trash item is not a regular file or directory." => {
            "uninstall_history_reason_not_regular"
        }
        "The recorded Trash path has no parent." => "uninstall_history_reason_trash_parent",
        "The recorded Trash path has no file name." => {
            "uninstall_history_reason_trash_filename"
        }
        "The recorded Trash directory is unavailable." => {
            "uninstall_history_reason_trash_unavailable"
        }
        "The recorded Trash directory is owned by another user." => {
            "uninstall_history_reason_trash_other_owner"
        }
        "The item is outside this user's Trash." => "uninstall_history_reason_outside_trash",
        "The original destination has no parent." => "uninstall_history_reason_dest_parent",
        "The original destination folder is unavailable." => {
            "uninstall_history_reason_dest_unavailable"
        }
        "The original destination has no file name." => {
            "uninstall_history_reason_dest_filename"
        }
        "The original destination already exists." => "uninstall_history_reason_dest_exists",
        "The application restore path is not an .app bundle." => {
            "uninstall_history_reason_app_extension"
        }
        "Applications can only be restored directly into /Applications or this user's Applications folder." => {
            "uninstall_history_reason_app_destination"
        }
        "This user's Library folder is unavailable." => {
            "uninstall_history_reason_library_unavailable"
        }
        "Application leftovers can only be restored within this user's Library." => {
            "uninstall_history_reason_leftover_destination"
        }
        "The original destination appeared during restore; nothing was overwritten." => {
            "uninstall_history_reason_conflict"
        }
        "Restore requires permissions this application cannot safely request for this destination." => {
            "uninstall_history_reason_auth_required"
        }
        "Restore did not complete; the Trash item was kept." => {
            "uninstall_history_reason_incomplete"
        }
        _ => return reason.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn applescript_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let mut result = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        result.push_str("…");
    }
    result.trim().to_owned()
}

impl Default for UninstallHistoryPanel {
    fn default() -> Self {
        Self {
            attempted: false,
            records: Vec::new(),
            availability: HashMap::new(),
            receiver: None,
            error: None,
            notice: None,
            history_events: Vec::new(),
        }
    }
}
