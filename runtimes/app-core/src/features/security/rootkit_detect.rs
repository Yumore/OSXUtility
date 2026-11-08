use crate::error::AppError;
use std::collections::BTreeSet;

const COMMON_HOSTS_DOMAINS: [&str; 9] = [
    "google.com",
    "facebook.com",
    "microsoft.com",
    "windowsupdate.com",
    "kaspersky.com",
    "avast.com",
    "norton.com",
    "mcafee.com",
    "malwarebytes.com",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootkitFinding {
    pub kind: String,
    pub name: String,
    pub description: String,
    pub risk_level: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootkitCheckResult {
    pub check: String,
    pub scanned_count: u64,
    pub available: bool,
    pub findings: Vec<RootkitFinding>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RootkitStatus {
    Success,
    Partial,
    Failure,
}

impl RootkitStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Failure => "Failure",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RootkitDetectionResult {
    pub status: RootkitStatus,
    pub checks: Vec<RootkitCheckResult>,
    pub total_findings: usize,
    pub message: String,
}

pub trait RootkitAuditProvider: Send + Sync {
    fn toolhelp_process_ids(&self) -> Result<Vec<u32>, AppError>;
    fn cim_process_ids(&self) -> Result<Vec<u32>, AppError>;
    fn services(&self) -> Result<Vec<(String, String)>, AppError>;
    fn startup_items(&self) -> Result<Vec<(String, String)>, AppError>;
    fn hosts_file(&self) -> Result<Option<(String, String)>, AppError>;
    fn running_driver_names(&self) -> Result<Vec<String>, AppError>;
}

pub fn run_rootkit_detection(provider: &dyn RootkitAuditProvider) -> RootkitDetectionResult {
    let checks = vec![
        scan_hidden_processes(provider),
        scan_services(provider),
        scan_startup_items(provider),
        scan_hosts(provider),
        scan_drivers(provider),
    ];
    let total_findings = checks.iter().map(|check| check.findings.len()).sum();
    let available = checks.iter().filter(|check| check.available).count();
    let has_findings = total_findings > 0;
    let status = if available == 0 {
        RootkitStatus::Failure
    } else if available < checks.len() || has_findings {
        RootkitStatus::Partial
    } else {
        RootkitStatus::Success
    };
    let message = match status {
        RootkitStatus::Success => "Rootkit 检查完成，未发现可疑项。",
        RootkitStatus::Partial if has_findings => {
            "Rootkit 检查发现可疑项或部分检查不可用，请逐项核验。"
        }
        RootkitStatus::Partial => "Rootkit 检查部分完成，部分检查不可用。",
        RootkitStatus::Failure => "Rootkit 检查未能完成；所有检查均不可用。",
    }
    .to_owned();
    RootkitDetectionResult {
        status,
        checks,
        total_findings,
        message,
    }
}

fn scan_hidden_processes(provider: &dyn RootkitAuditProvider) -> RootkitCheckResult {
    let first = match provider.toolhelp_process_ids() {
        Ok(ids) => ids.into_iter().collect::<BTreeSet<_>>(),
        Err(error) => return failed_check("隐藏进程检测", error),
    };
    let cim = match provider.cim_process_ids() {
        Ok(ids) => ids.into_iter().collect::<BTreeSet<_>>(),
        Err(error) => return failed_check("隐藏进程检测", error),
    };
    let second = match provider.toolhelp_process_ids() {
        Ok(ids) => ids.into_iter().collect::<BTreeSet<_>>(),
        Err(error) => return failed_check("隐藏进程检测", error),
    };
    let third = match provider.toolhelp_process_ids() {
        Ok(ids) => ids.into_iter().collect::<BTreeSet<_>>(),
        Err(error) => return failed_check("隐藏进程检测", error),
    };
    let findings = hidden_process_candidates(&cim, &[first, second, third])
        .into_iter()
        .map(|pid| RootkitFinding {
            kind: "隐藏进程".to_owned(),
            name: format!("PID: {pid}"),
            description: "该进程出现在 WMI 枚举中，但未出现在两次 Toolhelp32 枚举中。".to_owned(),
            risk_level: 3,
        })
        .collect();
    RootkitCheckResult {
        check: "隐藏进程检测".to_owned(),
        scanned_count: cim.len() as u64,
        available: true,
        findings,
        error: None,
    }
}

fn hidden_process_candidates(cim: &BTreeSet<u32>, process_snapshots: &[BTreeSet<u32>]) -> Vec<u32> {
    let visible = process_snapshots
        .iter()
        .flat_map(|snapshot| snapshot.iter().copied())
        .collect::<BTreeSet<_>>();
    cim.difference(&visible).copied().collect()
}

fn scan_services(provider: &dyn RootkitAuditProvider) -> RootkitCheckResult {
    match provider.services() {
        Ok(items) => {
            let findings = items
                .iter()
                .filter(|(_, path)| suspicious_path(path))
                .map(|(name, path)| RootkitFinding {
                    kind: "可疑服务".to_owned(),
                    name: name.clone(),
                    description: format!("服务路径位于可疑位置：{path}"),
                    risk_level: 2,
                })
                .collect();
            available_check("可疑服务检测", items.len(), findings)
        }
        Err(error) => failed_check("可疑服务检测", error),
    }
}

fn scan_startup_items(provider: &dyn RootkitAuditProvider) -> RootkitCheckResult {
    match provider.startup_items() {
        Ok(items) => {
            let findings = items
                .iter()
                .filter(|(_, value)| suspicious_startup_value(value))
                .map(|(name, value)| RootkitFinding {
                    kind: "可疑启动项".to_owned(),
                    name: name.clone(),
                    description: value.clone(),
                    risk_level: 2,
                })
                .collect();
            available_check("启动项检测", items.len(), findings)
        }
        Err(error) => failed_check("启动项检测", error),
    }
}

fn scan_hosts(provider: &dyn RootkitAuditProvider) -> RootkitCheckResult {
    match provider.hosts_file() {
        Ok(None) => RootkitCheckResult {
            check: "Hosts 文件检测".to_owned(),
            scanned_count: 0,
            available: false,
            findings: Vec::new(),
            error: Some("Windows Hosts 文件不可用。".to_owned()),
        },
        Ok(Some((path, contents))) => {
            let lines = contents.lines().collect::<Vec<_>>();
            let findings = lines
                .iter()
                .filter(|line| suspicious_hosts_line(line))
                .map(|line| RootkitFinding {
                    kind: "Hosts 劫持".to_owned(),
                    name: (*line).to_owned(),
                    description: format!("Hosts 文件中的可疑条目：{path}"),
                    risk_level: 3,
                })
                .collect();
            available_check("Hosts 文件检测", lines.len(), findings)
        }
        Err(error) => failed_check("Hosts 文件检测", error),
    }
}

fn scan_drivers(provider: &dyn RootkitAuditProvider) -> RootkitCheckResult {
    match provider.running_driver_names() {
        Ok(names) => {
            let findings = names
                .iter()
                .filter(|name| suspicious_driver_name(name))
                .map(|name| RootkitFinding {
                    kind: "可疑驱动".to_owned(),
                    name: name.clone(),
                    description: format!("驱动名称包含可疑关键词：{name}"),
                    risk_level: 3,
                })
                .collect();
            available_check("可疑驱动检测", names.len(), findings)
        }
        Err(error) => failed_check("可疑驱动检测", error),
    }
}

fn available_check(
    check: &str,
    scanned_count: usize,
    findings: Vec<RootkitFinding>,
) -> RootkitCheckResult {
    RootkitCheckResult {
        check: check.to_owned(),
        scanned_count: scanned_count as u64,
        available: true,
        findings,
        error: None,
    }
}

fn failed_check(check: &str, error: AppError) -> RootkitCheckResult {
    RootkitCheckResult {
        check: check.to_owned(),
        scanned_count: 0,
        available: false,
        findings: Vec::new(),
        error: Some(error.to_string()),
    }
}

pub fn suspicious_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.contains("\\temp\\") || lower.contains("\\appdata\\local\\temp")
}

pub fn suspicious_startup_value(value: &str) -> bool {
    let lower = value.to_lowercase();
    lower.contains("\\temp\\") || lower.contains("\\appdata\\local\\temp") || lower.contains(".tmp")
}

pub fn suspicious_hosts_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return false;
    }
    let lower = trimmed.to_lowercase();
    if ["127.0.0.1", "::1", "0.0.0.0"]
        .iter()
        .any(|address| lower.contains(address))
    {
        return false;
    }
    COMMON_HOSTS_DOMAINS
        .iter()
        .any(|domain| lower.contains(domain))
}

pub fn suspicious_driver_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["hide", "hook", "stealth", "rootkit"]
        .iter()
        .any(|keyword| lower.contains(keyword))
}

#[cfg(test)]
mod tests {
    use super::{
        hidden_process_candidates, run_rootkit_detection, suspicious_driver_name,
        suspicious_hosts_line, suspicious_path, suspicious_startup_value, RootkitAuditProvider,
        RootkitStatus,
    };
    use crate::error::AppError;
    use std::collections::BTreeSet;

    struct FakeProvider;

    impl RootkitAuditProvider for FakeProvider {
        fn toolhelp_process_ids(&self) -> Result<Vec<u32>, AppError> {
            Ok(vec![10, 20])
        }
        fn cim_process_ids(&self) -> Result<Vec<u32>, AppError> {
            Ok(vec![10, 20, 30])
        }
        fn services(&self) -> Result<Vec<(String, String)>, AppError> {
            Ok(vec![("svc".to_owned(), r"C:\Temp\bad.exe".to_owned())])
        }
        fn startup_items(&self) -> Result<Vec<(String, String)>, AppError> {
            Ok(vec![("entry".to_owned(), "C:\\app.tmp".to_owned())])
        }
        fn hosts_file(&self) -> Result<Option<(String, String)>, AppError> {
            Ok(Some(("hosts".to_owned(), "8.8.8.8 google.com".to_owned())))
        }
        fn running_driver_names(&self) -> Result<Vec<String>, AppError> {
            Ok(vec!["stealthdrv.sys".to_owned()])
        }
    }

    #[test]
    fn matches_legacy_suspicious_path_and_startup_rules_case_insensitively() {
        assert!(suspicious_path(r"C:\Users\A\AppData\Local\Temp\x.exe"));
        assert!(!suspicious_path(r"C:\Windows\System32\x.exe"));
        assert!(suspicious_startup_value("C:\\Temp\\x.exe"));
        assert!(suspicious_startup_value("loader.TMP"));
        assert!(!suspicious_startup_value("C:\\Program Files\\app.exe"));
    }

    #[test]
    fn ignores_local_hosts_mappings_and_comments_but_finds_public_hijacks() {
        assert!(!suspicious_hosts_line("# 8.8.8.8 google.com"));
        assert!(!suspicious_hosts_line("127.0.0.1 google.com"));
        assert!(!suspicious_hosts_line("::1 microsoft.com"));
        assert!(suspicious_hosts_line("8.8.8.8 GOOGLE.COM"));
    }

    #[test]
    fn flags_driver_keywords_and_reports_hidden_processes() {
        assert!(suspicious_driver_name("RootKitMini.sys"));
        assert!(!suspicious_driver_name("disk.sys"));
        let result = run_rootkit_detection(&FakeProvider);
        assert_eq!(result.status, RootkitStatus::Partial);
        assert_eq!(result.total_findings, 5);
        assert_eq!(result.checks[0].findings[0].name, "PID: 30");
    }

    #[test]
    fn discards_processes_seen_by_a_later_snapshot_to_reduce_race_findings() {
        let cim = BTreeSet::from([10, 20, 30]);
        let snapshots = [
            BTreeSet::from([10]),
            BTreeSet::from([10, 20]),
            BTreeSet::from([10, 20]),
        ];
        assert_eq!(hidden_process_candidates(&cim, &snapshots), vec![30]);
    }
}
