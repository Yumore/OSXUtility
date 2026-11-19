use crate::material_card;
use app_material::ThemeMode;
use eframe::egui;

const APP_ICON: &[u8] =
    include_bytes!("../../../../../OSXUtility/Assets.xcassets/AppIcon.appiconset/icon_128x128.png");
const REPOSITORY_URL: &str = "https://github.com/Yumore/OSXUtility";

pub(super) fn show(ui: &mut egui::Ui, theme: ThemeMode, language: crate::language::Language) {
    let icon = app_icon(ui.ctx());
    let (version, build) = version_and_build();
    let text = |key| crate::language::text(language, key);
    material_card(ui, theme, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            if let Some(icon) = &icon {
                ui.add(egui::Image::new((icon.id(), egui::vec2(128.0, 128.0))));
            }
            ui.add_space(12.0);
            ui.heading(text("about_title"));
            ui.label(
                text("about_version")
                    .replace("{version}", &version)
                    .replace("{build}", &build),
            );
            ui.add_space(16.0);
            ui.weak(text("about_created_by"));
            ui.label(egui::RichText::new("Nathaniel").strong());
            ui.add_space(12.0);
            ui.label(text("about_description"));
            ui.add_space(8.0);
            ui.hyperlink_to(text("about_github"), REPOSITORY_URL);
            ui.add_space(20.0);
            ui.weak(text("about_copyright").replace("{year}", copyright_year()));
        });
    });
}

fn version() -> &'static str {
    option_env!("OSXUTILITY_SHORT_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn build() -> &'static str {
    option_env!("OSXUTILITY_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn copyright_year() -> &'static str {
    option_env!("OSXUTILITY_COPYRIGHT_YEAR").unwrap_or("2026")
}

fn version_and_build() -> (String, String) {
    #[cfg(target_os = "macos")]
    if let Some(metadata) = packaged_version_and_build() {
        return metadata;
    }
    (version().to_owned(), build().to_owned())
}

#[cfg(target_os = "macos")]
fn packaged_version_and_build() -> Option<(String, String)> {
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = executable
        .ancestors()
        .find(|path| path.extension().and_then(|value| value.to_str()) == Some("app"))?
        .canonicalize()
        .ok()?;
    let info = crate::sparkle_installer::read_bundle_info(&bundle).ok()?;
    let version = crate::sparkle_installer::value(&info, "CFBundleShortVersionString")
        .filter(|value| !value.trim().is_empty())?
        .to_owned();
    let build = crate::sparkle_installer::value(&info, "CFBundleVersion")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(&version)
        .to_owned();
    Some((version, build))
}

fn app_icon(context: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::new("osxutility_about_app_icon");
    if let Some(texture) = context.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return Some(texture);
    }

    let image = image_capture::load_from_memory(APP_ICON).ok()?.into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    let texture = context.load_texture(
        "osxutility_about_app_icon",
        color_image,
        egui::TextureOptions::LINEAR,
    );
    context.data_mut(|data| data.insert_temp(id, texture.clone()));
    Some(texture)
}
