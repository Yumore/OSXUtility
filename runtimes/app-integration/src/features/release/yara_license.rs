use sha2::{Digest, Sha256};

// ReversingLabs/reversinglabs-yara-rules @ e0a0be54aa1e11ccfd6854e4f19e9476f328fd84
// LICENSE starts with the copyright notice and has no "MIT License" heading.
const LICENSE_SHA256: &str = "8ac378a5a6716e1aef984c2ea50cbeb28d9a2f0a871846875245f71a02d023fc";

pub(crate) fn matches_upstream(license: &str) -> bool {
    let normalized = license.replace("\r\n", "\n");
    let digest = Sha256::digest(normalized.trim_end_matches('\n').as_bytes());
    format!("{digest:x}") == LICENSE_SHA256
}

#[test]
fn checks_complete_upstream_license_without_requiring_a_heading() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../databases/yaraX");
    let active = std::fs::read_to_string(root.join("ActiveVersion.txt")).unwrap();
    let path = root.join("versions").join(active.trim()).join("LICENSE");
    let license = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert!(matches_upstream(&license));
    assert!(matches_upstream(&license.replace('\n', "\r\n")));
    for text in [
        "ReversingLabs",
        "Permission is hereby granted",
        "The above copyright notice",
        "WITHOUT WARRANTY",
        "LIABILITY",
    ] {
        assert!(!matches_upstream(&license.replace(text, "")), "{text}");
    }
    assert!(!matches_upstream("MIT License"));
}
