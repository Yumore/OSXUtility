#![allow(dead_code)]

extern crate self as app_core;

#[path = "../../app-core/src/features/shared/cancellation.rs"]
pub mod cancellation;
#[path = "../../app-core/src/features/cleanup/ccleaner_download_organizer.rs"]
pub mod ccleaner_download_organizer;
#[path = "../../app-core/src/features/shared/operation_id.rs"]
pub mod operation_id;

#[cfg(windows)]
#[path = "../src/features/cleanup/ccleaner_download_organizer.rs"]
mod windows_provider;

#[cfg(windows)]
#[test]
fn windows_provider_module_is_loaded_for_isolated_tests() {}
