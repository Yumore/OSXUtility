use crate::{loading, material_card, UnifiedApp};
use eframe::egui;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum CleanupTab {
    LargeFiles,
    Duplicates,
    EmptyFolders,
}

impl UnifiedApp {
    pub(super) fn show_cleanup(&mut self, ui: &mut egui::Ui) {
        ui.heading("Cleanup");
        ui.label("Inspect files in a chosen folder. Scanning does not remove files.");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.cleanup_tab, CleanupTab::LargeFiles, "Large files");
            ui.selectable_value(&mut self.cleanup_tab, CleanupTab::Duplicates, "Duplicates");
            ui.selectable_value(
                &mut self.cleanup_tab,
                CleanupTab::EmptyFolders,
                "Empty folders",
            );
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label("Folder");
            ui.add(
                egui::TextEdit::singleline(&mut self.cleanup_path)
                    .hint_text("Absolute folder path"),
            );
        });
        let cleanup_busy = self.cleanup_busy();
        ui.horizontal(|ui| match self.cleanup_tab {
            CleanupTab::LargeFiles => {
                ui.label("Minimum size (MiB)");
                ui.add(
                    egui::TextEdit::singleline(&mut self.cleanup_minimum_mb).desired_width(100.0),
                );
                if ui
                    .add_enabled(!cleanup_busy, egui::Button::new("Scan large files"))
                    .clicked()
                {
                    self.start_large_file_scan();
                }
            }
            CleanupTab::Duplicates => {
                ui.label("Minimum size (MiB)");
                ui.add(
                    egui::TextEdit::singleline(&mut self.duplicate_minimum_mb).desired_width(100.0),
                );
                if ui
                    .add_enabled(!cleanup_busy, egui::Button::new("Find duplicates"))
                    .clicked()
                {
                    self.start_duplicate_scan();
                }
            }
            CleanupTab::EmptyFolders => {
                if ui
                    .add_enabled(!cleanup_busy, egui::Button::new("Find empty folders"))
                    .clicked()
                {
                    self.start_empty_folder_scan();
                }
            }
        });
        match self.cleanup_tab {
            CleanupTab::LargeFiles => self.show_large_files(ui),
            CleanupTab::Duplicates => self.show_duplicates(ui),
            CleanupTab::EmptyFolders => self.show_empty_folders(ui),
        }
    }

    fn show_empty_folders(&mut self, ui: &mut egui::Ui) {
        if self.pending_empty_folder_scan.is_some() {
            loading(ui, "Scanning empty folders...");
        }
        if let Some(error) = &self.empty_folder_error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(report) = &self.empty_folder_report else {
            return;
        };
        ui.add_space(12.0);
        ui.label(format!("{} empty folders", report.total_count));
        if report.skipped_directories > 0 {
            ui.colored_label(
                app_material::warning(),
                format!(
                    "{} unreadable entries or folders skipped",
                    report.skipped_directories
                ),
            );
        }
        if report.folders.len() < report.total_count {
            ui.small(format!("Showing first {} folders", report.folders.len()));
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for folder in &report.folders {
                material_card(ui, self.theme, |ui| {
                    ui.strong(folder.file_name().unwrap_or_default().to_string_lossy());
                    ui.small(folder.display().to_string());
                });
                ui.add_space(8.0);
            }
        });
    }

    fn show_large_files(&mut self, ui: &mut egui::Ui) {
        if self.pending_cleanup_scan.is_some() {
            loading(ui, "Scanning large files...");
        }
        if let Some(error) = &self.cleanup_error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(report) = &self.cleanup_report else {
            return;
        };
        ui.add_space(12.0);
        let (total, unit) = if report.matching_bytes >= 1_073_741_824 {
            (report.matching_bytes as f64 / 1_073_741_824.0, "GiB")
        } else {
            (report.matching_bytes as f64 / 1_048_576.0, "MiB")
        };
        ui.label(format!(
            "{} matching files · {total:.1} {unit} total",
            report.matching_count
        ));
        if report.skipped_directories > 0 {
            ui.colored_label(
                app_material::warning(),
                format!("{} unreadable folders skipped", report.skipped_directories),
            );
        }
        if report.files.len() < report.matching_count {
            ui.label(format!("Showing the {} largest files", report.files.len()));
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for file in &report.files {
                material_card(ui, self.theme, |ui| {
                    ui.strong(file.path.file_name().unwrap_or_default().to_string_lossy());
                    ui.small(format!(
                        "{:.1} MiB · {}",
                        file.size as f64 / 1_048_576.0,
                        file.path.display()
                    ));
                });
                ui.add_space(8.0);
            }
        });
    }

    fn show_duplicates(&mut self, ui: &mut egui::Ui) {
        if self.pending_duplicate_scan.is_some() {
            loading(ui, "Hashing duplicate candidates...");
        }
        if let Some(error) = &self.duplicate_error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(report) = &self.duplicate_report else {
            return;
        };
        ui.add_space(12.0);
        ui.label(format!(
            "{} duplicate {} among {} matching files",
            report.total_groups,
            if report.total_groups == 1 {
                "group"
            } else {
                "groups"
            },
            report.scanned_files
        ));
        if report.groups.len() < report.total_groups {
            ui.label(format!(
                "Showing the {} largest groups",
                report.groups.len()
            ));
        }
        if report.skipped_directories > 0 || report.hash_failures > 0 {
            ui.colored_label(
                app_material::warning(),
                format!(
                    "{} unreadable folders · {} files could not be hashed",
                    report.skipped_directories, report.hash_failures
                ),
            );
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for group in &report.groups {
                material_card(ui, self.theme, |ui| {
                    ui.strong(format!(
                        "{} copies · {:.1} MiB potentially reclaimable",
                        group.files.len(),
                        group.reclaimable_bytes as f64 / 1_048_576.0
                    ));
                    for file in &group.files {
                        ui.small(file.path.display().to_string());
                    }
                });
                ui.add_space(8.0);
            }
        });
    }
}
