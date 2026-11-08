#![allow(dead_code)]

#[path = "../src/features/shared/cancellation.rs"]
pub mod cancellation;
#[path = "../src/features/cleanup/ccleaner_download_organizer.rs"]
pub mod ccleaner_download_organizer;

#[test]
fn frozen_download_contract_module_is_loaded_for_isolated_tests() {}
