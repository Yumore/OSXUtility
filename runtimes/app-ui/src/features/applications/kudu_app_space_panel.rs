use app_core::kudu_app_space::{build_app_space_entries, KuduAppSpaceEntry};
use app_core::kudu_system_cleaner::{KuduAppSpaceInstalledProgram, KuduSystemCleanTargetResult};
use crate::responsive_layout;
use eframe::egui::{self, RichText};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KuduAppSpaceSort {
    #[default]
    CacheSize,
    InstalledSize,
    Name,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum KuduAppSpaceAction {
    #[default]
    None,
    OpenUninstaller(String),
}

pub struct KuduAppSpacePanelState<'a> {
    pub programs: &'a [KuduAppSpaceInstalledProgram],
    pub targets: &'a mut [KuduSystemCleanTargetResult],
    pub inventory_available: bool,
    pub inventory_scan_error_count: usize,
    pub inventory_omitted_count: usize,
    pub search: &'a mut String,
    pub sort: &'a mut KuduAppSpaceSort,
    pub selected_entry_key: &'a mut String,
}

pub fn show(ui: &mut egui::Ui, state: KuduAppSpacePanelState<'_>) -> (bool, KuduAppSpaceAction) {
    let KuduAppSpacePanelState {
        programs,
        targets,
        inventory_available,
        inventory_scan_error_count,
        inventory_omitted_count,
        search,
        sort,
        selected_entry_key,
    } = state;
    let mut changed_selection = false;
    ui.label("汇总已安装应用及其应用、浏览器、游戏和 GPU 缓存；缓存批量选择仍会在下方逐项复核。");
    if !inventory_available {
        ui.colored_label(
            crate::material::error(),
            "已安装软件清单不可用；当前仅显示可识别的缓存归属。",
        );
    } else if inventory_scan_error_count > 0 || inventory_omitted_count > 0 {
        ui.label(format!(
            "软件清单部分可用：{} 项注册表读取失败，{} 个条目因上限未列出。",
            inventory_scan_error_count, inventory_omitted_count
        ));
    }
    responsive_layout::field_row(ui, |ui| {
        responsive_layout::field_group(ui, "搜索", 210.0, |ui, width| {
            ui.add(
                egui::TextEdit::singleline(search)
                    .hint_text("搜索应用或缓存名称")
                    .desired_width(width.min(260.0)),
            );
        });
        responsive_layout::field_group(ui, "排序", 120.0, |ui, width| {
            egui::ComboBox::from_id_source("kudu_app_space_sort")
                .width(width.min(170.0))
                .selected_text(match sort {
                    KuduAppSpaceSort::CacheSize => "按缓存大小",
                    KuduAppSpaceSort::InstalledSize => "按安装占用",
                    KuduAppSpaceSort::Name => "按名称",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(sort, KuduAppSpaceSort::CacheSize, "按缓存大小");
                    ui.selectable_value(sort, KuduAppSpaceSort::InstalledSize, "按安装占用");
                    ui.selectable_value(sort, KuduAppSpaceSort::Name, "按名称");
                });
        });
    });

    let mut entries = build_app_space_entries(programs, targets);
    if !search.trim().is_empty() {
        let needle = search.trim().to_lowercase();
        entries.retain(|entry| {
            entry.name.to_lowercase().contains(&needle)
                || entry.publisher.to_lowercase().contains(&needle)
        });
    }
    match sort {
        KuduAppSpaceSort::CacheSize => entries.sort_by_key(|entry| {
            (
                std::cmp::Reverse(entry.cache_bytes),
                entry.name.to_lowercase(),
            )
        }),
        KuduAppSpaceSort::InstalledSize => entries.sort_by_key(|entry| {
            (
                entry.installed_size_bytes.is_none(),
                std::cmp::Reverse(entry.installed_size_bytes.unwrap_or_default()),
                entry.name.to_lowercase(),
            )
        }),
        KuduAppSpaceSort::Name => entries.sort_by_key(|entry| entry.name.to_lowercase()),
    }

    if entries.is_empty() {
        ui.label(if search.trim().is_empty() {
            "扫描结果中没有应用缓存候选。"
        } else {
            "没有匹配的应用或缓存。"
        });
        return (false, KuduAppSpaceAction::None);
    }
    if !entries
        .iter()
        .any(|entry| entry_key(entry) == *selected_entry_key)
    {
        *selected_entry_key = entries.first().map(entry_key).unwrap_or_default();
    }
    let mut action = KuduAppSpaceAction::None;
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .show(ui, |ui| {
            for entry in &entries {
                changed_selection |= show_entry(ui, targets, entry, selected_entry_key);
            }
        });
    if let Some(selected) = entries
        .iter()
        .find(|entry| entry_key(entry) == *selected_entry_key)
    {
        ui.group(|ui| {
            ui.strong(&selected.name);
            if !selected.publisher.is_empty() {
                ui.label(&selected.publisher);
            } else if !selected.installed_program {
                ui.label("缓存规则归属；未匹配到唯一的已安装软件记录。");
            }
            ui.horizontal(|ui| {
                ui.label(format!(
                    "安装占用：{}",
                    selected
                        .installed_size_bytes
                        .map(format_bytes)
                        .unwrap_or_else(|| "未报告".to_owned())
                ));
                ui.label(format!(
                    "缓存：{} · {} 项",
                    format_bytes(selected.cache_bytes),
                    selected.item_count
                ));
            });
            if selected.installed_program && ui.button("前往软件卸载管理").clicked() {
                action = KuduAppSpaceAction::OpenUninstaller(selected.name.clone());
            }
        });
    }
    (changed_selection, action)
}

fn entry_key(entry: &KuduAppSpaceEntry) -> String {
    format!(
        "{}\u{1f}{}",
        entry.name.to_lowercase(),
        entry.publisher.to_lowercase()
    )
}

fn show_entry(
    ui: &mut egui::Ui,
    targets: &mut [KuduSystemCleanTargetResult],
    entry: &KuduAppSpaceEntry,
    selected_entry_key: &mut String,
) -> bool {
    let all_selected = !entry.target_indices.is_empty()
        && entry
            .target_indices
            .iter()
            .all(|&index| targets[index].items.iter().all(|item| item.selected));
    let selected_count = entry
        .target_indices
        .iter()
        .flat_map(|&index| &targets[index].items)
        .filter(|item| item.selected)
        .count();
    let mut select = all_selected;
    let mut changed = false;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !entry.target_indices.is_empty(),
                egui::Checkbox::new(&mut select, ""),
            )
            .changed()
        {
            for &index in &entry.target_indices {
                for item in &mut targets[index].items {
                    item.selected = select;
                }
            }
            changed = true;
        }
        if ui
            .selectable_label(
                *selected_entry_key == entry_key(entry),
                RichText::new(&entry.name).strong(),
            )
            .clicked()
        {
            *selected_entry_key = entry_key(entry);
        }
        if !entry.publisher.is_empty() {
            ui.label(&entry.publisher);
        } else if entry.installed_program {
            ui.label("已安装");
        } else {
            ui.label("缓存规则");
        }
        ui.label(format!(
            "安装 {} · 缓存 {} · {} 项 · 已选 {}",
            entry
                .installed_size_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "未报告".to_owned()),
            format_bytes(entry.cache_bytes),
            entry.item_count,
            selected_count
        ));
    });
    changed
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::format_bytes;

    #[test]
    fn app_space_sizes_use_readable_binary_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1536), "1.5 KiB");
        assert_eq!(format_bytes(1024_u64.pow(3)), "1.0 GiB");
    }
}
