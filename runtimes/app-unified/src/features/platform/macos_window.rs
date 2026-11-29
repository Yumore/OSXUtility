use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static REOPEN_REQUESTED: AtomicBool = AtomicBool::new(false);
static WINDOW_CONTEXT: OnceLock<egui::Context> = OnceLock::new();

pub(super) fn connect(context: &egui::Context) {
    let _ = WINDOW_CONTEXT.set(context.clone());
}

pub(super) fn request_reopen() {
    REOPEN_REQUESTED.store(true, Ordering::Release);
    wake();
}

pub(super) fn wake() {
    if let Some(context) = WINDOW_CONTEXT.get() {
        context.request_repaint();
    }
}

pub(super) fn take_reopen_request() -> bool {
    REOPEN_REQUESTED.swap(false, Ordering::AcqRel)
}

pub(super) fn restore(context: &egui::Context) {
    context.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    context.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    context.send_viewport_cmd(egui::ViewportCommand::Focus);
}
