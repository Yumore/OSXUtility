use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSFloatingWindowLevel, NSWindowCollectionBehavior};
use std::sync::atomic::{AtomicBool, Ordering};

static CONFIGURED: AtomicBool = AtomicBool::new(false);

pub(super) fn configure(title: &str) {
    if CONFIGURED.load(Ordering::Relaxed) {
        return;
    }
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let application = NSApplication::sharedApplication(main_thread);
    let windows = application.windows();

    for index in 0..windows.count() {
        let window = windows.objectAtIndex(index);
        if window.title().to_string() != title {
            continue;
        }

        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                .union(NSWindowCollectionBehavior::FullScreenAuxiliary)
                .union(NSWindowCollectionBehavior::Stationary),
        );
        window.setHidesOnDeactivate(false);
        CONFIGURED.store(true, Ordering::Relaxed);
        return;
    }
}

pub(super) fn reset() {
    CONFIGURED.store(false, Ordering::Relaxed);
}
