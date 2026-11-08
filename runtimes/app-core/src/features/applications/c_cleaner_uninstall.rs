#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UninstallRiskKind {
    None,
    Impact,
    System,
    Critical,
}

impl UninstallRiskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Impact => "impact",
            Self::System => "system",
            Self::Critical => "critical",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUninstallEntry {
    pub name: String,
    pub version: String,
    pub install_date: String,
    pub publisher: String,
    pub estimated_size_bytes: Option<u64>,
    pub system_component: bool,
    pub windows_installer: bool,
    pub direct_install_location: String,
    pub install_location: String,
    pub uninstall_command: String,
    pub quiet_uninstall_command: String,
    pub icon_path: String,
    pub registry_path: String,
    /// Unix epoch milliseconds from the newest matching Windows Prefetch file.
    /// `None` means Prefetch could not be read; `Some(0)` means it was readable
    /// but no matching launch record was found.
    pub last_used_ms: Option<u64>,
    pub category: String,
    pub risk_kind: UninstallRiskKind,
    pub risk_reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SoftwareUninstallAudit {
    pub entries: Vec<SoftwareUninstallEntry>,
    pub scan_errors: Vec<String>,
    pub scan_error_count: usize,
    pub omitted_count: usize,
}

pub const MAX_UNINSTALL_ENTRIES: usize = 800;
pub const RISKY_UNINSTALL_CONFIRMATION: &str = "UNINSTALL-RISKY-SOFTWARE";
pub const KUDU_RECENT_LAUNCH_THRESHOLD_MS: u64 = 90 * 24 * 60 * 60 * 1_000;

pub fn is_shared_component(entry: &SoftwareUninstallEntry) -> bool {
    if entry.system_component {
        return true;
    }
    let name = entry.name.trim().to_lowercase();
    if ["dokan", "dokany", "winfsp"]
        .iter()
        .any(|prefix| starts_with_word(&name, prefix))
    {
        return true;
    }
    if name.starts_with("microsoft visual c++ ")
        && (contains_word(&name, "redistributable") || contains_word(&name, "runtime"))
    {
        return true;
    }
    if starts_with_optional_microsoft_net(&name)
        || [
            "microsoft windows desktop runtime",
            "microsoft asp.net core",
            "microsoft edge webview2 runtime",
            "java se runtime environment",
            "eclipse temurin",
            "eclipse adoptium",
            "openjdk",
            "amazon corretto",
        ]
        .iter()
        .any(|prefix| starts_with_word(&name, prefix))
        || is_java_runtime(&name)
    {
        return true;
    }
    contains_word(&name, "driver") || contains_word(&name, "drivers")
}

pub fn has_no_recent_launch(entry: &SoftwareUninstallEntry, now_ms: u64) -> bool {
    if is_shared_component(entry) {
        return false;
    }
    entry.last_used_ms.is_some_and(|last_used_ms| {
        last_used_ms > 0 && now_ms.saturating_sub(last_used_ms) > KUDU_RECENT_LAUNCH_THRESHOLD_MS
    })
}

fn starts_with_optional_microsoft_net(name: &str) -> bool {
    let name = name.strip_prefix("microsoft ").unwrap_or(name);
    let Some(rest) = name.strip_prefix(".net") else {
        return false;
    };
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if !first.is_whitespace() {
        return false;
    }
    let rest = rest.trim_start();
    let rest = match rest.strip_prefix("core") {
        Some(after_core) if after_core.chars().next().is_some_and(char::is_whitespace) => {
            after_core.trim_start()
        }
        _ => rest,
    };
    ["framework", "runtime", "host", "host fx resolver", "sdk"]
        .iter()
        .any(|prefix| starts_with_word(rest, prefix))
}

fn is_java_runtime(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("java") else {
        return false;
    };
    let rest = rest.strip_prefix("(tm)").unwrap_or(rest);
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if !first.is_whitespace() {
        return false;
    }
    rest.split_whitespace().next().is_some_and(|token| {
        !token.is_empty()
            && token
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
    })
}

fn starts_with_word(value: &str, prefix: &str) -> bool {
    value.strip_prefix(prefix).is_some_and(|rest| {
        rest.is_empty()
            || rest
                .chars()
                .next()
                .is_some_and(|character| !character.is_alphanumeric() && character != '_')
    })
}

fn contains_word(value: &str, word: &str) -> bool {
    value
        .split(|character: char| !character.is_alphanumeric() && character != '_')
        .any(|part| part == word)
}

pub fn classify_uninstall_entry(
    name: &str,
    publisher: &str,
    install_location: &str,
    registry_path: &str,
    system_root: &str,
) -> (String, UninstallRiskKind, String) {
    const CRITICAL: &[&str] = &[
        "bitlocker",
        "manage-bde",
        "fvevol",
        "fvenotify",
        "fveapi",
        "trusted platform module",
        "trustedplatformmodule",
        "tpm",
        "device encryption",
        "disk encryption",
    ];
    const SYSTEM_NAMES: &[&str] = &[
        "microsoft windows",
        "windows update",
        "update for microsoft windows",
        "security update",
        "hotfix",
        "service pack",
        "windows driver package",
        "驱动程序",
        "驱动包",
        "chipset",
        "firmware",
        "bios",
        "uefi",
        "management engine",
        "serial io",
        "rapid storage",
        "bluetooth driver",
        "wireless lan driver",
        "audio driver",
        "display driver",
        "graphics driver",
    ];
    const SYSTEM_PUBLISHERS: &[&str] = &[
        "microsoft windows",
        "intel",
        "advanced micro devices",
        "amd",
        "nvidia",
        "realtek",
        "qualcomm",
        "mediatek",
    ];
    const SYSTEM_IMPACT_NAMES: &[&str] = &[
        "visual c++",
        "redistributable",
        ".net",
        "desktop runtime",
        "runtime",
        "webview2",
        "directx",
        "driver",
        "security",
        "defender",
        "antivirus",
        "firewall",
        "endpoint",
        "vpn",
    ];
    const SYSTEM_IMPACT_PUBLISHERS: &[&str] = &[
        "microsoft",
        "intel",
        "amd",
        "nvidia",
        "realtek",
        "eset",
        "kaspersky",
        "bitdefender",
        "symantec",
        "mcafee",
        "vmware",
        "virtualbox",
    ];

    let name_lower = name.trim().to_lowercase();
    let publisher_lower = publisher.trim().to_lowercase();
    let location_lower = normalize_windows_path(install_location);
    let registry_lower = registry_path.trim().to_lowercase();
    let risk_blob = format!("{name_lower} {publisher_lower} {location_lower} {registry_lower}");
    if CRITICAL.iter().any(|keyword| risk_blob.contains(keyword)) {
        return (
            "系统".to_owned(),
            UninstallRiskKind::Critical,
            "疑似 BitLocker、TPM 或磁盘加密相关组件，强力卸载已拦截".to_owned(),
        );
    }

    let system_root = normalize_windows_path(system_root);
    let windows_path = !location_lower.is_empty()
        && [
            system_root.as_str(),
            &format!("{system_root}\\system32"),
            &format!("{system_root}\\winsxs"),
            &format!("{system_root}\\systemapps"),
            &format!("{system_root}\\servicing"),
            &format!("{system_root}\\installer"),
            &format!("{system_root}\\driverstore"),
        ]
        .iter()
        .any(|prefix| path_is_same_or_child(&location_lower, prefix));
    let name_or_registry_is_system = SYSTEM_NAMES
        .iter()
        .any(|keyword| name_lower.contains(keyword))
        || contains_named_kb_update(&name_lower)
        || registry_is_kb_update(&registry_lower);
    let driver_vendor = SYSTEM_PUBLISHERS
        .iter()
        .any(|keyword| publisher_lower.contains(keyword))
        && [
            "driver",
            "chipset",
            "audio",
            "bluetooth",
            "wireless",
            "graphics",
            "display",
            "firmware",
        ]
        .iter()
        .any(|keyword| name_lower.contains(keyword));
    if windows_path || name_or_registry_is_system || driver_vendor {
        return (
            "系统".to_owned(),
            UninstallRiskKind::System,
            "系统组件、补丁或驱动，卸载后可能影响系统功能或硬件工作".to_owned(),
        );
    }

    let sensitive_name = SYSTEM_IMPACT_NAMES
        .iter()
        .any(|keyword| name_lower.contains(keyword));
    let sensitive_vendor = SYSTEM_IMPACT_PUBLISHERS
        .iter()
        .any(|keyword| publisher_lower.contains(keyword))
        && [
            "runtime",
            "redistributable",
            ".net",
            "webview2",
            "security",
            "antivirus",
            "vpn",
            "driver",
        ]
        .iter()
        .any(|keyword| name_lower.contains(keyword));
    if sensitive_name || sensitive_vendor {
        return (
            "用户".to_owned(),
            UninstallRiskKind::Impact,
            "运行库、驱动或安全类软件，卸载后可能影响系统或其他软件".to_owned(),
        );
    }
    ("用户".to_owned(), UninstallRiskKind::None, String::new())
}

fn normalize_windows_path(value: &str) -> String {
    let value = value.trim().replace('/', "\\");
    let mut normalized = value.to_lowercase();
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    normalized
}

fn path_is_same_or_child(path: &str, root: &str) -> bool {
    !root.is_empty()
        && (path == root
            || path
                .strip_prefix(root)
                .is_some_and(|suffix| suffix.starts_with('\\')))
}

fn contains_named_kb_update(value: &str) -> bool {
    let bytes = value.as_bytes();
    (0..bytes.len()).any(|index| {
        (index == 0
            || bytes[index - 1].is_ascii_whitespace()
            || matches!(bytes[index - 1], b'_' | b'('))
            && bytes[index..].starts_with(b"kb")
            && bytes[index + 2..]
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count()
                >= 4
    })
}

fn registry_is_kb_update(value: &str) -> bool {
    value
        .rsplit('\\')
        .next()
        .and_then(|component| component.strip_prefix("kb"))
        .is_some_and(|digits| digits.len() >= 4 && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::{
        classify_uninstall_entry, has_no_recent_launch, is_shared_component,
        SoftwareUninstallEntry, UninstallRiskKind, KUDU_RECENT_LAUNCH_THRESHOLD_MS,
    };

    fn uninstall_entry(
        name: &str,
        system_component: bool,
        last_used_ms: Option<u64>,
    ) -> SoftwareUninstallEntry {
        SoftwareUninstallEntry {
            name: name.to_owned(),
            version: String::new(),
            install_date: String::new(),
            publisher: String::new(),
            estimated_size_bytes: None,
            system_component,
            windows_installer: false,
            direct_install_location: String::new(),
            install_location: String::new(),
            uninstall_command: String::new(),
            quiet_uninstall_command: String::new(),
            icon_path: String::new(),
            registry_path: String::new(),
            last_used_ms,
            category: String::new(),
            risk_kind: UninstallRiskKind::None,
            risk_reason: String::new(),
        }
    }

    #[test]
    fn classifies_critical_system_impact_and_regular_applications() {
        assert_eq!(
            classify_uninstall_entry(
                "TPM Management",
                "Vendor",
                "C:\\Tools",
                "HKLM\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::Critical
        );
        assert_eq!(
            classify_uninstall_entry(
                "Graphics Driver",
                "NVIDIA",
                "D:\\Drivers",
                "HKLM\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::System
        );
        assert_eq!(
            classify_uninstall_entry(
                "Visual C++ Runtime",
                "Microsoft",
                "C:\\Apps",
                "HKLM\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::Impact
        );
        assert_eq!(
            classify_uninstall_entry(
                "Photo Editor",
                "Example Inc",
                "D:\\Apps\\Photo",
                "HKCU\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::None
        );
    }

    #[test]
    fn windows_location_detection_uses_path_boundaries() {
        assert_eq!(
            classify_uninstall_entry(
                "Example",
                "Example",
                "C:\\Windows\\System32\\Tool",
                "HKLM\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::System
        );
        assert_eq!(
            classify_uninstall_entry(
                "Example",
                "Example",
                "C:\\WindowsBackup\\Tool",
                "HKLM\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::None
        );
    }

    #[test]
    fn classifies_kb_updates_only_with_the_legacy_name_or_registry_pattern() {
        assert_eq!(
            classify_uninstall_entry(
                "Security Update (KB12345)",
                "Vendor",
                "",
                "HKLM\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::System
        );
        assert_eq!(
            classify_uninstall_entry("Product", "Vendor", "", "HKLM\\\\KB12345", "C:\\Windows").1,
            UninstallRiskKind::System
        );
        assert_eq!(
            classify_uninstall_entry(
                "App-KB1234 Extra",
                "Vendor",
                "D:\\Apps\\App",
                "HKLM\\x",
                "C:\\Windows"
            )
            .1,
            UninstallRiskKind::None
        );
    }

    #[test]
    fn kudu_batch_policy_protects_shared_components_by_legacy_name_rules() {
        for name in [
            "Dokan Library",
            "Dokany",
            "WinFsp",
            "Microsoft Visual C++ 2015-2022 Redistributable (x64)",
            "Microsoft .NET Core Runtime 8.0",
            "Microsoft .NET Framework 4.8",
            "Microsoft Windows Desktop Runtime 8.0",
            "Microsoft Edge WebView2 Runtime",
            "Java(TM) 8 Update 411",
            "Eclipse Temurin JDK 21",
            "Intel Chipset Drivers",
        ] {
            assert!(
                is_shared_component(&uninstall_entry(name, false, Some(1))),
                "{name}"
            );
        }
        for name in [
            "DokanTools",
            "Microsoft .NETcore Runtime",
            "JavaScript Runtime 8",
            "Photo Editor",
        ] {
            assert!(
                !is_shared_component(&uninstall_entry(name, false, Some(1))),
                "{name}"
            );
        }
        assert!(is_shared_component(&uninstall_entry(
            "Ordinary App",
            true,
            Some(1)
        )));
    }

    #[test]
    fn kudu_inactivity_filter_requires_positive_prefetch_evidence_and_more_than_ninety_days() {
        let now = 1_000_000_000_000;
        let old = uninstall_entry(
            "Unused Utility",
            false,
            Some(now - KUDU_RECENT_LAUNCH_THRESHOLD_MS - 1),
        );
        assert!(has_no_recent_launch(&old, now));
        assert!(!has_no_recent_launch(
            &uninstall_entry(
                "Boundary Utility",
                false,
                Some(now - KUDU_RECENT_LAUNCH_THRESHOLD_MS),
            ),
            now
        ));
        assert!(!has_no_recent_launch(
            &uninstall_entry("Unknown Utility", false, None),
            now
        ));
        assert!(!has_no_recent_launch(
            &uninstall_entry("No Match Utility", false, Some(0)),
            now
        ));
        assert!(!has_no_recent_launch(
            &uninstall_entry(
                "Microsoft Visual C++ 2022 Redistributable",
                false,
                Some(now - KUDU_RECENT_LAUNCH_THRESHOLD_MS - 1),
            ),
            now
        ));
    }
}
