#![allow(dead_code)]

extern crate app_core as app_core_real;
extern crate self as app_core;

#[path = "../../app-core/src/features/security/kudu_privacy_shield.rs"]
pub mod isolated_privacy_contract;

pub use crate::isolated_privacy_contract as kudu_privacy_shield;
pub use app_core_real::kudu_recovery;

// This integration test compiles the platform module outside its normal crate
// tree. Keep the scheduler boundary stubbed here: the tests below exercise the
// privacy contract and pure platform mapping/cache behavior, not Task Scheduler
// COM calls. The production crate compiles and tests the real scheduler module.
mod kudu_task_scheduler {
    pub(super) fn task_exists(_path: &str) -> Result<bool, String> {
        Err("Task Scheduler is unavailable in the isolated privacy test.".to_owned())
    }

    pub(super) fn read_task_enabled(_path: &str) -> Result<bool, String> {
        Err("Task Scheduler is unavailable in the isolated privacy test.".to_owned())
    }

    pub(super) fn set_task_enabled(_path: &str, _enabled: bool) -> Result<(), String> {
        Err("Task Scheduler is unavailable in the isolated privacy test.".to_owned())
    }
}

#[path = "../src/features/security/kudu_privacy_shield.rs"]
mod kudu_privacy_shield_platform;
