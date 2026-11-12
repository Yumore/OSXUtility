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
        ui.add(
            egui::TextEdit::singleline(&mut self.archive_path).hint_text(
                "Absolute ZIP, JAR, GZIP, BZIP2, XZ, LZIP, LZ4, ZSTD, BROTLI, SNAPPY, 7Z, ISO, TAR, TAR.GZ, TAR.BZ2, TBZ, TBZ2, TXZ, TZST, TAR.XZ, TAR.ZST, TAR.ZSTD, TAR.BR, or TAR.SZ path",
            ),
        );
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
    }

    fn show_archive_compression(&mut self, ui: &mut egui::Ui) {
        ui.heading("Create archive");
        ui.label("Choose a file or directory. Symbolic links are rejected.");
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
        ui.add(
            egui::TextEdit::singleline(&mut self.compression_path)
                .hint_text("Absolute file or directory path"),
        );
        if ui
            .add_enabled(
                self.pending_compression_preview.is_none()
                    && self.pending_compression.is_none()
                    && !self.compression_path.trim().is_empty(),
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
        let Some(preview) = &self.compression_preview else {
            return;
        };
        ui.add_space(12.0);
        material_card(ui, self.theme, |ui| {
            ui.strong(format!(
                "{} files · {:.1} MiB input",
                preview.file_count,
                preview.total_bytes as f64 / 1_048_576.0
            ));
            ui.small(format!("Output: {}", preview.output.display()));
        });
        ui.add_space(8.0);
        if ui
            .add_enabled(
                self.pending_compression.is_none(),
                egui::Button::new(format!("Create {}", preview.format.label())),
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
