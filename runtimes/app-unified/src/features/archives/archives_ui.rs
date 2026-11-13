use crate::{archives, archives::CompressionFormat, loading, material_card, UnifiedApp};
use eframe::egui;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ArchiveTab {
    Extract,
    Compress,
}

impl UnifiedApp {
    pub(super) fn show_archives(&mut self, ui: &mut egui::Ui) {
        ui.heading("Archives");
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.archive_tab,
                ArchiveTab::Extract,
                "Extract archive",
            );
            ui.selectable_value(
                &mut self.archive_tab,
                ArchiveTab::Compress,
                "Create archive",
            );
        });
        ui.add_space(8.0);
        match self.archive_tab {
            ArchiveTab::Extract => self.show_archive_extraction(ui),
            ArchiveTab::Compress => self.show_archive_compression(ui),
        }
    }

    fn show_archive_extraction(&mut self, ui: &mut egui::Ui) {
        ui.heading("Archive extraction");
        ui.label(
            "Inspect ZIP, JAR, GZIP, BZIP2, XZ, LZIP, LZ4, ZSTD, BROTLI, SNAPPY, 7Z, ISO, TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST, TAR.BR, or TAR.SZ contents before extracting into a new folder beside the archive.",
        );
        let mut archive_path_changed = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_archive_preview.is_none()
                        && self.pending_archive_extract.is_none(),
                    egui::Button::new("Choose archive…"),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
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
                        .hint_text("Absolute archive path"),
                )
                .changed();
        });
        if archive_path_changed {
            self.archive_preview = None;
            self.archive_notice = None;
            self.confirm_archive_extract = false;
        }
        if ui
            .add_enabled(
                self.pending_archive_preview.is_none()
                    && self.pending_archive_extract.is_none()
                    && !self.archive_path.trim().is_empty(),
                egui::Button::new("Preview archive"),
            )
            .clicked()
        {
            self.inspect_archive();
        }
        if self.pending_archive_preview.is_some() {
            loading(ui, "Inspecting archive entries...");
        }
        if self.pending_archive_extract.is_some() {
            show_operation_progress(
                ui,
                self.archive_extract_progress.as_ref(),
                self.archive_extract_cancel.as_ref(),
                "Cancel extraction",
            );
        }
        if let Some(result) = &self.archive_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        let Some(preview) = &self.archive_preview else {
            return;
        };
        ui.add_space(12.0);
        material_card(ui, self.theme, |ui| {
            ui.strong(format!(
                "{} entries · {:.1} MiB declared",
                preview.entries.len(),
                preview.declared_bytes as f64 / 1_048_576.0
            ));
            ui.small(format!("Output: {}", preview.output_dir.display()));
        });
        let choose_parent = ui
            .add_enabled(
                self.pending_archive_extract.is_none(),
                egui::Button::new("Choose parent folder…"),
            )
            .clicked();
        ui.add_space(8.0);
        if ui
            .add_enabled(
                self.pending_archive_extract.is_none(),
                egui::Button::new("Extract to new folder"),
            )
            .clicked()
        {
            self.confirm_archive_extract = true;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in preview.entries.iter().take(500) {
                ui.monospace(entry);
            }
            if preview.entries.len() > 500 {
                ui.label(format!(
                    "Showing first 500 of {} entries.",
                    preview.entries.len()
                ));
            }
        });
        if choose_parent {
            if let Some(parent) = rfd::FileDialog::new().pick_folder() {
                let result = self
                    .archive_preview
                    .as_mut()
                    .ok_or_else(|| "Archive preview is no longer available.".to_owned())
                    .and_then(|preview| archives::set_extraction_parent(preview, &parent));
                self.archive_notice = Some(
                    result.map(|()| format!("Extraction folder set under {}", parent.display())),
                );
                self.confirm_archive_extract = false;
            }
        }
    }

    fn show_archive_compression(&mut self, ui: &mut egui::Ui) {
        ui.heading("Create archive");
        ui.label("Choose files or folders. Symbolic links and duplicate archive entry names are rejected.");
        ui.horizontal(|ui| {
            let enabled =
                self.pending_compression_preview.is_none() && self.pending_compression.is_none();
            if ui
                .add_enabled(enabled, egui::Button::new("Add files…"))
                .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                    add_compression_inputs(self, paths);
                }
            }
            if ui
                .add_enabled(enabled, egui::Button::new("Add folders…"))
                .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                    add_compression_inputs(self, paths);
                }
            }
            if ui
                .add_enabled(
                    enabled && !self.compression_inputs.is_empty(),
                    egui::Button::new("Clear selection"),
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
                        .hint_text("Absolute file or directory path"),
                )
                .changed();
            if changed {
                reset_compression_preview(self);
            }
        } else {
            ui.label(format!(
                "{} inputs selected:",
                self.compression_inputs.len()
            ));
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
                    ui.label("Format:");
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
                egui::Button::new("Preview input"),
            )
            .clicked()
        {
            self.inspect_compression_input();
        }
        if self.pending_compression_preview.is_some() {
            loading(ui, "Inspecting compression input...");
        }
        if self.pending_compression.is_some() {
            show_operation_progress(
                ui,
                self.compression_progress.as_ref(),
                self.compression_cancel.as_ref(),
                "Cancel compression",
            );
        }
        if let Some(result) = &self.compression_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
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
            ui.strong(format!(
                "{} files · {:.1} MiB input · {} selected roots",
                file_count,
                total_bytes as f64 / 1_048_576.0,
                source_count
            ));
            ui.small(format!("Output: {}", output.display()));
        });
        if ui
            .add_enabled(
                self.pending_compression.is_none(),
                egui::Button::new("Choose output location…"),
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
                    .ok_or_else(|| "Compression preview is no longer available.".to_owned())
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
                egui::Button::new(format!("Create {}", format.label())),
            )
            .clicked()
        {
            self.confirm_compression = true;
        }
    }

    pub(super) fn show_archive_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_archive_extract {
            return;
        }
        let mut open = true;
        egui::Window::new("Confirm archive extraction")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                if let Some(preview) = &self.archive_preview {
                    ui.label(format!(
                        "Extract {} entries to {}?",
                        preview.entries.len(),
                        preview.output_dir.display()
                    ));
                }
                ui.label(
                    "A new output folder will be created. Existing files are not overwritten.",
                );
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_archive_extract = false;
                    }
                    if ui.button("Extract").clicked() {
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
        let mut open = true;
        egui::Window::new("Confirm archive compression")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                if let Some(preview) = &self.compression_preview {
                    ui.label(format!(
                        "Compress {} files to {}?",
                        preview.file_count,
                        preview.output.display()
                    ));
                }
                ui.label("A new archive file will be created. Existing files are not overwritten.");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_compression = false;
                    }
                    if ui.button("Create archive").clicked() {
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

fn show_operation_progress(
    ui: &mut egui::Ui,
    progress: Option<&archives::SharedProgress>,
    cancel: Option<&archives::CancellationToken>,
    cancel_label: &str,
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
        loading(ui, &current.message);
    }
    let mut cancel_clicked = false;
    ui.horizontal(|ui| {
        if !current.message.is_empty() && current.fraction.is_some() {
            ui.label(&current.message);
        }
        if let Some(cancel) = cancel {
            let cancelled = cancel.is_cancelled();
            if ui
                .add_enabled(
                    !cancelled,
                    egui::Button::new(if cancelled {
                        "Cancelling..."
                    } else {
                        cancel_label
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
