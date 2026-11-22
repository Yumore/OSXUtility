use crate::language::{self, Language};
use crate::menu_bar_settings::MenuBarSettings;
use crate::monitoring::{self, Snapshot};
use crate::tray_event_dispatcher;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

/// Gap between top-level metric groups in the menu bar title. Two plain ASCII
/// spaces keep groups distinguishable without the loose gaps produced by the
/// previous three-space separator; ASCII avoids font fallback differences in
/// NSStatusItem titles.
const METRIC_SEPARATOR: &str = "  ";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuBarAction {
    OpenApplication,
    PurgeMemory,
    QuitApplication,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PurgeStatus {
    Completed,
    Failed,
    CoolingDown,
}

pub struct MenuBarTray {
    icon: TrayIcon,
    menu: Menu,
    open_item_id: MenuId,
    purge_item_id: MenuId,
    quit_item_id: MenuId,
    open_item: MenuItem,
    quit_item: MenuItem,
    memory_summary_item: MenuItem,
    memory_detail_item: MenuItem,
    memory_swap_item: MenuItem,
    process_header_item: MenuItem,
    process_items: Vec<MenuItem>,
    process_labels: Vec<String>,
    purge_item: MenuItem,
    purge_status_item: MenuItem,
    quit_label_key: &'static str,
    last_title: String,
    visibility_attempted: Option<bool>,
    visibility_error: Option<String>,
}

impl MenuBarTray {
    pub fn install(language: Language) -> Result<Self, String> {
        Self::install_with_quit_label(language, "menu_bar_quit_application")
    }

    pub fn install_background(language: Language) -> Result<Self, String> {
        Self::install_with_quit_label(language, "menu_bar_quit_monitor")
    }

    fn install_with_quit_label(
        language: Language,
        quit_label_key: &'static str,
    ) -> Result<Self, String> {
        let menu = Menu::new();
        let open_item = MenuItem::new(
            language::text(language, "menu_bar_open_application"),
            true,
            None,
        );
        let memory_separator = PredefinedMenuItem::separator();
        let memory_summary_item = MenuItem::new(
            language::text(language, "menu_bar_memory_unavailable"),
            false,
            None,
        );
        let memory_detail_item = MenuItem::new("", false, None);
        let memory_swap_item = MenuItem::new("", false, None);
        let process_header_item = MenuItem::new(
            language::text(language, "menu_bar_top_memory_processes"),
            false,
            None,
        );
        let process_items = Vec::new();
        let purge_separator = PredefinedMenuItem::separator();
        let purge_item =
            MenuItem::new(language::text(language, "automation_purge_now"), true, None);
        let purge_status_item = MenuItem::new("", false, None);
        let quit_separator = PredefinedMenuItem::separator();
        let quit_item = MenuItem::new(language::text(language, quit_label_key), true, None);
        let mut items: Vec<&dyn tray_icon::menu::IsMenuItem> = vec![
            &open_item,
            &memory_separator,
            &memory_summary_item,
            &memory_detail_item,
            &memory_swap_item,
            &process_header_item,
        ];
        items.extend([
            &purge_separator as &dyn tray_icon::menu::IsMenuItem,
            &purge_item,
            &purge_status_item,
            &quit_separator,
            &quit_item,
        ]);
        menu.append_items(&items)
            .map_err(|error| format!("Could not create the menu bar menu: {error}"))?;

        let initial_title = initial_menu_bar_title();
        let icon = TrayIconBuilder::new()
            .with_title(&initial_title)
            .with_tooltip("OSXUtility system monitor")
            .with_menu(Box::new(menu.clone()))
            .build()
            .map_err(|error| format!("Could not create the macOS menu bar item: {error}"))?;

        Ok(Self {
            icon,
            menu,
            open_item_id: open_item.id().clone(),
            purge_item_id: purge_item.id().clone(),
            quit_item_id: quit_item.id().clone(),
            open_item,
            quit_item,
            memory_summary_item,
            memory_detail_item,
            memory_swap_item,
            process_header_item,
            process_items,
            process_labels: Vec::new(),
            purge_item,
            purge_status_item,
            quit_label_key,
            last_title: initial_title,
            visibility_attempted: Some(true),
            visibility_error: None,
        })
    }

    pub fn update(
        &mut self,
        snapshot: Option<&Snapshot>,
        settings: &MenuBarSettings,
        sampling_enabled: bool,
        language: Language,
        purging_memory: bool,
        purge_status: Option<PurgeStatus>,
    ) -> Result<(), String> {
        let should_be_visible = settings.enabled && settings.has_supported_metric();
        if self.visibility_attempted != Some(should_be_visible) {
            self.visibility_attempted = Some(should_be_visible);
            match self.icon.set_visible(should_be_visible) {
                Ok(()) => {
                    self.visibility_error = None;
                }
                Err(error) => {
                    self.visibility_error =
                        Some(format!("Could not update menu bar visibility: {error}"));
                }
            }
        }
        let title = if !settings.enabled {
            "Monitoring disabled".to_owned()
        } else if !sampling_enabled {
            "Monitoring paused".to_owned()
        } else if !settings.has_supported_metric() {
            "No supported metrics".to_owned()
        } else {
            snapshot.map_or_else(
                || pending_menu_bar_title(settings),
                |snapshot| menu_bar_title(snapshot, settings),
            )
        };
        if title != self.last_title {
            self.icon.set_title(Some(title.as_str()));
            self.last_title = title;
        }
        Self::set_item_text(
            &self.open_item,
            language::text(language, "menu_bar_open_application").to_owned(),
        );
        Self::set_item_text(
            &self.quit_item,
            language::text(language, self.quit_label_key).to_owned(),
        );

        Self::set_item_text(
            &self.memory_summary_item,
            snapshot.map_or_else(
                || language::text(language, "menu_bar_memory_unavailable").to_owned(),
                |snapshot| memory_summary(snapshot, language),
            ),
        );
        Self::set_item_text(
            &self.memory_detail_item,
            snapshot.map_or_else(
                || "".to_owned(),
                |snapshot| memory_detail(snapshot, language),
            ),
        );
        Self::set_item_text(
            &self.memory_swap_item,
            snapshot.map_or_else(|| "".to_owned(), |snapshot| memory_swap(snapshot, language)),
        );
        Self::set_item_text(
            &self.process_header_item,
            language::text(language, "menu_bar_top_memory_processes").to_owned(),
        );
        self.update_process_items(snapshot, language)?;
        Self::set_item_text(
            &self.purge_item,
            if purging_memory {
                language::text(language, "menu_bar_purge_running").to_owned()
            } else {
                language::text(language, "automation_purge_now").to_owned()
            },
        );
        self.purge_item.set_enabled(!purging_memory);
        Self::set_item_text(
            &self.purge_status_item,
            match purge_status {
                Some(PurgeStatus::Completed) => {
                    language::text(language, "automation_purge_completed").to_owned()
                }
                Some(PurgeStatus::Failed) => {
                    language::text(language, "menu_bar_purge_failed").to_owned()
                }
                Some(PurgeStatus::CoolingDown) => {
                    language::text(language, "menu_bar_purge_cooldown").to_owned()
                }
                None => String::new(),
            },
        );
        match &self.visibility_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn set_item_text(item: &MenuItem, text: String) {
        if item.text() != text {
            item.set_text(text);
        }
    }

    fn update_process_items(
        &mut self,
        snapshot: Option<&Snapshot>,
        language: Language,
    ) -> Result<(), String> {
        let labels = snapshot
            .map(|snapshot| {
                snapshot
                    .processes_by_memory
                    .iter()
                    .take(5)
                    .map(process_label)
                    .collect::<Vec<_>>()
            })
            .filter(|labels| !labels.is_empty())
            .unwrap_or_else(|| vec![language::text(language, "unavailable").to_owned()]);
        if labels == self.process_labels {
            return Ok(());
        }
        for item in self.process_items.drain(..).rev() {
            self.menu
                .remove(&item)
                .map_err(|error| format!("Could not update menu bar process entries: {error}"))?;
        }
        for (index, label) in labels.iter().enumerate() {
            let item = MenuItem::new(label, false, None);
            self.menu
                .insert(&item, 6 + index)
                .map_err(|error| format!("Could not update menu bar process entries: {error}"))?;
            self.process_items.push(item);
        }
        self.process_labels = labels;
        Ok(())
    }

    pub fn poll_action(&self) -> Option<MenuBarAction> {
        if tray_event_dispatcher::take_menu_event(&self.open_item_id) {
            Some(MenuBarAction::OpenApplication)
        } else if tray_event_dispatcher::take_menu_event(&self.purge_item_id) {
            Some(MenuBarAction::PurgeMemory)
        } else if tray_event_dispatcher::take_menu_event(&self.quit_item_id) {
            Some(MenuBarAction::QuitApplication)
        } else {
            None
        }
    }

    pub fn action_for_event(&self, event: &MenuEvent) -> Option<MenuBarAction> {
        if event.id == self.open_item_id {
            Some(MenuBarAction::OpenApplication)
        } else if event.id == self.purge_item_id {
            Some(MenuBarAction::PurgeMemory)
        } else if event.id == self.quit_item_id {
            Some(MenuBarAction::QuitApplication)
        } else {
            None
        }
    }
}

fn initial_menu_bar_title() -> String {
    ["CPU --", "RAM --", "SSD --", "↑-- ↓--"].join(METRIC_SEPARATOR)
}

fn pending_menu_bar_title(settings: &MenuBarSettings) -> String {
    let mut metrics = Vec::new();
    if settings.metrics.contains("cpu") {
        metrics.push("CPU --".to_owned());
    }
    if settings.metrics.contains("memory") {
        metrics.push("RAM --".to_owned());
    }
    if settings.metrics.contains("storage") {
        metrics.push("SSD --".to_owned());
    }
    if settings.metrics.contains("network") {
        metrics.push("↑-- ↓--".to_owned());
    }
    if settings.metrics.contains("gpu") {
        metrics.push("GPU --".to_owned());
    }
    if settings.metrics.contains("sensor") {
        metrics.push("TEMP --".to_owned());
    }
    if settings.metrics.contains("fan") {
        metrics.push("FAN --".to_owned());
    }
    metrics.join(METRIC_SEPARATOR)
}

fn menu_bar_title(snapshot: &Snapshot, settings: &MenuBarSettings) -> String {
    let mut metrics = Vec::new();
    if settings.metrics.contains("cpu") {
        metrics.push(format!("CPU {:.0}%", snapshot.cpu_percent));
    }
    if settings.metrics.contains("memory") {
        metrics.push(format!(
            "RAM {}",
            percent(menu_bar_used_memory(snapshot), snapshot.total_memory)
        ));
    }
    if settings.metrics.contains("storage") {
        let storage = snapshot
            .disks
            .iter()
            .find(|disk| disk.mount == "/")
            .map(|disk| percent(disk.total.saturating_sub(disk.available), disk.total))
            .unwrap_or_else(|| "--".to_owned());
        metrics.push(format!("SSD {storage}"));
    }
    if settings.metrics.contains("network") {
        let upload = total_rate(
            snapshot
                .networks
                .iter()
                .map(|network| network.transmit_rate),
        );
        let download = total_rate(snapshot.networks.iter().map(|network| network.receive_rate));
        metrics.push(format!("↑{} ↓{}", rate_text(upload), rate_text(download)));
    }
    if settings.metrics.contains("gpu") {
        metrics.push(format!("GPU {}", percentage(snapshot.gpu_usage_percent)));
    }
    if settings.metrics.contains("sensor") {
        metrics.push(format!(
            "TEMP {}",
            temperature(snapshot.temperature_celsius)
        ));
    }
    if settings.metrics.contains("fan") {
        metrics.push(format!("FAN {}", revolutions(snapshot.fan_speed_rpm)));
    }
    metrics.join(METRIC_SEPARATOR)
}

fn memory_summary(snapshot: &Snapshot, language: Language) -> String {
    let used = menu_bar_used_memory(snapshot);
    let total = snapshot.total_memory;
    let pressure = snapshot.memory_pressure.map_or_else(
        || language::text(language, "unavailable"),
        |pressure| {
            let key = match pressure {
                monitoring::memory_details::MemoryPressure::Normal => "pressure_normal",
                monitoring::memory_details::MemoryPressure::Warning => "pressure_warning",
                monitoring::memory_details::MemoryPressure::Critical => "pressure_critical",
            };
            language::text(language, key)
        },
    );
    format!(
        "{}: {:.1}/{:.1} GiB ({} · {})",
        language::text(language, "menu_bar_memory_used"),
        used as f64 / 1_073_741_824.0,
        total as f64 / 1_073_741_824.0,
        percent(used, total),
        pressure
    )
}

fn memory_detail(snapshot: &Snapshot, language: Language) -> String {
    let active = format_bytes(snapshot.memory_active_bytes);
    let wired = format_bytes(snapshot.memory_wired_bytes);
    let compressed = format_bytes(snapshot.memory_compressed_bytes);
    let available =
        format_bytes(Some(snapshot.memory_free_bytes.unwrap_or_else(|| {
            snapshot.total_memory.saturating_sub(snapshot.used_memory)
        })));
    format!(
        "{} {} · {} {} · {} {} · {} {}",
        language::text(language, "active_memory"),
        active,
        language::text(language, "wired_memory"),
        wired,
        language::text(language, "compressed_memory"),
        compressed,
        language::text(language, "available_memory"),
        available
    )
}

fn memory_swap(snapshot: &Snapshot, language: Language) -> String {
    format!(
        "{} {} /s · {} {} /s",
        language::text(language, "swap_in"),
        rate_text(snapshot.swap_in_bytes_per_second),
        language::text(language, "swap_out"),
        rate_text(snapshot.swap_out_bytes_per_second)
    )
}

fn process_label(process: &monitoring::ProcessRow) -> String {
    let name = process
        .name
        .chars()
        .filter(|character| !character.is_control())
        .take(96)
        .collect::<String>();
    format!(
        "{} · PID {} · {:.1} MiB",
        name,
        process.pid,
        process.memory as f64 / 1_048_576.0
    )
}

fn menu_bar_used_memory(snapshot: &Snapshot) -> u64 {
    match (
        snapshot.memory_active_bytes,
        snapshot.memory_wired_bytes,
        snapshot.memory_compressed_bytes,
    ) {
        (Some(active), Some(wired), Some(compressed)) => active
            .saturating_add(wired)
            .saturating_add(compressed)
            .min(snapshot.total_memory),
        _ => snapshot.used_memory,
    }
}

fn format_bytes(value: Option<u64>) -> String {
    value
        .map(|bytes| format!("{:.1} GiB", bytes as f64 / 1_073_741_824.0))
        .unwrap_or_else(|| "--".to_owned())
}

fn percentage(value: Option<f64>) -> String {
    value
        .map(|value| format!("{value:.0}%"))
        .unwrap_or_else(|| "--".to_owned())
}

fn temperature(value: Option<f64>) -> String {
    value
        .map(|value| format!("{value:.0}°C"))
        .unwrap_or_else(|| "--".to_owned())
}

fn revolutions(value: Option<f64>) -> String {
    value
        .map(|value| format!("{value:.0} RPM"))
        .unwrap_or_else(|| "--".to_owned())
}

fn percent(used: u64, total: u64) -> String {
    if total == 0 {
        return "--".to_owned();
    }
    format!("{:.0}%", used.min(total) as f64 / total as f64 * 100.0)
}

fn total_rate(rates: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let mut observed = false;
    let total = rates
        .flatten()
        .filter(|rate| rate.is_finite() && *rate >= 0.0)
        .inspect(|_| observed = true)
        .sum::<f64>();
    observed.then_some(total)
}

fn rate_text(bytes_per_second: Option<f64>) -> String {
    let Some(bytes_per_second) = bytes_per_second else {
        return "--".to_owned();
    };
    let kilobytes = bytes_per_second / 1_024.0;
    if kilobytes >= 1_024.0 {
        format!("{:.1}M", kilobytes / 1_024.0)
    } else {
        format!("{:.0}K", kilobytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_titles_use_a_compact_group_separator() {
        let settings = MenuBarSettings::default();
        let pending = pending_menu_bar_title(&settings);

        assert_eq!(pending, "CPU --  RAM --  SSD --  ↑-- ↓--");
        assert_eq!(initial_menu_bar_title(), pending);
        assert!(!pending.contains("   "));
        assert_eq!(METRIC_SEPARATOR, "  ");
    }

    #[test]
    fn single_metric_group_has_no_separator() {
        let mut settings = MenuBarSettings::default();
        settings.metrics.clear();
        settings.metrics.insert("cpu".to_owned());
        assert_eq!(pending_menu_bar_title(&settings), "CPU --");
    }
}
