use crate::{hosts, loading, material_card, platform, UnifiedApp};
use eframe::egui;

impl UnifiedApp {
    pub(super) fn show_hosts(&mut self, ui: &mut egui::Ui) {
        ui.heading("Hosts mappings");
        ui.label("Review GitHub host mappings before changing the system Hosts file.");
        ui.hyperlink(hosts::SOURCE_URL);
        ui.add_space(10.0);
        if !cfg!(windows) && platform::curl_executable().is_none() {
            ui.colored_label(
                app_material::warning(),
                "Install curl to download the Hosts source.",
            );
        }
        if ui
            .add_enabled(
                self.pending_hosts_preview.is_none()
                    && self.pending_hosts_apply.is_none()
                    && (cfg!(windows) || platform::curl_executable().is_some()),
                egui::Button::new("Download and preview"),
            )
            .clicked()
        {
            self.fetch_hosts_preview();
        }
        if self.pending_hosts_preview.is_some() {
            loading(ui, "Downloading and validating Hosts mappings...");
        }
        if self.pending_hosts_apply.is_some() {
            loading(ui, "Updating Hosts and refreshing DNS...");
        }
        if let Some(result) = &self.hosts_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        if !cfg!(windows) {
            material_card(ui, self.theme, |ui| {
                ui.strong("Managed block integrity");
                ui.label("Check whether the OSXUtility GitHub mapping block still matches a saved fingerprint.");
                if ui
                    .add_enabled(
                        self.pending_hosts_integrity.is_none()
                            && self.pending_hosts_apply.is_none()
                            && self.pending_hosts_preview.is_none()
                            && !self.confirm_hosts_apply,
                        egui::Button::new("Check integrity"),
                    )
                    .clicked()
                {
                    self.start_hosts_integrity_check();
                }
                if self.pending_hosts_integrity.is_some() {
                    loading(ui, "Checking /etc/hosts integrity...");
                }
                if let Some(error) = &self.hosts_integrity_error {
                    ui.colored_label(app_material::error(), error);
                }
                if let Some(report) = &self.hosts_integrity_report {
                    let color = match report.status {
                        hosts::IntegrityStatus::Intact => app_material::success(),
                        hosts::IntegrityStatus::NotManaged => app_material::primary(),
                        hosts::IntegrityStatus::Changed
                        | hosts::IntegrityStatus::InvalidMarkers
                        | hosts::IntegrityStatus::MissingFingerprint => app_material::warning(),
                    };
                    ui.colored_label(color, report.status.label());
                }
            });
            ui.add_space(8.0);
        }
        let Some(preview) = &self.hosts_preview else {
            return;
        };
        let applied = preview.applied.len();
        let conflicts = preview.conflicts.len();
        let replaced = preview.replaced.len();
        ui.add_space(12.0);
        material_card(ui, self.theme, |ui| {
            ui.strong("Proposed change");
            ui.label(format!("{applied} mappings to apply · {conflicts} conflicts skipped · {replaced} old managed mappings replaced"));
            ui.small(format!("Target: {}", preview.hosts_path));
            ui.small(format!("Source SHA-256: {}", preview.source_hash));
            if !preview.conflicts.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    "Existing unmanaged mappings take precedence:",
                );
                for conflict in preview.conflicts.iter().take(10) {
                    ui.small(format!(
                        "{}: {} → {} (skipped)",
                        conflict.hostname, conflict.existing_address, conflict.proposed_address
                    ));
                }
            }
        });
        ui.add_space(8.0);
        if cfg!(target_os = "linux") && platform::pkexec_executable().is_none() {
            ui.label("Install pkexec and a desktop authorization agent to enable Hosts writes.");
        } else if ui
            .add_enabled(
                (applied > 0 || replaced > 0)
                    && self.pending_hosts_apply.is_none()
                    && self.pending_hosts_integrity.is_none()
                    && self.pending_hosts_preview.is_none(),
                egui::Button::new("Apply mappings"),
            )
            .clicked()
        {
            self.confirm_hosts_apply = true;
        }
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in preview.applied.iter().take(500) {
                ui.monospace(format!("{} {}", entry.address, entry.hostname));
            }
            if applied > 500 {
                ui.label(format!("Showing first 500 of {applied} mappings."));
            }
        });
    }

    pub(super) fn show_hosts_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_hosts_apply {
            return;
        }
        let mut open = true;
        egui::Window::new("Confirm Hosts update")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                if let Some(preview) = &self.hosts_preview {
                    ui.label(format!(
                        "Write {} mappings to {}?",
                        preview.applied.len(),
                        preview.hosts_path
                    ));
                }
                ui.label("A backup is created before writing. Administrator access is required.");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_hosts_apply = false;
                    }
                    if ui
                        .add_enabled(
                            self.pending_hosts_integrity.is_none(),
                            egui::Button::new("Apply"),
                        )
                        .clicked()
                    {
                        self.apply_hosts_preview();
                        self.confirm_hosts_apply = false;
                    }
                });
            });
        if !open {
            self.confirm_hosts_apply = false;
        }
    }
}
