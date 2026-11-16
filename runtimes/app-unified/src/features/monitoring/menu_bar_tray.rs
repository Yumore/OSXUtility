use crate::menu_bar_settings::MenuBarSettings;
use crate::monitoring::Snapshot;
use crate::tray_event_dispatcher;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuBarAction {
    OpenApplication,
    QuitApplication,
}

pub struct MenuBarTray {
    icon: TrayIcon,
    open_item_id: MenuId,
    quit_item_id: MenuId,
    last_title: String,
    visibility_attempted: Option<bool>,
    visibility_error: Option<String>,
}

impl MenuBarTray {
    pub fn install() -> Result<Self, String> {
        Self::install_with_quit_label("Quit OSXUtility")
    }

    pub fn install_background() -> Result<Self, String> {
        Self::install_with_quit_label("Quit menu bar monitor")
    }

    fn install_with_quit_label(quit_label: &str) -> Result<Self, String> {
        let menu = Menu::new();
        let open_item = MenuItem::new("Open OSXUtility", true, None);
        let quit_item = MenuItem::new(quit_label, true, None);
        let separator = PredefinedMenuItem::separator();
        menu.append_items(&[&open_item, &separator, &quit_item])
            .map_err(|error| format!("Could not create the menu bar menu: {error}"))?;

        let initial_title = "CPU --   RAM --   SSD --   ↑-- ↓--".to_owned();
        let icon = TrayIconBuilder::new()
            .with_title(&initial_title)
            .with_tooltip("OSXUtility system monitor")
            .with_menu(Box::new(menu))
            .build()
            .map_err(|error| format!("Could not create the macOS menu bar item: {error}"))?;

        Ok(Self {
            icon,
            open_item_id: open_item.id().clone(),
            quit_item_id: quit_item.id().clone(),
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
        match &self.visibility_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    pub fn poll_action(&self) -> Option<MenuBarAction> {
        if tray_event_dispatcher::take_menu_event(&self.open_item_id) {
            Some(MenuBarAction::OpenApplication)
        } else if tray_event_dispatcher::take_menu_event(&self.quit_item_id) {
            Some(MenuBarAction::QuitApplication)
        } else {
            None
        }
    }

    pub fn action_for_event(&self, event: &MenuEvent) -> Option<MenuBarAction> {
        if event.id == self.open_item_id {
            Some(MenuBarAction::OpenApplication)
        } else if event.id == self.quit_item_id {
            Some(MenuBarAction::QuitApplication)
        } else {
            None
        }
    }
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
    metrics.join("   ")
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
    metrics.join("   ")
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
