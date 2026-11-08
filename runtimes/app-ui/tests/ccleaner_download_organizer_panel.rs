#![allow(dead_code)]

extern crate self as app_core;

#[path = "../../app-core/src/features/shared/cancellation.rs"]
pub mod cancellation;
#[path = "../../app-core/src/features/cleanup/ccleaner_download_organizer.rs"]
pub mod ccleaner_download_organizer;

#[path = "../src/features/shared/local_path_safety.rs"]
mod local_path_safety;
#[path = "../src/features/shared/material.rs"]
mod material;
#[path = "../src/features/shared/responsive_layout.rs"]
mod responsive_layout;

mod background_task_center {
    pub(crate) struct PanelTaskProgress {
        pub(crate) stage: String,
        pub(crate) completed: Option<u64>,
        pub(crate) total: Option<u64>,
        pub(crate) message: String,
    }

    impl PanelTaskProgress {
        pub(crate) fn new(
            stage: impl Into<String>,
            completed: Option<u64>,
            total: Option<u64>,
            message: impl Into<String>,
        ) -> Self {
            Self {
                stage: stage.into(),
                completed,
                total,
                message: message.into(),
            }
        }
    }
}

#[path = "../src/features/cleanup/ccleaner_download_organizer_panel.rs"]
mod download_organizer_panel;

#[test]
fn material_download_organizer_panel_module_is_loaded_for_isolated_tests() {}
