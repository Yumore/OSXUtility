#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UninstallLeftoverKind {
    File,
    RegistryKey,
    Service,
    ScheduledTask,
}

impl UninstallLeftoverKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "文件与文件夹",
            Self::RegistryKey => "注册表项",
            Self::Service => "服务与驱动",
            Self::ScheduledTask => "计划任务",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UninstallLeftoverSource {
    Explicit,
    Keyword,
}

impl UninstallLeftoverSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "明确路径",
            Self::Keyword => "关键词推断",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UninstallLeftoverRisk {
    Normal,
    High,
    Blocked,
}

impl UninstallLeftoverRisk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "普通",
            Self::High => "高风险",
            Self::Blocked => "已拦截",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UninstallLeftoverCandidate {
    pub kind: UninstallLeftoverKind,
    pub name: String,
    pub target: String,
    pub secondary_target: String,
    pub detail: String,
    pub snapshot: String,
    pub source: UninstallLeftoverSource,
    pub risk: UninstallLeftoverRisk,
    pub default_selected: bool,
    pub protection_reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct UninstallLeftoverAudit {
    pub app_name: String,
    pub candidates: Vec<UninstallLeftoverCandidate>,
    pub scan_errors: Vec<String>,
    pub scan_error_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UninstallLeftoverOperationItem {
    pub kind: UninstallLeftoverKind,
    pub name: String,
    pub source_target: String,
    pub quarantine_target: Option<String>,
    pub restored: bool,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UninstallLeftoverOperationResult {
    pub operation: String,
    pub run_id: String,
    pub manifest_path: String,
    pub manifest_paths: Vec<String>,
    pub items: Vec<UninstallLeftoverOperationItem>,
}

pub const MAX_UNINSTALL_LEFTOVER_CANDIDATES: usize = 20_000;
pub const UNINSTALL_LEFTOVER_RISK_CONFIRMATION: &str = "CONFIRM-UNINSTALL-LEFTOVERS";

pub fn authorize_uninstall_leftover_selection(
    audit: &UninstallLeftoverAudit,
    selected: &[UninstallLeftoverCandidate],
    risk_confirmation: &str,
) -> Result<(), crate::error::AppError> {
    if selected.is_empty() {
        return Err(crate::error::AppError::new("请先选择至少一项残留候选。"));
    }
    let mut seen = std::collections::HashSet::with_capacity(selected.len());
    let mut requires_risk_confirmation = false;
    for candidate in selected {
        if !audit.candidates.contains(candidate) {
            return Err(crate::error::AppError::new(
                "所选残留项不属于当前扫描结果，请重新扫描后再试。",
            ));
        }
        let identity = format!(
            "{:?}:{}:{}",
            candidate.kind,
            candidate.target.to_lowercase(),
            candidate.secondary_target.to_lowercase()
        );
        if !seen.insert(identity) {
            return Err(crate::error::AppError::new("所选残留项存在重复项。"));
        }
        match candidate.risk {
            UninstallLeftoverRisk::Blocked => {
                return Err(crate::error::AppError::new(format!(
                    "残留项“{}”属于已拦截类别，不能处置。",
                    candidate.name
                )));
            }
            UninstallLeftoverRisk::High => requires_risk_confirmation = true,
            UninstallLeftoverRisk::Normal => {}
        }
    }
    if requires_risk_confirmation
        && risk_confirmation.trim() != UNINSTALL_LEFTOVER_RISK_CONFIRMATION
    {
        return Err(crate::error::AppError::new(format!(
            "选择包含高风险或关键词推断项，请输入 {UNINSTALL_LEFTOVER_RISK_CONFIRMATION} 确认。"
        )));
    }
    Ok(())
}

pub fn build_uninstall_leftover_keywords(
    app_name: &str,
    publisher: &str,
    install_dir: &str,
) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "setup",
        "update",
        "installer",
        "uninstall",
        "inc",
        "inc.",
        "ltd",
        "ltd.",
        "llc",
        "co",
        "co.",
        "corp",
        "corp.",
        "corporation",
        "company",
        "software",
        "technology",
        "technologies",
        "microsoft",
        "windows",
    ];
    let install_name = install_dir
        .trim()
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default();
    let mut candidates = Vec::new();
    for raw in [app_name, publisher, install_name] {
        let cleaned = clean_keyword_text(raw);
        if cleaned.is_empty() {
            continue;
        }
        push_keyword(&mut candidates, &cleaned, STOP_WORDS);
        let parts = cleaned
            .split(|character: char| {
                !character.is_ascii_alphanumeric()
                    && !('\u{4e00}'..='\u{9fff}').contains(&character)
            })
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        for part in &parts {
            push_keyword(&mut candidates, part, STOP_WORDS);
        }
        if parts.len() >= 2 {
            push_keyword(
                &mut candidates,
                &format!("{} {}", parts[0], parts[1]),
                STOP_WORDS,
            );
        }
    }
    candidates
}

pub fn classify_uninstall_leftover(
    kind: UninstallLeftoverKind,
    name: &str,
    target: &str,
    detail: &str,
    source: UninstallLeftoverSource,
    service_kind: &str,
) -> (UninstallLeftoverRisk, bool, String) {
    const BLOCKED: &[&str] = &[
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
    const HIGH: &[&str] = &[
        "rapid storage",
        "intel rst",
        "storage controller",
        "storage filter",
        "nvme",
        "encryption",
        "encrypt",
        "firmware",
        "secure boot",
        "security",
        "protector",
    ];
    const DRIVER_PATHS: &[&str] = &[
        "\\windows\\system32\\drivers",
        "\\windows\\system32\\driverstore",
        "\\windows\\system32\\drivers\\etc",
        "\\efi\\",
    ];

    let target_lower = normalize_path(target);
    let blob = format!(
        "{} {} {} {} {}",
        kind.as_str().to_lowercase(),
        name.to_lowercase(),
        target_lower,
        detail.to_lowercase(),
        service_kind.to_lowercase()
    );
    if BLOCKED.iter().any(|keyword| blob.contains(keyword)) {
        return (
            UninstallLeftoverRisk::Blocked,
            false,
            "命中 BitLocker、TPM 或磁盘加密关键字，禁止强力删除".to_owned(),
        );
    }
    let high_keyword = HIGH.iter().any(|keyword| blob.contains(keyword));
    let driver_service = service_kind.to_lowercase().contains("驱动") || blob.contains("driver");
    let driver_path = DRIVER_PATHS.iter().any(|path| target_lower.contains(path));
    let service_registry = target_lower.contains("\\system\\currentcontrolset\\services\\");
    if high_keyword && (driver_service || driver_path || service_registry) {
        return (
            UninstallLeftoverRisk::Blocked,
            false,
            "命中存储驱动、固件或系统驱动敏感区域，禁止强力删除".to_owned(),
        );
    }
    if source == UninstallLeftoverSource::Keyword {
        return (
            UninstallLeftoverRisk::High,
            false,
            "该项来自关键词推断，可能是共享资源，默认不选中".to_owned(),
        );
    }
    if high_keyword {
        return (
            UninstallLeftoverRisk::High,
            false,
            "命中存储、加密、固件或安全相关关键字，请确认确属目标软件".to_owned(),
        );
    }
    (UninstallLeftoverRisk::Normal, true, String::new())
}

fn clean_keyword_text(value: &str) -> String {
    const COMPANY_SUFFIXES: &[&str] = &[
        "inc",
        "ltd",
        "llc",
        "corp",
        "corporation",
        "company",
        "software",
        "technologies",
        "technology",
    ];
    value
        .to_lowercase()
        .split(|character: char| {
            !character.is_ascii_alphanumeric() && !('\u{4e00}'..='\u{9fff}').contains(&character)
        })
        .filter(|part| !part.is_empty() && !COMPANY_SUFFIXES.contains(part))
        .collect::<Vec<_>>()
        .join(" ")
}

fn push_keyword(output: &mut Vec<String>, value: &str, stop_words: &[&str]) {
    let keyword = value
        .trim()
        .trim_matches(['.', '-', '_', ' '])
        .to_lowercase();
    if keyword.chars().count() < 3
        || stop_words.contains(&keyword.as_str())
        || output.contains(&keyword)
    {
        return;
    }
    output.push(keyword);
}

fn normalize_path(value: &str) -> String {
    value.trim().replace('/', "\\").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{
        authorize_uninstall_leftover_selection, build_uninstall_leftover_keywords,
        classify_uninstall_leftover, UninstallLeftoverAudit, UninstallLeftoverCandidate,
        UninstallLeftoverKind, UninstallLeftoverRisk, UninstallLeftoverSource,
        UNINSTALL_LEFTOVER_RISK_CONFIRMATION,
    };

    fn candidate(risk: UninstallLeftoverRisk, target: &str) -> UninstallLeftoverCandidate {
        UninstallLeftoverCandidate {
            kind: UninstallLeftoverKind::File,
            name: "Example".to_owned(),
            target: target.to_owned(),
            secondary_target: String::new(),
            detail: target.to_owned(),
            snapshot: String::new(),
            source: UninstallLeftoverSource::Explicit,
            risk,
            default_selected: risk == UninstallLeftoverRisk::Normal,
            protection_reason: String::new(),
        }
    }

    #[test]
    fn builds_deduplicated_english_and_chinese_keywords_and_ignores_common_words() {
        let values = build_uninstall_leftover_keywords(
            "Acme Photo Editor",
            "Acme Technologies, Inc.",
            r"C:\Program Files\Acme Photo Editor",
        );
        assert!(values.contains(&"acme photo".to_owned()));
        assert!(values.contains(&"editor".to_owned()));
        assert!(!values.contains(&"software".to_owned()));
        assert_eq!(values.iter().filter(|value| *value == "acme").count(), 1);

        let chinese = build_uninstall_leftover_keywords("星河浏览器", "星河科技", "");
        assert!(chinese.contains(&"星河浏览器".to_owned()));
        assert!(chinese.contains(&"星河科技".to_owned()));
    }

    #[test]
    fn leftover_protection_matches_explicit_keyword_and_critical_tiers() {
        assert_eq!(
            classify_uninstall_leftover(
                UninstallLeftoverKind::File,
                "Acme data",
                r"C:\Users\user\AppData\Local\Acme",
                "",
                UninstallLeftoverSource::Explicit,
                "",
            )
            .0,
            UninstallLeftoverRisk::Normal
        );
        let inferred = classify_uninstall_leftover(
            UninstallLeftoverKind::RegistryKey,
            "Acme",
            r"HKCU\Software\Acme",
            "",
            UninstallLeftoverSource::Keyword,
            "",
        );
        assert_eq!(inferred.0, UninstallLeftoverRisk::High);
        assert!(!inferred.1);
        assert_eq!(
            classify_uninstall_leftover(
                UninstallLeftoverKind::Service,
                "Acme Driver",
                r"HKLM\SYSTEM\CurrentControlSet\Services\Acme",
                r"C:\Windows\System32\drivers\Intel Rapid Storage\acme.sys",
                UninstallLeftoverSource::Explicit,
                "驱动服务",
            )
            .0,
            UninstallLeftoverRisk::Blocked
        );
        assert_eq!(
            classify_uninstall_leftover(
                UninstallLeftoverKind::RegistryKey,
                "BitLocker Helper",
                r"HKLM\Software\Acme",
                "",
                UninstallLeftoverSource::Explicit,
                "",
            )
            .0,
            UninstallLeftoverRisk::Blocked
        );
    }

    #[test]
    fn leftover_selection_authorization_requires_current_candidates_and_risk_phrase() {
        let normal = candidate(UninstallLeftoverRisk::Normal, r"C:\Apps\Example");
        let high = candidate(UninstallLeftoverRisk::High, r"C:\Users\user\Example");
        let audit = UninstallLeftoverAudit {
            app_name: "Example".to_owned(),
            candidates: vec![normal.clone(), high.clone()],
            ..Default::default()
        };
        assert!(
            authorize_uninstall_leftover_selection(&audit, std::slice::from_ref(&normal), "")
                .is_ok()
        );
        assert!(authorize_uninstall_leftover_selection(&audit, &[], "").is_err());
        assert!(
            authorize_uninstall_leftover_selection(&audit, std::slice::from_ref(&high), "")
                .is_err()
        );
        assert!(authorize_uninstall_leftover_selection(
            &audit,
            std::slice::from_ref(&high),
            UNINSTALL_LEFTOVER_RISK_CONFIRMATION
        )
        .is_ok());
        assert!(authorize_uninstall_leftover_selection(
            &audit,
            &[normal.clone(), normal.clone()],
            ""
        )
        .is_err());
        assert!(authorize_uninstall_leftover_selection(
            &audit,
            &[candidate(UninstallLeftoverRisk::Normal, r"C:\Apps\Changed")],
            ""
        )
        .is_err());
        assert!(authorize_uninstall_leftover_selection(
            &audit,
            &[candidate(
                UninstallLeftoverRisk::Blocked,
                r"C:\Windows\System32\drivers"
            )],
            UNINSTALL_LEFTOVER_RISK_CONFIRMATION
        )
        .is_err());
    }
}
