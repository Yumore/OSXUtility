//! Deliver native events through AppKit's event queue, confined to this process.
use eframe::egui;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::{NSPoint, NSString};

pub(super) const BACKEND: &str = "AppKit";

pub(super) fn window_ready(request_focus: bool) -> bool {
    let Some(marker) = MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(marker);
    if app.keyWindow().is_some() {
        return true;
    }
    if request_focus {
        let windows = app.windows();
        if let Some(window) = windows
            .iter()
            .find(|w| w.isVisible() && w.canBecomeKeyWindow())
        {
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            window.makeKeyAndOrderFront(None);
        }
    }
    false
}

pub(super) fn click(point: egui::Pos2, scale: f32) -> Result<(), String> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().ok_or("not main thread")?);
    let window = app.keyWindow().ok_or("missing AppKit key window")?;
    let view = window.contentView().ok_or("missing content view")?;
    let ratio = f64::from(scale) / window.backingScaleFactor();
    let mut pos = NSPoint::new(f64::from(point.x) * ratio, f64::from(point.y) * ratio);
    if !view.isFlipped() {
        pos.y = view.bounds().size.height - pos.y;
    }
    let pos = view.convertPoint_toView(pos, None);
    for kind in [
        NSEventType::MouseMoved,
        NSEventType::LeftMouseDown,
        NSEventType::LeftMouseUp,
    ] {
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, pos, NSEventModifierFlags::empty(), 0.0, window.windowNumber(), None, 0, 1, 1.0,
        ).ok_or("cannot construct mouse event")?;
        app.postEvent_atStart(&event, false);
    }
    Ok(())
}

pub(super) fn type_text(text: &str) -> Result<(), String> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().ok_or("not main thread")?);
    let window = app.keyWindow().ok_or("no key window")?;
    for ch in "x\x7f".chars().chain(text.chars()) {
        let code = match ch {
            'a' => 0,
            's' => 1,
            'f' => 3,
            'z' => 6,
            'x' => 7,
            'c' => 8,
            'e' => 14,
            'i' => 34,
            'p' => 35,
            'l' => 37,
            '.' => 47,
            '\x7f' => 51,
            _ => return Err("unsupported test key".into()),
        };
        let chars = NSString::from_str(&ch.to_string());
        for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                kind, NSPoint::new(0.0,0.0), NSEventModifierFlags::empty(), 0.0, window.windowNumber(), None,
                &chars, &chars, false, code,
            ).ok_or("cannot construct key event")?;
            app.postEvent_atStart(&event, false);
        }
    }
    Ok(())
}
