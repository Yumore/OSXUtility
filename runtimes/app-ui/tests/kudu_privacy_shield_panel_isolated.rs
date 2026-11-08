#![allow(dead_code)]

extern crate app_core as app_core_real;
extern crate self as app_core;

pub use app_core_real::{kudu_app_privacy, kudu_history};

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

#[path = "../../app-core/src/features/security/kudu_privacy_shield.rs"]
pub mod isolated_privacy_contract;
pub use crate::isolated_privacy_contract as kudu_privacy_shield;

#[path = "../src/features/security/kudu_privacy_shield_panel.rs"]
mod kudu_privacy_shield_panel;
