use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSColor, NSFloatingWindowLevel, NSScreen, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::NSPoint;

pub(super) fn configure() -> bool {
    let Some(main_thread) = MainThreadMarker::new() else {
        return false;
    };
    let application = NSApplication::sharedApplication(main_thread);
    let windows = application.windows();

    for index in 0..windows.count() {
        let window = windows.objectAtIndex(index);
        if window.title().to_string() != super::desktop_overlay::VIEWPORT_TITLE {
            continue;
        }

        window.setStyleMask(
            NSWindowStyleMask::Borderless.union(NSWindowStyleMask::NonactivatingPanel),
        );
        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                .union(NSWindowCollectionBehavior::Stationary)
                .union(NSWindowCollectionBehavior::IgnoresCycle),
        );
        window.setHidesOnDeactivate(false);
        window.setIgnoresMouseEvents(true);
        window.setOpaque(false);
        let clear_color = NSColor::clearColor();
        window.setBackgroundColor(Some(&clear_color));
        position_on_primary_screen(&window, main_thread);
        window.orderFrontRegardless();
        return true;
    }
    false
}

fn position_on_primary_screen(window: &objc2_app_kit::NSWindow, main_thread: MainThreadMarker) {
    let Some(screen) = NSScreen::mainScreen(main_thread) else {
        return;
    };
    let visible = screen.visibleFrame();
    window.setFrameOrigin(NSPoint {
        x: visible.origin.x + visible.size.width - 300.0 - 24.0,
        y: visible.origin.y + visible.size.height - 78.0 - 24.0,
    });
}
