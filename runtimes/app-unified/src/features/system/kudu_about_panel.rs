use crate::material_card;
use app_material::ThemeMode;
use eframe::egui;

const UPSTREAM_COMMIT: &str = "f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9";
const UPSTREAM_REPOSITORY: &str = "https://github.com/adventdevinc/kudu";
const UPSTREAM_COMMIT_URL: &str =
    "https://github.com/adventdevinc/kudu/commit/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9";
const UPSTREAM_ABOUT_PAGE: &str = "https://github.com/adventdevinc/kudu/blob/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9/src/renderer/src/pages/AboutPage.tsx";
const UPSTREAM_PACKAGE_MANIFEST: &str = "https://github.com/adventdevinc/kudu/blob/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9/package.json";
const UPSTREAM_LICENSE: &str =
    "https://github.com/adventdevinc/kudu/blob/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9/LICENSE";
const LOCAL_LICENSE_COPY: &str = "LICENSES/third-party/Kudu-MIT.txt";

pub fn show(ui: &mut egui::Ui, theme: ThemeMode, language: crate::language::Language) {
    let text = |key| crate::language::text(language, key);
    material_card(ui, theme, |ui| {
        ui.heading(text("kudu_about_title"));
        ui.label(text("kudu_about_description"));
        ui.add_space(12.0);

        egui::Grid::new("unified_kudu_about_metadata")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                metadata_row(ui, text("kudu_about_product"), "Kudu");
                metadata_row(ui, text("kudu_about_version"), "3.8.0");
                metadata_row(
                    ui,
                    text("kudu_about_license"),
                    text("kudu_about_mit_open_source"),
                );
            });

        ui.add_space(16.0);
        ui.strong(text("kudu_about_sources"));
        ui.hyperlink_to(text("kudu_about_repository"), UPSTREAM_REPOSITORY);
        ui.hyperlink_to(text("kudu_about_source_commit"), UPSTREAM_COMMIT_URL);
        ui.hyperlink_to(text("kudu_about_about_page"), UPSTREAM_ABOUT_PAGE);
        ui.hyperlink_to(
            text("kudu_about_package_manifest"),
            UPSTREAM_PACKAGE_MANIFEST,
        );
        ui.hyperlink_to(text("kudu_about_upstream_license"), UPSTREAM_LICENSE);
        ui.label(text("kudu_about_local_license").replace("{path}", LOCAL_LICENSE_COPY));
        ui.label(text("kudu_about_reference_commit").replace("{commit}", UPSTREAM_COMMIT));
    });
}

fn metadata_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.weak(label);
    ui.label(value);
    ui.end_row();
}
