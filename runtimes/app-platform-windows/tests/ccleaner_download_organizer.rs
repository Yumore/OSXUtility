#![allow(dead_code)]

extern crate self as app_core;

#[path = "../../app-core/src/cancellation.rs"]
pub mod cancellation;
#[path = "../../app-core/src/ccleaner_download_organizer.rs"]
pub mod ccleaner_download_organizer;
#[path = "../../app-core/src/operation_id.rs"]
pub mod operation_id;

#[cfg(windows)]
#[path = "../src/ccleaner_download_organizer.rs"]
mod windows_provider;

#[cfg(windows)]
#[test]
fn windows_provider_module_is_loaded_for_isolated_tests() {}
