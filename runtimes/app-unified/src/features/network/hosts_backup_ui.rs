use crate::gui_e2e::{Control, Target};
use crate::hosts::backups::{self, Preview};
use crate::language::{text, Language};
use app_core::hosts_backup::{Entry, Kind};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Confirmation {
    Restore,
    Delete,
}

enum Response {
    List(Vec<Entry>),
    Preview(Preview),
    Changed(&'static str, String),
}

#[derive(Default)]
pub(crate) struct Panel {
    workers: crate::shutdown::Workers,
    pub active: bool,
    pub entries: Vec<Entry>,
    pub preview: Option<Preview>,
    pub confirm: Option<Confirmation>,
    pending: Option<Receiver<Result<Response, String>>>,
    error: Option<String>,
    notice: Option<(&'static str, String)>,
}

impl Panel {
    pub(crate) fn new(workers: crate::shutdown::Workers) -> Self {
        Self {
            workers,
            ..Self::default()
        }
    }

    pub fn open(&mut self) {
        self.active = true;
        self.refresh();
    }

    pub fn ready(&self) -> bool {
        self.pending.is_none() && self.error.is_none()
    }

    fn start(&mut self, action: impl FnOnce() -> Result<Response, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let digest = self
            .preview
            .as_ref()
            .filter(|_| self.confirm == Some(Confirmation::Restore))
            .map(|plan| plan.backup_hash.clone());
        self.confirm = None;
        self.error = None;
        self.notice = None;
        self.preview = None;
        self.workers
            .spawn(crate::shutdown::Work::Hosts(digest), move || {
                let _ = tx.send(action());
            });
    }

    fn refresh(&mut self) {
        self.entries.clear();
        self.start(|| backups::list().map(Response::List));
    }

    // Refresh integrity even if the subsequent directory listing fails.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(value) => value,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
                return false;
            }
            Err(TryRecvError::Disconnected) => Err("Hosts backup worker stopped".into()),
        };
        self.pending = None;
        match result {
            Err(error) => self.error = Some(error),
            Ok(Response::List(entries)) => self.entries = entries,
            Ok(Response::Preview(preview)) => self.preview = Some(preview),
            Ok(Response::Changed(key, detail)) => {
                self.refresh();
                self.notice = Some((key, detail));
                return key == "hosts_backup_restored";
            }
        }
        false
    }

    pub fn show(&mut self, ui: &mut egui::Ui, lang: Language, checking: bool) {
        let t = |key| text(lang, key);
        ui.heading(t("hosts_backups"));
        if let Ok(path) = backups::directory() {
            ui.small(path.display().to_string());
        }
        if self.pending.is_some() || checking {
            ui.spinner();
            ui.label(t("hosts_backup_busy"));
            return;
        }
        if let Some(confirm) = self.confirm {
            self.confirmation(ui, lang, confirm);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(t("hosts_return"))
                .e2e(Control::CloseBackups)
                .clicked()
            {
                *self = Self::new(self.workers.clone());
            } else if ui
                .button(t("refresh"))
                .e2e(Control::RefreshBackups)
                .clicked()
            {
                self.refresh();
            } else if ui
                .button(t("hosts_backup_create"))
                .e2e(Control::CreateBackup)
                .clicked()
            {
                self.start(|| {
                    Ok(match backups::create()? {
                        None => Response::Changed("hosts_backup_created", String::new()),
                        Some(reason) => Response::Changed("hosts_backup_archive_only", reason),
                    })
                });
            }
        });
        if !self.active || self.pending.is_some() {
            return;
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some((key, detail)) = &self.notice {
            ui.colored_label(
                if *key == "hosts_backup_archive_only" {
                    app_material::warning()
                } else {
                    app_material::success()
                },
                t(key),
            );
            if !detail.is_empty() {
                ui.small(detail);
            }
        }
        if let Some(p) = &self.preview {
            ui.separator();
            ui.label(&p.entry.name);
            ui.small(format!(
                "{} SHA-256  {}",
                t("hosts_backup_current"),
                p.current_hash
            ));
            ui.small(format!(
                "{} SHA-256  {}",
                t("hosts_backup_selected"),
                p.backup_hash
            ));
            if p.entry.kind == Kind::Legacy {
                ui.colored_label(app_material::warning(), t("hosts_backup_warning"));
            }
            if let Some(err) = &p.invalid {
                ui.colored_label(app_material::error(), err);
            }
            if let Some(err) = &p.original_error {
                ui.colored_label(app_material::error(), err);
            }
            if p.current_hash == p.backup_hash {
                ui.label(t("hosts_backup_same"));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        p.current_hash != p.backup_hash
                            && p.invalid.is_none()
                            && p.original_error.is_none(),
                        egui::Button::new(t("hosts_backup_replace")),
                    )
                    .e2e(Control::ReviewRestore)
                    .clicked()
                {
                    self.confirm = Some(Confirmation::Restore);
                }
                if ui
                    .button(t("hosts_backup_remove"))
                    .e2e(Control::ReviewDelete)
                    .clicked()
                {
                    self.confirm = Some(Confirmation::Delete);
                }
            });
            egui::ScrollArea::both()
                .id_salt("backup_contents")
                .max_height(180.)
                .show(ui, |ui| {
                    ui.monospace(&p.text);
                });
        }
        ui.separator();
        if self.entries.is_empty() && self.error.is_none() {
            ui.label(t("hosts_backup_empty"));
        }
        let mut selected = None;
        egui::ScrollArea::vertical()
            .id_salt("backup_list")
            .show(ui, |ui| {
                for entry in &self.entries {
                    let key = match entry.kind {
                        Kind::Update => "hosts_backup_update",
                        Kind::Restore => "hosts_backup_restore",
                        Kind::Manual => "hosts_backup_manual",
                        Kind::Legacy => "hosts_backup_legacy",
                    };
                    ui.horizontal_wrapped(|ui| {
                        let response = ui.button(t("hosts_backup_preview"));
                        let response = match entry.kind {
                            Kind::Update => response.e2e(Control::PreviewRestore),
                            Kind::Manual => response.e2e(Control::PreviewManual),
                            _ => response,
                        };
                        if response.clicked() {
                            selected = Some(entry.clone());
                        }
                        ui.label(format!(
                            "{}   {}   {} B",
                            t(key),
                            crate::memory_automation::format_timestamp(entry.modified_ms),
                            entry.size
                        ));
                    });
                    ui.small(&entry.name);
                    ui.separator();
                }
            });
        if let Some(entry) = selected {
            self.start(move || Preview::load(entry).map(Response::Preview));
        }
    }

    fn confirmation(&mut self, ui: &mut egui::Ui, lang: Language, action: Confirmation) {
        let Some(p) = &self.preview else { return };
        let restore = action == Confirmation::Restore;
        let (message, label, cancel, confirm) = if restore {
            (
                "hosts_backup_confirm",
                "hosts_backup_replace",
                Control::CancelRestore,
                Control::ConfirmRestore,
            )
        } else {
            (
                "hosts_backup_destroy",
                "hosts_backup_remove",
                Control::CancelDelete,
                Control::ConfirmDelete,
            )
        };
        ui.colored_label(app_material::warning(), text(lang, message));
        ui.label(&p.entry.name);
        if restore {
            ui.label(p.target.display().to_string());
        }
        ui.small(format!("SHA-256  {}", p.backup_hash));
        if ui.button(text(lang, "cancel")).e2e(cancel).clicked() {
            self.confirm = None;
        } else if ui.button(text(lang, label)).e2e(confirm).clicked() {
            let plan = p.clone();
            self.start(move || {
                if restore {
                    Ok(Response::Changed("hosts_backup_restored", plan.restore()?))
                } else {
                    plan.delete()?;
                    Ok(Response::Changed("hosts_backup_deleted", String::new()))
                }
            });
        }
    }
}
