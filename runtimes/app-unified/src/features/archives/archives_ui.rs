use crate::gui_e2e::{Control, Target};
use crate::{archives, archives::CompressionFormat, loading, material_card, UnifiedApp};
use eframe::egui;
#[cfg(target_os = "macos")]
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ArchiveTab {
    Extract,
    Compress,
}

#[cfg(target_os = "macos")]
pub(super) struct ArchiveDefaultHandlerRegistration {
    next_index: usize,
    registered: usize,
    failures: Vec<&'static str>,
    pending: Option<Receiver<bool>>,
}

#[cfg(target_os = "macos")]
pub(super) struct ArchiveDefaultHandlerReport {
    registered: usize,
    failures: Vec<&'static str>,
}

#[cfg(target_os = "macos")]
impl ArchiveDefaultHandlerRegistration {
    fn new() -> Self {
        Self {
            next_index: 0,
            registered: 0,
            failures: Vec::new(),
            pending: None,
        }
    }
}

impl UnifiedApp {
    #[cfg(target_os = "macos")]
    pub(super) fn update_archive_default_handler(&mut self, context: &egui::Context) {
        let Some(mut registration) = self.archive_default_handler.take() else {
            return;
        };

        if let Some(receiver) = registration.pending.take() {
            match receiver.try_recv() {
                Ok(true) => {
                    registration.registered += 1;
                    registration.next_index += 1;
                }
                Ok(false) | Err(TryRecvError::Disconnected) => {
                    registration.failures.push(
                        archives::default_handler_macos::ARCHIVE_TYPES[registration.next_index]
                            .label,
                    );
                    registration.next_index = archives::default_handler_macos::ARCHIVE_TYPES.len();
                }
                Err(TryRecvError::Empty) => {
                    registration.pending = Some(receiver);
                    self.archive_default_handler = Some(registration);
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
            }
        }

        while registration.next_index < archives::default_handler_macos::ARCHIVE_TYPES.len() {
            let archive_type =
                archives::default_handler_macos::ARCHIVE_TYPES[registration.next_index];
            match archives::default_handler_macos::request_default_handler(archive_type.identifier)
            {
                Ok(None) => registration.next_index += 1,
                Ok(Some(receiver)) => {
                    registration.pending = Some(receiver);
                    break;
                }
                Err(archives::default_handler_macos::DefaultHandlerError::UnknownContentType) => {
                    registration.failures.push(archive_type.label);
                    registration.next_index += 1;
                }
                Err(
                    archives::default_handler_macos::DefaultHandlerError::MainThreadUnavailable,
                ) => {
                    registration.failures.push(archive_type.label);
                    registration.next_index = archives::default_handler_macos::ARCHIVE_TYPES.len();
                    break;
                }
            }
        }

        if registration.next_index >= archives::default_handler_macos::ARCHIVE_TYPES.len() {
            self.archive_default_handler_report = Some(ArchiveDefaultHandlerReport {
                registered: registration.registered,
                failures: registration.failures,
            });
        } else {
            self.archive_default_handler = Some(registration);
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    pub(super) fn show_archives(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.heading(crate::language::text(language, "archives_title"));
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.archive_tab,
                ArchiveTab::Extract,
                crate::language::text(language, "archives_tab_extract"),
            )
            .e2e(Control::ExtractTab);
            ui.selectable_value(
                &mut self.archive_tab,
                ArchiveTab::Compress,
                crate::language::text(language, "archives_tab_compress"),
            )
            .e2e(Control::CompressTab);
        });
        ui.add_space(8.0);
        match self.archive_tab {
            ArchiveTab::Extract => self.show_archive_extraction(ui, language),
            ArchiveTab::Compress => self.show_archive_compression(ui, language),
        }
    }

    fn show_archive_extraction(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.heading(crate::language::text(language, "archives_extract_heading"));
        ui.label(crate::language::text(
            language,
            "archives_extract_description",
        ));
        #[cfg(target_os = "macos")]
        {
            let registration_busy = self.archive_default_handler.is_some();
            let operations_busy = self.pending_archive_preview.is_some()
                || self.pending_archive_extract.is_some()
                || self.pending_compression_preview.is_some()
                || self.pending_compression.is_some();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !registration_busy && !operations_busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "archives_set_default_handler",
                        )),
                    )
                    .clicked()
                {
                    self.archive_default_handler_report = None;
                    self.archive_default_handler = Some(ArchiveDefaultHandlerRegistration::new());
                }
                if let Some(registration) = &self.archive_default_handler {
                    loading(
                        ui,
                        crate::language::text(language, "archives_default_handler_waiting"),
                    );
                    ui.small(
                        crate::language::text(language, "archives_default_handler_progress")
                            .replace("{done}", &registration.next_index.to_string())
                            .replace(
                                "{total}",
                                &archives::default_handler_macos::ARCHIVE_TYPES
                                    .len()
                                    .to_string(),
                            ),
                    );
                }
            });
            if let Some(report) = &self.archive_default_handler_report {
                if report.failures.is_empty() {
                    ui.colored_label(
                        app_material::success(),
                        crate::language::text(language, "archives_default_handler_complete"),
                    );
                } else {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, "archives_default_handler_partial")
                            .replace("{count}", &report.registered.to_string())
                            .replace("{formats}", &report.failures.join(", ")),
                    );
                }
            }
        }
        #[cfg(target_os = "macos")]
        let pending_finder_archives = crate::finder_uninstall::pending_archive_paths_count();
        #[cfg(target_os = "macos")]
        if pending_finder_archives > 0 {
            ui.horizontal(|ui| {
                ui.label(
                    crate::language::text(language, "archives_pending_finder_files")
                        .replace("{}", &pending_finder_archives.to_string()),
                );
                if ui
                    .add_enabled(
                        self.pending_archive_preview.is_none()
                            && self.pending_archive_extract.is_none(),
                        egui::Button::new(crate::language::text(
                            language,
                            "archives_open_next_finder_file",
                        )),
                    )
                    .clicked()
                {
                    self.open_finder_archive_when_idle = true;
                }
            });
        }
        let mut archive_path_changed = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_archive_preview.is_none()
                        && self.pending_archive_extract.is_none(),
                    egui::Button::new(crate::language::text(language, "archives_choose_archive")),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.clear_archive_password();
                    self.archive_path = path.to_string_lossy().into_owned();
                    self.inspect_archive();
                }
            }
            let path_width = ui.available_width();
            archive_path_changed = ui
                .add_enabled(
                    self.pending_archive_preview.is_none()
                        && self.pending_archive_extract.is_none(),
                    egui::TextEdit::singleline(&mut self.archive_path)
                        .desired_width(path_width)
                        .hint_text(crate::language::text(
                            language,
                            "archives_archive_path_hint",
                        )),
                )
                .e2e(Control::ZipPath)
                .changed();
        });
        if archive_path_changed {
            self.clear_archive_password();
            self.archive_preview = None;
            self.archive_notice = None;
            self.confirm_archive_extract = false;
        }
        let archive_path_lowercase = self.archive_path.trim().to_ascii_lowercase();
        if [".rar", ".zip", ".zipx", ".jar"]
            .iter()
            .any(|extension| archive_path_lowercase.ends_with(extension))
        {
            ui.small(crate::language::text(language, "archives_password_label"));
            let password_changed = ui
                .add_enabled(
                    self.pending_archive_preview.is_none()
                        && self.pending_archive_extract.is_none(),
                    egui::TextEdit::singleline(&mut *self.archive_password)
                        .password(true)
                        .hint_text(crate::language::text(language, "archives_password_hint")),
                )
                .changed();
            if password_changed {
                self.archive_preview = None;
                self.archive_notice = None;
                self.confirm_archive_extract = false;
            }
        }
        if ui
            .add_enabled(
                self.pending_archive_preview.is_none()
                    && self.pending_archive_extract.is_none()
                    && !self.archive_path.trim().is_empty(),
                egui::Button::new(crate::language::text(language, "archives_preview_archive")),
            )
            .e2e(Control::PreviewZip)
            .clicked()
        {
            self.inspect_archive();
        }
        if self.pending_archive_preview.is_some() {
            loading(
                ui,
                crate::language::text(language, "archives_inspecting_entries"),
            );
        }
        if self.pending_archive_extract.is_some() {
            show_operation_progress(
                ui,
                self.archive_extract_progress.as_ref(),
                self.archive_extract_cancel.as_ref(),
                language,
                "archives_cancel_extraction",
            );
        }
        if let Some(result) = &self.archive_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(
                        app_material::success(),
                        localized_archive_message(language, message),
                    );
                }
                Err(message) => {
                    ui.colored_label(
                        app_material::error(),
                        localized_archive_message(language, message),
                    );
                }
            }
        }
        let Some(preview) = &self.archive_preview else {
            return;
        };
        if preview.has_zip_aes_encryption() {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "archives_zip_aes_security_notice"),
            );
        }
        if preview.requires_password && self.archive_password.is_empty() {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "archives_password_required"),
            );
        }
        ui.add_space(12.0);
        material_card(ui, self.theme, |ui| {
            ui.strong(
                crate::language::text(language, "archives_entries_declared")
                    .replace("{count}", &preview.entries.len().to_string())
                    .replace(
                        "{size}",
                        &format!("{:.1}", preview.declared_bytes as f64 / 1_048_576.0),
                    ),
            );
            ui.small(format!(
                "{}{}",
                crate::language::text(language, "archives_output_prefix"),
                preview.output_dir.display()
            ));
        });
        let choose_parent = ui
            .add_enabled(
                self.pending_archive_extract.is_none(),
                egui::Button::new(crate::language::text(language, "archives_choose_parent")),
            )
            .clicked();
        ui.add_space(8.0);
        if ui
            .add_enabled(
                self.pending_archive_extract.is_none()
                    && (!preview.requires_password || !self.archive_password.is_empty()),
                egui::Button::new(crate::language::text(
                    language,
                    "archives_extract_new_folder",
                )),
            )
            .e2e(Control::Extract)
            .clicked()
        {
            self.confirm_archive_extract = true;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in preview.entries.iter().take(500) {
                ui.monospace(entry);
            }
            if preview.entries.len() > 500 {
                ui.label(
                    crate::language::text(language, "archives_showing_first_entries")
                        .replace("{total}", &preview.entries.len().to_string()),
                );
            }
        });
        if choose_parent {
            if let Some(parent) = rfd::FileDialog::new().pick_folder() {
                let result = self
                    .archive_preview
                    .as_mut()
                    .ok_or_else(|| {
                        crate::language::text(language, "archives_preview_unavailable").to_owned()
                    })
                    .and_then(|preview| archives::set_extraction_parent(preview, &parent));
                self.archive_notice = Some(
                    result.map(|()| format!("Extraction folder set under {}", parent.display())),
                );
                self.confirm_archive_extract = false;
            }
        }
    }

    fn show_archive_compression(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.heading(crate::language::text(language, "archives_compress_heading"));
        ui.label(crate::language::text(
            language,
            "archives_compress_description",
        ));
        ui.horizontal(|ui| {
            let enabled =
                self.pending_compression_preview.is_none() && self.pending_compression.is_none();
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(crate::language::text(language, "archives_add_files")),
                )
                .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                    add_compression_inputs(self, paths);
                }
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(crate::language::text(language, "archives_add_folders")),
                )
                .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                    add_compression_inputs(self, paths);
                }
            }
            if ui
                .add_enabled(
                    enabled && !self.compression_inputs.is_empty(),
                    egui::Button::new(crate::language::text(language, "archives_clear_selection")),
                )
                .clicked()
            {
                self.compression_inputs.clear();
                reset_compression_preview(self);
            }
        });
        if self.compression_inputs.is_empty() {
            let changed = ui
                .add_enabled(
                    self.pending_compression_preview.is_none()
                        && self.pending_compression.is_none(),
                    egui::TextEdit::singleline(&mut self.compression_path)
                        .hint_text(crate::language::text(language, "archives_input_path_hint")),
                )
                .e2e(Control::InputPath)
                .changed();
            if changed {
                reset_compression_preview(self);
            }
        } else {
            ui.label(
                crate::language::text(language, "archives_inputs_selected")
                    .replace("{count}", &self.compression_inputs.len().to_string()),
            );
            egui::ScrollArea::vertical()
                .max_height(96.0)
                .show(ui, |ui| {
                    for path in &self.compression_inputs {
                        ui.monospace(path.display().to_string());
                    }
                });
        }
        let mut changed = false;
        ui.add_enabled_ui(
            self.pending_compression_preview.is_none() && self.pending_compression.is_none(),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::language::text(language, "archives_format"));
                    changed |= ui
                        .selectable_value(
                            &mut self.compression_format,
                            CompressionFormat::Zip,
                            "ZIP",
                        )
                        .changed();
                    changed |= ui
                        .selectable_value(
                            &mut self.compression_format,
                            CompressionFormat::TarGz,
                            "TAR.GZ",
                        )
                        .changed();
                });
            },
        );
        if changed {
            self.compression_preview = None;
            self.compression_notice = None;
            self.confirm_compression = false;
        }
        if ui
            .add_enabled(
                self.pending_compression_preview.is_none()
                    && self.pending_compression.is_none()
                    && (!self.compression_inputs.is_empty()
                        || !self.compression_path.trim().is_empty()),
                egui::Button::new(crate::language::text(language, "archives_preview_input")),
            )
            .e2e(Control::PreviewInput)
            .clicked()
        {
            self.inspect_compression_input();
        }
        if self.pending_compression_preview.is_some() {
            loading(
                ui,
                crate::language::text(language, "archives_inspecting_compression_input"),
            );
        }
        if self.pending_compression.is_some() {
            show_operation_progress(
                ui,
                self.compression_progress.as_ref(),
                self.compression_cancel.as_ref(),
                language,
                "archives_cancel_compression",
            );
        }
        if let Some(result) = &self.compression_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(
                        app_material::success(),
                        localized_archive_message(language, message),
                    );
                }
                Err(message) => {
                    ui.colored_label(
                        app_material::error(),
                        localized_archive_message(language, message),
                    );
                }
            }
        }
        let Some((file_count, total_bytes, output, format, source_count)) =
            self.compression_preview.as_ref().map(|preview| {
                (
                    preview.file_count,
                    preview.total_bytes,
                    preview.output.clone(),
                    preview.format,
                    preview.sources.len(),
                )
            })
        else {
            return;
        };
        ui.add_space(12.0);
        material_card(ui, self.theme, |ui| {
            ui.strong(
                crate::language::text(language, "archives_compression_summary")
                    .replace("{files}", &file_count.to_string())
                    .replace(
                        "{size}",
                        &format!("{:.1}", total_bytes as f64 / 1_048_576.0),
                    )
                    .replace("{roots}", &source_count.to_string()),
            );
            ui.small(format!(
                "{}{}",
                crate::language::text(language, "archives_output_prefix"),
                output.display()
            ));
        });
        if ui
            .add_enabled(
                self.pending_compression.is_none(),
                egui::Button::new(crate::language::text(language, "archives_choose_output")),
            )
            .clicked()
        {
            let suggested_name = output
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("archive.{}", format.label().to_ascii_lowercase()));
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(&suggested_name)
                .save_file()
            {
                let result = self
                    .compression_preview
                    .as_mut()
                    .ok_or_else(|| {
                        crate::language::text(language, "archives_compression_preview_unavailable")
                            .to_owned()
                    })
                    .and_then(|preview| archives::set_compression_output(preview, &path));
                self.compression_notice =
                    Some(result.map(|()| format!("Archive output set to {}", path.display())));
                self.confirm_compression = false;
            }
        }
        ui.add_space(8.0);
        if ui
            .add_enabled(
                self.pending_compression.is_none(),
                egui::Button::new(format!(
                    "{} {}",
                    crate::language::text(language, "archives_create_format"),
                    format.label()
                )),
            )
            .e2e(Control::Create)
            .clicked()
        {
            self.confirm_compression = true;
        }
    }

    pub(super) fn show_archive_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_archive_extract {
            return;
        }
        let language = self.preferences.language;
        let mut open = true;
        egui::Window::new(crate::language::text(
            language,
            "archives_confirm_extract_title",
        ))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            if let Some(preview) = &self.archive_preview {
                ui.label(
                    crate::language::text(language, "archives_confirm_extract_question")
                        .replace("{count}", &preview.entries.len().to_string())
                        .replace("{path}", &preview.output_dir.display().to_string()),
                );
            }
            ui.label(crate::language::text(
                language,
                "archives_confirm_extract_note",
            ));
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(language, "cancel"))
                    .clicked()
                {
                    self.confirm_archive_extract = false;
                }
                if ui
                    .button(crate::language::text(language, "archives_extract_button"))
                    .e2e(Control::ConfirmExtract)
                    .clicked()
                {
                    self.extract_archive();
                    self.confirm_archive_extract = false;
                }
            });
        });
        if !open {
            self.confirm_archive_extract = false;
        }
    }

    pub(super) fn show_compression_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_compression {
            return;
        }
        let language = self.preferences.language;
        let mut open = true;
        egui::Window::new(crate::language::text(
            language,
            "archives_confirm_compress_title",
        ))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            if let Some(preview) = &self.compression_preview {
                ui.label(
                    crate::language::text(language, "archives_confirm_compress_question")
                        .replace("{count}", &preview.file_count.to_string())
                        .replace("{path}", &preview.output.display().to_string()),
                );
            }
            ui.label(crate::language::text(
                language,
                "archives_confirm_compress_note",
            ));
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(language, "cancel"))
                    .e2e(Control::CancelCreate)
                    .clicked()
                {
                    self.confirm_compression = false;
                }
                if ui
                    .button(crate::language::text(language, "archives_create_archive"))
                    .e2e(Control::ConfirmCreate)
                    .clicked()
                {
                    self.compress_input();
                    self.confirm_compression = false;
                }
            });
        });
        if !open {
            self.confirm_compression = false;
        }
    }
}

fn add_compression_inputs(app: &mut UnifiedApp, paths: Vec<std::path::PathBuf>) {
    app.compression_inputs.extend(paths);
    app.compression_path.clear();
    reset_compression_preview(app);
}

fn reset_compression_preview(app: &mut UnifiedApp) {
    app.compression_preview = None;
    app.compression_notice = None;
    app.confirm_compression = false;
}

fn localized_archive_message(language: crate::language::Language, message: &str) -> String {
    let exact_messages = [
        (
            "Preparing archive extraction...",
            "archives_progress_prepare_extract",
        ),
        (
            "Preparing archive compression...",
            "archives_progress_prepare_compress",
        ),
        ("Extracting archive...", "archives_progress_extract"),
        ("Compressing archive...", "archives_progress_compress"),
        ("Finishing operation...", "archives_progress_finish"),
        (
            "Cancellation requested...",
            "archives_cancellation_requested",
        ),
        (
            "Archive creation cancelled by user.",
            "archives_error_compression_cancelled",
        ),
        (
            "Operation cancelled by user.",
            "archives_error_operation_cancelled",
        ),
        (
            "Archive contents changed since preview; preview it again.",
            "archives_error_extract_preview_changed",
        ),
        (
            "RAR entry continues in another volume, but the volume set is incomplete.",
            "archives_error_rar_split_volume",
        ),
        (
            "Select the first RAR volume to preview the archive.",
            "archives_error_rar_first_volume",
        ),
        (
            "RAR volume is missing; keep every part in the same folder.",
            "archives_error_rar_missing_volume",
        ),
        (
            "RAR volume set contains an unexpected extra part.",
            "archives_error_rar_extra_volume",
        ),
        (
            "RAR volume set has too many parts.",
            "archives_error_rar_volume_count",
        ),
        (
            "RAR volume set contains an incompatible part.",
            "archives_error_rar_volume_mismatch",
        ),
        (
            "RAR volume numbers are missing or out of order.",
            "archives_error_rar_volume_order",
        ),
        (
            "RAR volume is not a regular file.",
            "archives_error_rar_volume_not_file",
        ),
        (
            "RAR volume set exceeds the 1 TiB input limit.",
            "archives_error_rar_volume_size",
        ),
        (
            "RAR volume is outside the selected archive folder.",
            "archives_error_rar_volume_folder",
        ),
        (
            "RAR archive requires a password.",
            "archives_error_rar_password_required",
        ),
        (
            "RAR password is incorrect or archive data is corrupt.",
            "archives_error_rar_password_incorrect",
        ),
        (
            "Choose an existing ZIP, ZIPX, JAR, RAR, WIM, ESD, AAR, GZIP, BZIP2, XZ, LZIP, LZ4, ZSTD, BROTLI, SNAPPY, 7Z, ISO, TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST, TAR.BR, or TAR.SZ file.",
            "archives_error_choose_supported_archive",
        ),
        (
            "Only ZIP, ZIPX, JAR, RAR, WIM, ESD, AAR, GZIP, BZIP2, XZ, LZIP, LZ4, ZSTD, BROTLI, SNAPPY, 7Z, ISO, TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST, TAR.BR, and TAR.SZ archives are supported.",
            "archives_error_unsupported_archive_format",
        ),
        (
            "Apple Archive extraction is available only on macOS.",
            "archives_error_aar_macos_only",
        ),
        (
            "Apple Archive support is unavailable on this macOS version.",
            "archives_error_aar_runtime_unavailable",
        ),
        (
            "Could not open Apple Archive input stream.",
            "archives_error_aar_open_stream",
        ),
        (
            "Could not decode Apple Archive compression.",
            "archives_error_aar_decode",
        ),
        (
            "Apple Archive stream is closed.",
            "archives_error_aar_stream_closed",
        ),
        (
            "Apple Archive stream returned an invalid header.",
            "archives_error_aar_header",
        ),
        (
            "Apple Archive source path contains a NUL byte.",
            "archives_error_aar_source_path",
        ),
        (
            "Apple Archive contains an unsafe path.",
            "archives_error_aar_unsafe_path",
        ),
        (
            "Apple Archive stream is invalid or unsupported.",
            "archives_error_aar_stream",
        ),
        (
            "Apple Archive contents changed since preview.",
            "archives_error_aar_changed",
        ),
        (
            "Apple Archive contains a link or special file.",
            "archives_error_aar_link",
        ),
        (
            "Apple Archive format contains an unsupported entry.",
            "archives_error_aar_entry",
        ),
        (
            "Apple Archive exceeds the safety limit.",
            "archives_error_aar_limit",
        ),
        (
            "Apple Archive contains conflicting file and directory paths.",
            "archives_error_aar_path_conflict",
        ),
        (
            "Could not write Apple Archive output file.",
            "archives_error_aar_write",
        ),
        (
            "Apple Archive preview data is missing; preview the archive again.",
            "archives_error_aar_missing_preview",
        ),
        (
            "ZIP archive requires a password.",
            "archives_error_zip_password_required",
        ),
        (
            "ZIP AES entry has no payload to authenticate.",
            "archives_error_zip_aes_empty_payload",
        ),
        (
            "ZIP password is incorrect or archive data is corrupt.",
            "archives_error_zip_password_incorrect",
        ),
        (
            "ZIP entry uses unsupported legacy ZipCrypto encryption.",
            "archives_error_zip_legacy_crypto",
        ),
        (
            "ZIP entry uses an unsupported compression method.",
            "archives_error_zip_method",
        ),
        (
            "RAR entry filename cannot be represented safely as Unicode.",
            "archives_error_rar_name_encoding",
        ),
        (
            "RAR archive contents changed since preview.",
            "archives_error_rar_changed",
        ),
        (
            "Multi-part WIM images are not supported.",
            "archives_error_wim_multivolume",
        ),
        (
            "WIM archive contains more than 64 images.",
            "archives_error_wim_images_limit",
        ),
        (
            "WIM archive contains no images.",
            "archives_error_wim_no_images",
        ),
        (
            "WIM archive uses an unsupported compression chunk size.",
            "archives_error_wim_chunk_size",
        ),
        (
            "WIM archive resource table exceeds the safety limit.",
            "archives_error_wim_resource_limit",
        ),
        (
            "WIM metadata exceeds the safety limit.",
            "archives_error_wim_metadata_limit",
        ),
        (
            "WIM archive contains a resource outside the file.",
            "archives_error_wim_resource_bounds",
        ),
        (
            "WIM archive contains named alternate data streams.",
            "archives_error_wim_named_streams",
        ),
        (
            "WIM archive contains conflicting file and directory paths.",
            "archives_error_wim_path_conflict",
        ),
        (
            "WIM archive contents changed since preview.",
            "archives_error_wim_changed",
        ),
        (
            "WIM preview data is missing; preview the archive again.",
            "archives_error_wim_missing_preview",
        ),
        (
            "WIM archive references missing file data.",
            "archives_error_wim_missing_stream",
        ),
        (
            "WIM entry has an unsafe path.",
            "archives_error_wim_unsafe_path",
        ),
        (
            "RAR archive contains a directory with unexpected data.",
            "archives_error_rar_directory_data",
        ),
        (
            "Archive has too many entries.",
            "archives_error_entry_limit",
        ),
        (
            "Archive expands beyond the 100 GiB limit.",
            "archives_error_size_limit",
        ),
        (
            "RAR archive entries changed since preview.",
            "archives_error_rar_changed",
        ),
        (
            "Compression input changed since preview; preview it again.",
            "archives_error_compress_preview_changed",
        ),
        (
            "Extraction folder parent changed since preview.",
            "archives_error_extract_parent_changed",
        ),
        (
            "Archive output folder changed since preview.",
            "archives_error_output_folder_changed",
        ),
        (
            "Extraction folder already exists; preview again.",
            "archives_error_extract_target_exists",
        ),
        (
            "Archive output already exists; choose another name.",
            "archives_error_output_exists",
        ),
        (
            "The selected archive output already exists.",
            "archives_error_output_exists",
        ),
        (
            "Choose an existing extraction folder.",
            "archives_error_choose_existing_extract_folder",
        ),
        (
            "Choose an existing output folder.",
            "archives_error_choose_existing_output_folder",
        ),
        (
            "Choose at least one file or directory to compress.",
            "archives_error_empty_compression_inputs",
        ),
        ("Archive exceeded 100 GiB.", "archives_error_size_limit"),
    ];
    if let Some((_, key)) = exact_messages
        .iter()
        .find(|(candidate, _)| *candidate == message)
    {
        return crate::language::text(language, key).to_owned();
    }

    let prefixes = [
        ("Extracting ", "archives_progress_extract_entry_prefix"),
        ("Creating ", "archives_progress_create_output_prefix"),
        ("Compressing ", "archives_progress_compress_entry_prefix"),
        (
            "Adding directory ",
            "archives_progress_add_directory_prefix",
        ),
        (
            "Extraction folder set under ",
            "archives_notice_parent_set_prefix",
        ),
        (
            "Archive output set to ",
            "archives_notice_output_set_prefix",
        ),
        (
            "Could not open the extraction folder: ",
            "archives_error_open_extract_folder_prefix",
        ),
        (
            "Could not open the output folder: ",
            "archives_error_open_output_folder_prefix",
        ),
        (
            "RAR archive contains a link or redirection: ",
            "archives_error_rar_link",
        ),
        (
            "RAR archive contains a special filesystem entry: ",
            "archives_error_rar_special",
        ),
        (
            "WIM archive contains a reparse point: ",
            "archives_error_wim_reparse_prefix",
        ),
        (
            "WIM entry has an unsafe path: ",
            "archives_error_wim_unsafe_path_prefix",
        ),
        (
            "WIM archive contains a duplicate path: ",
            "archives_error_wim_duplicate_path_prefix",
        ),
        (
            "Apple Archive contains an unsafe path: ",
            "archives_error_aar_unsafe_path_prefix",
        ),
        (
            "Apple Archive contains a duplicate path: ",
            "archives_error_aar_duplicate_path_prefix",
        ),
        (
            "Could not create Apple Archive output file: ",
            "archives_error_aar_create_file_prefix",
        ),
        (
            "Could not flush Apple Archive output file: ",
            "archives_error_aar_flush_prefix",
        ),
        (
            "Could not inspect Apple Archive output directory: ",
            "archives_error_aar_inspect_directory_prefix",
        ),
        (
            "Apple Archive output path is not a directory: ",
            "archives_error_aar_not_directory_prefix",
        ),
        (
            "Could not create Apple Archive output directory: ",
            "archives_error_aar_create_directory_prefix",
        ),
        (
            "WIM extraction path is not a directory: ",
            "archives_error_wim_not_directory_prefix",
        ),
        (
            "Could not inspect WIM extraction directory: ",
            "archives_error_wim_inspect_prefix",
        ),
        (
            "Could not create WIM extraction directory: ",
            "archives_error_wim_create_directory_prefix",
        ),
        (
            "Could not create WIM output file: ",
            "archives_error_wim_create_file_prefix",
        ),
        (
            "Could not flush WIM output file: ",
            "archives_error_wim_flush_file_prefix",
        ),
        (
            "Could not inspect WIM archive: ",
            "archives_error_wim_inspect_archive_prefix",
        ),
        (
            "WIM archive references missing file data: ",
            "archives_error_wim_missing_stream_prefix",
        ),
        (
            "WIM metadata contains unsupported data: ",
            "archives_error_wim_metadata_prefix",
        ),
        (
            "Could not continue WIM extraction: ",
            "archives_error_wim_continue_prefix",
        ),
        (
            "Could not read WIM archive: ",
            "archives_error_wim_read_prefix",
        ),
        (
            "Could not extract WIM file ",
            "archives_error_wim_extract_prefix",
        ),
        (
            "RAR entry has an unsafe path: ",
            "archives_error_entry_unsafe_prefix",
        ),
        (
            "Archive contains a duplicate path: ",
            "archives_error_duplicate_entry_prefix",
        ),
        (
            "Could not decode RAR entry name: ",
            "archives_error_decode_rar_name_prefix",
        ),
        (
            "Could not read RAR archive: ",
            "archives_error_read_rar_prefix",
        ),
        (
            "Could not read ZIP entry: ",
            "archives_error_read_zip_entry_prefix",
        ),
        (
            "Could not extract RAR archive: ",
            "archives_error_extract_rar_prefix",
        ),
        (
            "Archive extraction cancelled. Partial output may remain in ",
            "archives_notice_extract_cancelled_prefix",
        ),
    ];
    for (prefix, key) in prefixes {
        if let Some(detail) = message.strip_prefix(prefix) {
            return format!("{}{detail}", crate::language::text(language, key));
        }
    }

    if let Some(detail) = message.strip_prefix("Extracted ") {
        if let Some((count, output)) = detail.split_once(" entries to ") {
            return crate::language::text(language, "archives_notice_extracted_prefix")
                .replace("{count}", count)
                + output;
        }
    }
    if let Some(detail) = message.strip_prefix("Compressed ") {
        if let Some((count, output)) = detail.split_once(" files to ") {
            return crate::language::text(language, "archives_notice_compressed_prefix")
                .replace("{count}", count)
                + output;
        }
    }
    if let Some((error, output)) = message.rsplit_once(" Partial output may remain in ") {
        return format!(
            "{} {}{output}",
            localized_archive_message(language, error),
            crate::language::text(language, "archives_notice_partial_output_suffix")
        );
    }
    message.to_owned()
}

fn show_operation_progress(
    ui: &mut egui::Ui,
    progress: Option<&archives::SharedProgress>,
    cancel: Option<&archives::CancellationToken>,
    language: crate::language::Language,
    cancel_key: &str,
) {
    let current = progress
        .map(|progress| {
            progress
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        })
        .unwrap_or_default();
    if let Some(fraction) = current.fraction {
        ui.add(egui::ProgressBar::new(fraction).show_percentage());
    } else {
        loading(ui, &localized_archive_message(language, &current.message));
    }
    let mut cancel_clicked = false;
    ui.horizontal(|ui| {
        if !current.message.is_empty() && current.fraction.is_some() {
            ui.label(localized_archive_message(language, &current.message));
        }
        if let Some(cancel) = cancel {
            let cancelled = cancel.is_cancelled();
            if ui
                .add_enabled(
                    !cancelled,
                    egui::Button::new(if cancelled {
                        crate::language::text(language, "archives_cancelling")
                    } else {
                        crate::language::text(language, cancel_key)
                    }),
                )
                .clicked()
            {
                cancel_clicked = true;
                cancel.cancel();
            }
        }
    });
    if cancel_clicked {
        if let Some(progress) = progress {
            progress
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .message = "Cancellation requested...".to_owned();
        }
    }
}
