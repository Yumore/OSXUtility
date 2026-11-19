use crate::application_tray_action::Action;
use crate::language::{self, Language};
use crate::tray_event_dispatcher;
#[cfg(not(windows))]
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[cfg(not(windows))]
const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(500);

pub(crate) struct ApplicationTray {
    _icon: TrayIcon,
    restore_item: MenuItem,
    quit_item: MenuItem,
    restore_item_id: MenuId,
    quit_item_id: MenuId,
    icon_id: tray_icon::TrayIconId,
    language: Option<Language>,
    #[cfg(not(windows))]
    last_left_click_at: Option<Instant>,
    #[cfg(windows)]
    ignore_next_left_click_release: bool,
}

impl ApplicationTray {
    pub(crate) fn install(language: Language) -> Result<Self, String> {
        tray_event_dispatcher::initialize();
        let menu = Menu::new();
        let restore_item = MenuItem::new("Show main window", true, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let separator = PredefinedMenuItem::separator();
        menu.append_items(&[&restore_item, &separator, &quit_item])
            .map_err(|error| format!("Could not create the application tray menu: {error}"))?;

        let icon = application_icon()?;
        let tray_icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("OSXUtility")
            .with_menu(Box::new(menu))
            .build()
            .map_err(|error| format!("Could not install the application tray icon: {error}"))?;

        let icon_id = tray_icon.id().clone();
        let mut tray = Self {
            _icon: tray_icon,
            restore_item_id: restore_item.id().clone(),
            quit_item_id: quit_item.id().clone(),
            icon_id,
            restore_item,
            quit_item,
            language: None,
            #[cfg(not(windows))]
            last_left_click_at: None,
            #[cfg(windows)]
            ignore_next_left_click_release: false,
        };
        tray.update_language(language);
        Ok(tray)
    }

    pub(crate) fn update_language(&mut self, language: Language) {
        if self.language == Some(language) {
            return;
        }
        self.restore_item
            .set_text(language::text(language, "application_tray_restore"));
        self.quit_item
            .set_text(language::text(language, "application_tray_quit"));
        self.language = Some(language);
    }

    pub(crate) fn poll_action(&mut self) -> Option<Action> {
        if tray_event_dispatcher::take_menu_event(&self.restore_item_id) {
            return Some(Action::Restore);
        }
        if tray_event_dispatcher::take_menu_event(&self.quit_item_id) {
            return Some(Action::Quit);
        }
        for event in TrayIconEvent::receiver().try_iter() {
            match event {
                TrayIconEvent::Click {
                    id,
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } if id == self.icon_id => {
                    #[cfg(windows)]
                    {
                        if self.ignore_next_left_click_release {
                            self.ignore_next_left_click_release = false;
                            continue;
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        let now = Instant::now();
                        if self.last_left_click_at.is_some_and(|previous| {
                            now.duration_since(previous) <= DOUBLE_CLICK_INTERVAL
                        }) {
                            continue;
                        }
                        self.last_left_click_at = Some(now);
                    }
                    return Some(Action::ToggleVisibility);
                }
                TrayIconEvent::DoubleClick {
                    id,
                    button: MouseButton::Left,
                    ..
                } if id == self.icon_id => {
                    // Windows sends a Click(Up), DoubleClick, then another Click(Up)
                    // for one double-click gesture. The first release already toggled.
                    #[cfg(windows)]
                    {
                        self.ignore_next_left_click_release = true;
                    }
                    continue;
                }
                _ => {}
            }
        }
        None
    }
}

fn application_icon() -> Result<Icon, String> {
    let image = image_capture::load_from_memory(include_bytes!(
        "../../../../../OSXUtility/Assets.xcassets/AppIcon.appiconset/icon_32x32.png"
    ))
    .map_err(|error| format!("Could not load the application tray image: {error}"))?
    .into_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height)
        .map_err(|error| format!("Could not create the application tray image: {error}"))
}
