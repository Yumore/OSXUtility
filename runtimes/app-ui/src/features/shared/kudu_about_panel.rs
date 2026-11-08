use eframe::egui;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct AboutMetadata {
    product_name: &'static str,
    version: &'static str,
    license: &'static str,
}

const ABOUT_METADATA: AboutMetadata = AboutMetadata {
    product_name: "Kudu",
    version: "3.8.0",
    license: "MIT 许可证 · 开源",
};

const UPSTREAM_REPOSITORY: &str = "https://github.com/adventdevinc/kudu";
const UPSTREAM_COMMIT: &str = "f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9";
const UPSTREAM_COMMIT_URL: &str =
    "https://github.com/adventdevinc/kudu/commit/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9";
const UPSTREAM_ABOUT_PAGE: &str = "https://github.com/adventdevinc/kudu/blob/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9/src/renderer/src/pages/AboutPage.tsx";
const UPSTREAM_PACKAGE_MANIFEST: &str = "https://github.com/adventdevinc/kudu/blob/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9/package.json";
const UPSTREAM_LICENSE: &str =
    "https://github.com/adventdevinc/kudu/blob/f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9/LICENSE";
const LOCAL_LICENSE_COPY: &str = "licenses/third-party/Kudu-MIT.txt";

pub fn show(ui: &mut egui::Ui) {
    ui.label("上游工具的只读产品信息与来源。");
    ui.add_space(12.0);

    egui::Frame::group(ui.style()).show(ui, |ui| {
        egui::Grid::new("kudu_about_metadata")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                metadata_row(ui, "产品名称", ABOUT_METADATA.product_name);
                metadata_row(ui, "上游版本", ABOUT_METADATA.version);
                metadata_row(ui, "许可证", ABOUT_METADATA.license);
            });
    });

    ui.add_space(16.0);
    ui.strong("可追溯来源");
    ui.hyperlink_to("Kudu 上游仓库", UPSTREAM_REPOSITORY);
    ui.hyperlink_to("上游源码提交", UPSTREAM_COMMIT_URL);
    ui.hyperlink_to("上游 AboutPage.tsx", UPSTREAM_ABOUT_PAGE);
    ui.hyperlink_to("上游 package.json", UPSTREAM_PACKAGE_MANIFEST);
    ui.hyperlink_to("MIT 许可证全文", UPSTREAM_LICENSE);
    ui.label(format!("本地许可证副本：{LOCAL_LICENSE_COPY}"));
    ui.label(format!(
        "Rust 移植参考的固定上游提交：{UPSTREAM_COMMIT}"
    ));
}

fn metadata_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.weak(label);
    ui.label(value);
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_matches_the_vendored_upstream_manifest() {
        assert_eq!(ABOUT_METADATA.product_name, "Kudu");
        assert_eq!(ABOUT_METADATA.version, "3.8.0");
        assert_eq!(ABOUT_METADATA.license, "MIT 许可证 · 开源");
    }

    #[test]
    fn attribution_points_to_vendored_sources_and_upstream_license() {
        assert!(UPSTREAM_REPOSITORY.starts_with("https://github.com/adventdevinc/kudu"));
        assert!(UPSTREAM_COMMIT_URL.ends_with(UPSTREAM_COMMIT));
        assert!(UPSTREAM_ABOUT_PAGE.contains(UPSTREAM_COMMIT));
        assert!(UPSTREAM_ABOUT_PAGE.ends_with("/src/renderer/src/pages/AboutPage.tsx"));
        assert!(UPSTREAM_PACKAGE_MANIFEST.contains(UPSTREAM_COMMIT));
        assert!(UPSTREAM_PACKAGE_MANIFEST.ends_with("/package.json"));
        assert!(UPSTREAM_LICENSE.contains(UPSTREAM_COMMIT));
        assert!(UPSTREAM_LICENSE.ends_with("/LICENSE"));
        assert_eq!(LOCAL_LICENSE_COPY, "licenses/third-party/Kudu-MIT.txt");
    }
}
