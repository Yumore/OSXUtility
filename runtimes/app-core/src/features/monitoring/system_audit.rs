use crate::cleanup_audit::{summarize_candidates, CleanupAudit, CleanupAuditProvider};
use crate::defender_status::{DefenderStatus, DefenderStatusProvider};
use crate::error::AppError;
use crate::installed_applications::{
    build_migration_preflight, InstalledApplicationsAudit, InstalledApplicationsProvider,
    MigrationCandidatePreflight,
};
use crate::platform::{PlatformInfo, PlatformSnapshot};
use crate::status::OperationStatus;
use crate::windows_version::{WindowsVersionProvider, WindowsVersionStatus};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DriveCapacity {
    pub root: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemMetrics {
    pub architecture: String,
    pub logical_processors: u32,
    pub total_memory_bytes: u64,
    pub available_memory_bytes: u64,
    pub system_drive: DriveCapacity,
    pub destination_drive: Option<DriveCapacity>,
}

pub trait SystemMetricsProvider: Send + Sync {
    fn collect(&self) -> Result<SystemMetrics, AppError>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemAuditResult {
    pub platform: PlatformSnapshot,
    pub metrics: SystemMetrics,
    pub defender: DefenderStatus,
    pub windows_version: WindowsVersionStatus,
    pub installed_applications: InstalledApplicationsAudit,
    pub migration_preflight: Vec<MigrationCandidatePreflight>,
    pub cleanup_audit: CleanupAudit,
    pub status: OperationStatus,
    pub summary: String,
    pub details: Vec<String>,
    pub started_at_unix_millis: u128,
    pub finished_at_unix_millis: u128,
}

pub fn run_system_audit(
    platform: &dyn PlatformInfo,
    metrics_provider: &dyn SystemMetricsProvider,
    defender_provider: &dyn DefenderStatusProvider,
    windows_version_provider: &dyn WindowsVersionProvider,
    applications_provider: &dyn InstalledApplicationsProvider,
    cleanup_provider: &dyn CleanupAuditProvider,
) -> Result<SystemAuditResult, AppError> {
    run_system_audit_with_config_directory(
        platform,
        metrics_provider,
        defender_provider,
        windows_version_provider,
        applications_provider,
        cleanup_provider,
        None,
    )
}

pub fn run_system_audit_with_config_directory(
    platform: &dyn PlatformInfo,
    metrics_provider: &dyn SystemMetricsProvider,
    defender_provider: &dyn DefenderStatusProvider,
    windows_version_provider: &dyn WindowsVersionProvider,
    applications_provider: &dyn InstalledApplicationsProvider,
    cleanup_provider: &dyn CleanupAuditProvider,
    config_directory: Option<&Path>,
) -> Result<SystemAuditResult, AppError> {
    let started_at_unix_millis = unix_millis(SystemTime::now());
    let platform_snapshot = platform
        .snapshot()
        .map_err(|error| error.at_stage("读取平台状态"))?;
    let metrics = metrics_provider
        .collect()
        .map_err(|error| error.at_stage("采集只读系统信息"))?;
    let defender = defender_provider.collect();
    let windows_version = windows_version_provider.collect();
    let installed_applications = applications_provider.collect_with_config_directory(
        &metrics.system_drive.root,
        metrics
            .destination_drive
            .as_ref()
            .map(|drive| drive.root.as_str()),
        config_directory,
    );
    let cleanup_audit = cleanup_provider
        .collect_with_config_directory(&metrics.system_drive.root, config_directory);
    let migration_preflight = build_migration_preflight(
        &installed_applications.portable_candidates,
        metrics
            .destination_drive
            .as_ref()
            .map(|drive| drive.available_bytes),
    );
    let mut details = vec![
        format!(
            "当前进程管理员权限：{}。",
            if platform_snapshot.elevated {
                "是"
            } else {
                "否"
            }
        ),
        format!(
            "架构：{}；逻辑处理器：{}。",
            metrics.architecture, metrics.logical_processors
        ),
        format!(
            "内存：总计 {} 字节，可用 {} 字节。",
            metrics.total_memory_bytes, metrics.available_memory_bytes
        ),
        format!(
            "系统盘 {}：总计 {} 字节，可用 {} 字节。",
            metrics.system_drive.root,
            metrics.system_drive.total_bytes,
            metrics.system_drive.available_bytes
        ),
    ];
    if let Some(destination_drive) = &metrics.destination_drive {
        details.push(format!(
            "目标盘 {}：总计 {} 字节，可用 {} 字节。",
            destination_drive.root,
            destination_drive.total_bytes,
            destination_drive.available_bytes
        ));
    } else {
        details.push("未检测到 D: 目标盘；已跳过目标盘容量查询。".to_owned());
    }
    match &defender {
        DefenderStatus::Available(state) => {
            details.push(format!(
                "Defender：服务{}、防病毒{}、实时防护{}；快速扫描距今{}；完整扫描距今{}；签名版本{}。",
                enabled_label(state.service_enabled),
                enabled_label(state.antivirus_enabled),
                enabled_label(state.real_time_protection_enabled),
                optional_days(state.quick_scan_age_days),
                optional_days(state.full_scan_age_days),
                state.signature_version.as_deref().unwrap_or("未知")
            ));
        }
        DefenderStatus::Unavailable { reason } => {
            details.push(format!("Defender 状态不可用：{reason}"));
        }
    }
    match &windows_version {
        WindowsVersionStatus::Available(version) => details.push(format!(
            "操作系统：{}（{}）{} build {}.{}；服务器版本：{}；Windows 10+：{}；Windows 11+：{}。",
            version.version_label,
            version.product_name,
            version
                .display_version
                .as_deref()
                .or(version.release_id.as_deref())
                .map(|value| format!(" {value}"))
                .unwrap_or_default(),
            version.build_number,
            version
                .update_build_revision
                .map(|value| value.to_string())
                .unwrap_or_else(|| "?".to_owned()),
            if version.is_server { "是" } else { "否" },
            if version.is_windows_10_or_later {
                "是"
            } else {
                "否"
            },
            if version.is_windows_11_or_later {
                "是"
            } else {
                "否"
            }
        )),
        WindowsVersionStatus::Unavailable { reason } => {
            details.push(format!("Windows 版本信息不可用：{reason}"));
        }
    }
    details.push(format!(
        "已安装应用：{} 项；需要手动重装 {} 项；未确认 {} 项。",
        installed_applications.applications.len(),
        installed_applications.manual_reinstall_required_count,
        installed_applications.unacknowledged_installed_count
    ));
    for application in &installed_applications.applications {
        details.push(format!(
            "应用：{}；位置：{}；分类：{}；手动重装确认：{}。",
            application.name,
            if application.install_location.is_empty() {
                "未知".to_owned()
            } else {
                redact_user_profile_path(&application.install_location)
            },
            application.classification.as_str(),
            if application.acknowledged {
                "是"
            } else {
                "否"
            }
        ));
    }
    if let Some(reason) = &installed_applications.configuration_error {
        details.push(format!("迁移允许列表配置不可用：{reason}"));
    }
    details.push(format!(
        "便携应用候选：{} 项待处理；清理就绪：{}。",
        installed_applications.pending_portable_candidates_count,
        if installed_applications.ready_for_cleanup {
            "是"
        } else {
            "否"
        }
    ));
    for candidate in &installed_applications.portable_candidates {
        details.push(format!(
            "便携候选：{}；状态：{}；源：{}；目标：{}；大小：{} 字节；原因：{}。",
            candidate.name,
            if candidate.eligible {
                "Eligible"
            } else {
                "Excluded"
            },
            redact_user_profile_path(&candidate.source_path),
            redact_user_profile_path(&candidate.target_path),
            candidate.byte_count,
            candidate.reason
        ));
    }
    for candidate in &migration_preflight {
        details.push(format!(
            "迁移空间预检：{}；候选：{}；可用：{} 字节；需求：{} 字节；原因：{}。",
            candidate.space_status.as_str(),
            candidate.name,
            candidate
                .available_bytes
                .map(|bytes| bytes.to_string())
                .unwrap_or_else(|| "未检查".to_owned()),
            candidate
                .required_bytes
                .map(|bytes| bytes.to_string())
                .unwrap_or_else(|| "未检查".to_owned()),
            candidate.reason,
        ));
    }
    let cleanup_summaries = summarize_candidates(&cleanup_audit.candidates);
    let cleanup_file_count: usize = cleanup_summaries
        .iter()
        .map(|summary| summary.file_count)
        .sum();
    let cleanup_byte_count: u64 = cleanup_summaries
        .iter()
        .map(|summary| summary.byte_count)
        .sum();
    details.push(format!(
        "清理预览：{cleanup_file_count} 个过期文件，共 {cleanup_byte_count} 字节；仅列出候选，未移动或删除。"
    ));
    for summary in cleanup_summaries {
        details.push(format!(
            "清理类别：{}；文件：{}；大小：{} 字节。",
            summary.category, summary.file_count, summary.byte_count
        ));
    }
    if let Some(reason) = &cleanup_audit.configuration_error {
        details.push(format!("清理策略不可用：{reason}"));
    }
    for reason in &cleanup_audit.scan_errors {
        details.push(format!("清理目录扫描受限：{reason}"));
    }
    details.push(
        "当前已迁移系统、磁盘、Defender、Windows 版本、已安装应用盘点与便携应用候选预检；清理执行和完整报告仍未迁移。"
            .to_owned(),
    );

    let finished_at_unix_millis = unix_millis(SystemTime::now());
    Ok(SystemAuditResult {
        platform: platform_snapshot,
        metrics,
        defender,
        windows_version,
        installed_applications,
        migration_preflight,
        cleanup_audit,
        status: OperationStatus::Partial,
        summary: "设备只读检查完成（阶段 2 部分迁移）。".to_owned(),
        details,
        started_at_unix_millis,
        finished_at_unix_millis,
    })
}

fn unix_millis(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn enabled_label(enabled: bool) -> &'static str {
    if enabled {
        "已启用"
    } else {
        "未启用"
    }
}

fn optional_days(days: Option<u32>) -> String {
    days.map(|value| format!("{value} 天"))
        .unwrap_or_else(|| "未知".to_owned())
}

pub fn redact_user_profile_path(path: &str) -> String {
    let profile_redacted = std::env::var("USERPROFILE")
        .ok()
        .map(|profile| redact_path_with_profile(path, &profile))
        .filter(|redacted| redacted != path);
    profile_redacted.unwrap_or_else(|| redact_any_user_profile_path(path))
}

fn redact_path_with_profile(path: &str, profile: &str) -> String {
    let Some(prefix) = path.get(..profile.len()) else {
        return path.to_owned();
    };
    if !prefix.eq_ignore_ascii_case(profile) {
        return path.to_owned();
    }
    format!("<USERPROFILE>{}", &path[profile.len()..])
}

fn redact_any_user_profile_path(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if !lower
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        || !lower
            .as_bytes()
            .get(1)
            .is_some_and(|character| *character == b':')
        || !lower[2..].starts_with("\\users\\")
    {
        return path.to_owned();
    }
    let Some(users_start) = lower.find("\\users\\") else {
        return path.to_owned();
    };
    let user_start = users_start + "\\users\\".len();
    let Some(user_end_offset) = lower[user_start..].find('\\') else {
        return "<USERPROFILE>".to_owned();
    };
    format!("<USERPROFILE>{}", &path[user_start + user_end_offset..])
}

#[cfg(test)]
mod tests {
    use super::{
        redact_any_user_profile_path, redact_path_with_profile, run_system_audit, DriveCapacity,
        SystemMetrics, SystemMetricsProvider,
    };
    use crate::cleanup_audit::{CleanupAudit, CleanupAuditProvider};
    use crate::defender_status::{DefenderStatus, DefenderStatusProvider, DefenderStatusSnapshot};
    use crate::error::AppError;
    use crate::installed_applications::{
        ApplicationClassification, InstalledApplication, InstalledApplicationsAudit,
        InstalledApplicationsProvider,
    };
    use crate::platform::{PlatformInfo, PlatformSnapshot};
    use crate::status::OperationStatus;
    use crate::windows_version::{
        WindowsVersionInfo, WindowsVersionProvider, WindowsVersionStatus,
    };

    struct FakePlatform;

    impl PlatformInfo for FakePlatform {
        fn snapshot(&self) -> Result<PlatformSnapshot, AppError> {
            Ok(PlatformSnapshot {
                name: "Windows 测试环境".to_owned(),
                supported: true,
                elevated: false,
            })
        }
    }

    struct FakeMetrics;

    struct FakeDefender;

    struct FakeWindowsVersion;

    struct FakeApplications;
    struct FakeCleanup;

    #[test]
    fn redacts_user_profile_paths_case_insensitively() {
        assert_eq!(
            redact_path_with_profile("c:\\users\\alice\\AppData", "C:\\Users\\Alice"),
            "<USERPROFILE>\\AppData"
        );
        assert_eq!(
            redact_path_with_profile("D:\\Apps\\Example", "C:\\Users\\Alice"),
            "D:\\Apps\\Example"
        );
        assert_eq!(
            redact_any_user_profile_path("C:\\Users\\Bob\\Documents"),
            "<USERPROFILE>\\Documents"
        );
    }

    impl CleanupAuditProvider for FakeCleanup {
        fn collect(&self, _system_drive_root: &str) -> CleanupAudit {
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }

    impl InstalledApplicationsProvider for FakeApplications {
        fn collect(
            &self,
            _system_drive_root: &str,
            _destination_drive_root: Option<&str>,
        ) -> InstalledApplicationsAudit {
            InstalledApplicationsAudit {
                applications: vec![InstalledApplication {
                    name: "Example App".to_owned(),
                    publisher: "Example Publisher".to_owned(),
                    version: "1.2.3".to_owned(),
                    install_location: "C:\\Program Files\\Example".to_owned(),
                    classification: ApplicationClassification::ManualReinstallRequired,
                    acknowledged: false,
                }],
                portable_candidates: Vec::new(),
                manual_reinstall_required_count: 1,
                unacknowledged_installed_count: 1,
                pending_portable_candidates_count: 0,
                ready_for_cleanup: false,
                configuration_error: None,
            }
        }
    }

    struct UnavailableWindowsVersion;

    impl WindowsVersionProvider for UnavailableWindowsVersion {
        fn collect(&self) -> WindowsVersionStatus {
            WindowsVersionStatus::Unavailable {
                reason: "测试环境注册表访问失败".to_owned(),
            }
        }
    }

    impl WindowsVersionProvider for FakeWindowsVersion {
        fn collect(&self) -> WindowsVersionStatus {
            WindowsVersionStatus::Available(WindowsVersionInfo {
                product_name: "Windows 11 Pro".to_owned(),
                version_label: "Windows 11".to_owned(),
                display_version: Some("24H2".to_owned()),
                release_id: None,
                build_number: 26100,
                update_build_revision: Some(100),
                is_server: false,
                is_windows_10_or_later: true,
                is_windows_11_or_later: true,
            })
        }
    }

    impl DefenderStatusProvider for FakeDefender {
        fn collect(&self) -> DefenderStatus {
            DefenderStatus::Available(DefenderStatusSnapshot {
                service_enabled: true,
                antivirus_enabled: true,
                real_time_protection_enabled: false,
                quick_scan_age_days: Some(1),
                full_scan_age_days: None,
                signature_version: Some("test".to_owned()),
            })
        }
    }

    struct UnavailableDefender;

    impl DefenderStatusProvider for UnavailableDefender {
        fn collect(&self) -> DefenderStatus {
            DefenderStatus::Unavailable {
                reason: "测试环境不支持".to_owned(),
            }
        }
    }

    impl SystemMetricsProvider for FakeMetrics {
        fn collect(&self) -> Result<SystemMetrics, AppError> {
            Ok(SystemMetrics {
                architecture: "x86_64".to_owned(),
                logical_processors: 8,
                total_memory_bytes: 16_000,
                available_memory_bytes: 8_000,
                system_drive: DriveCapacity {
                    root: "C:\\".to_owned(),
                    total_bytes: 100_000,
                    available_bytes: 50_000,
                },
                destination_drive: None,
            })
        }
    }

    #[test]
    fn missing_destination_drive_is_reported_as_skipped_and_audit_stays_partial() {
        let audit = run_system_audit(
            &FakePlatform,
            &FakeMetrics,
            &FakeDefender,
            &FakeWindowsVersion,
            &FakeApplications,
            &FakeCleanup,
        )
        .expect("audit succeeds");
        assert_eq!(audit.status, OperationStatus::Partial);
        assert!(audit
            .details
            .iter()
            .any(|detail| detail.contains("未检测到 D:")));
        assert!(audit
            .details
            .iter()
            .any(|detail| detail.contains("仍未迁移")));
        assert!(audit
            .details
            .iter()
            .any(|detail| detail.contains("Defender：服务已启用")));
        assert!(audit
            .details
            .iter()
            .any(|detail| detail.contains("Windows 11（Windows 11 Pro） 24H2 build 26100.100")));
        assert!(audit
            .details
            .iter()
            .any(|detail| detail.contains("已安装应用：1 项；需要手动重装 1 项；未确认 1 项")));
    }

    #[test]
    fn unavailable_defender_does_not_fail_read_only_audit() {
        let audit = run_system_audit(
            &FakePlatform,
            &FakeMetrics,
            &UnavailableDefender,
            &FakeWindowsVersion,
            &FakeApplications,
            &FakeCleanup,
        )
        .expect("audit succeeds");
        assert!(matches!(audit.defender, DefenderStatus::Unavailable { .. }));
        assert!(audit
            .details
            .iter()
            .any(|detail| detail.contains("Defender 状态不可用")));
    }

    #[test]
    fn unavailable_windows_version_does_not_fail_read_only_audit() {
        let audit = run_system_audit(
            &FakePlatform,
            &FakeMetrics,
            &FakeDefender,
            &UnavailableWindowsVersion,
            &FakeApplications,
            &FakeCleanup,
        )
        .expect("audit succeeds");
        assert!(matches!(
            audit.windows_version,
            WindowsVersionStatus::Unavailable { .. }
        ));
        assert!(audit
            .details
            .iter()
            .any(|detail| detail.contains("Windows 版本信息不可用")));
    }
}
