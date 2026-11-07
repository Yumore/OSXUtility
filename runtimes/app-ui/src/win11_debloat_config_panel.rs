use app_core::win11_debloat::{
    Win11DebloatConfigCategory, Win11DebloatConfigCategorySummary, MAX_WIN11_DEBLOAT_CONFIG_BYTES,
};
use eframe::egui::{self, Context, Id};
use std::io::Read;
use std::path::Path;

const DIALOG_STATE_ID: &str = "win11-debloat-config-transfer-dialog";

#[derive(Clone, Debug)]
enum TransferKind {
    Import(String),
    Export,
}

#[derive(Clone, Debug)]
struct CategoryChoice {
    summary: Win11DebloatConfigCategorySummary,
    selected: bool,
}

#[derive(Clone, Debug)]
struct DialogState {
    kind: TransferKind,
    categories: Vec<CategoryChoice>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConfigTransferAction {
    Import {
        json: String,
        categories: Vec<Win11DebloatConfigCategory>,
    },
    Export {
        categories: Vec<Win11DebloatConfigCategory>,
    },
}

pub fn begin_import(
    context: &Context,
    json: String,
    summaries: Vec<Win11DebloatConfigCategorySummary>,
) {
    context.data_mut(|data| {
        data.insert_temp(
            Id::new(DIALOG_STATE_ID),
            DialogState {
                kind: TransferKind::Import(json),
                categories: summaries
                    .into_iter()
                    .map(|summary| CategoryChoice {
                        selected: summary.enabled,
                        summary,
                    })
                    .collect(),
            },
        );
    });
}

pub fn begin_export(context: &Context, summaries: Vec<Win11DebloatConfigCategorySummary>) {
    context.data_mut(|data| {
        data.insert_temp(
            Id::new(DIALOG_STATE_ID),
            DialogState {
                kind: TransferKind::Export,
                categories: summaries
                    .into_iter()
                    .map(|summary| CategoryChoice {
                        selected: summary.enabled,
                        summary,
                    })
                    .collect(),
            },
        );
    });
}

pub fn show(context: &Context) -> Option<ConfigTransferAction> {
    let mut state = context.data(|data| data.get_temp::<DialogState>(Id::new(DIALOG_STATE_ID)))?;
    if context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        context.data_mut(|data| data.remove::<DialogState>(Id::new(DIALOG_STATE_ID)));
        return None;
    }
    let (title, prompt, action_label) = match &state.kind {
        TransferKind::Import(_) => (
            "导入配置",
            "选择要导入的设置类别；导入后可以继续检查和调整待应用方案。",
            "导入设置",
        ),
        TransferKind::Export => (
            "导出配置",
            "选择要写入 JSON 配置文件的当前方案类别。",
            "导出设置",
        ),
    };
    let screen_rect = context.screen_rect();
    egui::Area::new(Id::new(DIALOG_STATE_ID).with("backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen_rect.min)
        .movable(false)
        .show(context, |ui| {
            ui.set_min_size(screen_rect.size());
            ui.painter()
                .rect_filled(screen_rect, 0.0, egui::Color32::from_black_alpha(72));
            let _ = ui.interact(
                screen_rect,
                Id::new(DIALOG_STATE_ID).with("backdrop-blocker"),
                egui::Sense::click_and_drag(),
            );
        });
    let mut open = true;
    let mut confirmed = false;
    let mut cancelled = false;
    egui::Window::new(title)
        .id(Id::new(DIALOG_STATE_ID).with("window"))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.label(prompt);
            ui.add_space(8.0);
            for choice in &mut state.categories {
                ui.vertical(|ui| {
                    ui.add_enabled_ui(choice.summary.enabled, |ui| {
                        ui.checkbox(&mut choice.selected, choice.summary.category.label());
                    });
                    ui.indent(choice.summary.category.label(), |ui| {
                        ui.label(&choice.summary.detail);
                    });
                    ui.add_space(6.0);
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                confirmed = ui.button(action_label).clicked();
                cancelled = ui.button("取消").clicked();
            });
            if !state
                .categories
                .iter()
                .any(|choice| choice.selected && choice.summary.enabled)
            {
                ui.colored_label(
                    crate::material::warning(),
                    "至少选择一个可用类别。",
                );
            }
        });

    if !open || cancelled {
        context.data_mut(|data| data.remove::<DialogState>(Id::new(DIALOG_STATE_ID)));
        return None;
    }
    if !confirmed {
        context.data_mut(|data| data.insert_temp(Id::new(DIALOG_STATE_ID), state));
        return None;
    }
    let categories = state
        .categories
        .iter()
        .filter(|choice| choice.summary.enabled && choice.selected)
        .map(|choice| choice.summary.category)
        .collect::<Vec<_>>();
    if categories.is_empty() {
        context.data_mut(|data| data.insert_temp(Id::new(DIALOG_STATE_ID), state));
        return None;
    }
    context.data_mut(|data| data.remove::<DialogState>(Id::new(DIALOG_STATE_ID)));
    match state.kind {
        TransferKind::Import(json) => Some(ConfigTransferAction::Import { json, categories }),
        TransferKind::Export => Some(ConfigTransferAction::Export { categories }),
    }
}

pub fn read_import_file(path: &Path) -> Result<String, String> {
    validate_json_path(path)?;
    let file = std::fs::File::open(path)
        .map_err(|error| format!("打开 Win11Debloat 配置文件失败：{error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("读取 Win11Debloat 配置文件信息失败：{error}"))?;
    validate_import_metadata(metadata.is_file(), metadata.len())?;
    read_bounded_config(file)
}

fn read_bounded_config(reader: impl Read) -> Result<String, String> {
    let limit = MAX_WIN11_DEBLOAT_CONFIG_BYTES;
    let mut contents = String::new();
    reader
        .take((limit + 1) as u64)
        .read_to_string(&mut contents)
        .map_err(|error| format!("读取 Win11Debloat 配置失败：{error}"))?;
    if contents.len() > limit {
        return Err("Win11Debloat 配置不能超过 4 MiB。".to_owned());
    }
    Ok(contents)
}

pub fn write_export_file(path: &Path, json: &str) -> Result<(), String> {
    validate_json_path(path)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent_metadata =
        std::fs::metadata(parent).map_err(|error| format!("读取导出目录失败：{error}"))?;
    if !parent_metadata.is_dir() {
        return Err("Win11Debloat 配置导出目录不是文件夹。".to_owned());
    }
    if let Ok(metadata) = std::fs::metadata(path) {
        if !metadata.is_file() {
            return Err("Win11Debloat 配置导出目标不是普通文件。".to_owned());
        }
    }
    std::fs::write(path, json.as_bytes())
        .map_err(|error| format!("导出 Win11Debloat 配置失败：{error}"))
}

fn validate_json_path(path: &Path) -> Result<(), String> {
    if path.file_name().map_or(true, |name| name.is_empty()) {
        return Err("Win11Debloat 配置路径必须指向一个文件。".to_owned());
    }
    if !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return Err("Win11Debloat 配置文件必须使用 .json 扩展名。".to_owned());
    }
    Ok(())
}

fn validate_import_metadata(is_file: bool, length: u64) -> Result<(), String> {
    if !is_file || length > MAX_WIN11_DEBLOAT_CONFIG_BYTES as u64 {
        return Err("Win11Debloat 配置必须是 4 MiB 内的普通文件。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{read_bounded_config, validate_import_metadata, validate_json_path};
    use std::io::Cursor;
    use std::path::Path;

    #[test]
    fn json_path_validation_requires_a_filename_and_json_extension() {
        assert!(validate_json_path(Path::new("settings.JSON")).is_ok());
        assert!(validate_json_path(Path::new("settings.txt")).is_err());
        assert!(validate_json_path(Path::new("settings")).is_err());
        assert!(validate_json_path(Path::new("")).is_err());
    }

    #[test]
    fn import_path_metadata_requires_a_small_regular_file() {
        assert!(validate_import_metadata(true, 64).is_ok());
        assert!(validate_import_metadata(false, 64).is_err());
        assert!(
            validate_import_metadata(true, super::MAX_WIN11_DEBLOAT_CONFIG_BYTES as u64 + 1)
                .is_err()
        );
    }

    #[test]
    fn import_reader_enforces_the_size_limit_even_if_the_file_grows_after_metadata_check() {
        let maximum = super::MAX_WIN11_DEBLOAT_CONFIG_BYTES;
        assert_eq!(
            read_bounded_config(Cursor::new(vec![b'a'; maximum]))
                .unwrap()
                .len(),
            maximum
        );
        assert!(read_bounded_config(Cursor::new(vec![b'a'; maximum + 1])).is_err());
    }
}
