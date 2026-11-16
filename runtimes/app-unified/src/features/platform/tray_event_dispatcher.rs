use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use tray_icon::menu::{MenuEvent, MenuId};

static MENU_EVENTS: OnceLock<Mutex<VecDeque<MenuEvent>>> = OnceLock::new();
static INITIALIZED: OnceLock<()> = OnceLock::new();

pub(crate) fn initialize() {
    MENU_EVENTS.get_or_init(|| Mutex::new(VecDeque::new()));
    INITIALIZED.get_or_init(|| {
        MenuEvent::set_event_handler(Some(|event| {
            let events = MENU_EVENTS.get_or_init(|| Mutex::new(VecDeque::new()));
            let mut events = events
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            events.push_back(event);
            while events.len() > 64 {
                events.pop_front();
            }
        }));
    });
}

pub(crate) fn take_menu_event(id: &MenuId) -> bool {
    let events = MENU_EVENTS.get_or_init(|| Mutex::new(VecDeque::new()));
    let mut events = events
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(index) = events.iter().position(|event| &event.id == id) else {
        return false;
    };
    events.remove(index).is_some()
}
