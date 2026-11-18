use crate::cancellation::CancellationToken;

pub const KUDU_SYSTEM_CLEANER_MAX_ITEMS: usize = 100_000;
pub const KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION: &str = "RECYCLE-SELECTED-KUDU-SYSTEM-FILES";

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum KuduSystemManagedCleanupAction {
    DeliveryOptimization,
    WindowsComponents,
    DockerBuildCache,
    PnpmUnusedPackages,
    UvUnusedPackages,
    DatabaseOptimization,
    OrphanedEnvironmentEntry,
}

impl KuduSystemManagedCleanupAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::DeliveryOptimization => "Delivery Optimization Cache",
            Self::WindowsComponents => "Windows Component Cleanup",
            Self::DockerBuildCache => "Docker Build Cache",
            Self::PnpmUnusedPackages => "pnpm Unused Packages",
            Self::UvUnusedPackages => "uv Unused Packages",
            Self::DatabaseOptimization => "SQLite Database Optimization",
            Self::OrphanedEnvironmentEntry => "Orphaned Environment Entry",
        }
    }

    pub fn confirmation_phrase(self) -> &'static str {
        match self {
            Self::DeliveryOptimization => "CLEAN-KUDU-DELIVERY-OPTIMIZATION",
            Self::WindowsComponents => "CLEAN-KUDU-WINDOWS-COMPONENTS",
            Self::DockerBuildCache => "CLEAN-KUDU-DOCKER-BUILD-CACHE",
            Self::PnpmUnusedPackages => "CLEAN-KUDU-PNPM-STORE",
            Self::UvUnusedPackages => "CLEAN-KUDU-UV-CACHE",
            Self::DatabaseOptimization => "OPTIMIZE-KUDU-DATABASE",
            Self::OrphanedEnvironmentEntry => "CLEAN-KUDU-ORPHANED-ENVIRONMENT",
        }
    }

    pub fn impact(self) -> &'static str {
        match self {
            Self::DeliveryOptimization => {
                "通过 Windows 自带的 Delivery Optimization 磁盘清理处理器清理可释放项目；由系统处理器确定范围，不直接删除缓存目录。"
            }
            Self::WindowsComponents => {
                "分析后运行 DISM StartComponentCleanup；不使用 ResetBase，已删除的旧组件版本不能由本工具恢复。"
            }
            Self::DockerBuildCache => {
                "仅清理当前本机 Docker engine 中闲置至少 7 天的 build cache，并保留 10 GB；不会删除容器、镜像或卷。"
            }
            Self::PnpmUnusedPackages => {
                "运行 pnpm store prune，移除 pnpm 判定未被项目引用的包；缓存位置改变时必须重新扫描。"
            }
            Self::UvUnusedPackages => {
                "运行 uv cache prune，清理 uv 管理的缓存；缓存位置改变时必须重新扫描。"
            }
            Self::DatabaseOptimization => {
                "仅对扫描时识别的 SQLite 数据库执行 VACUUM；数据库内容保留，文件会被重写。运行中的应用可能持锁，锁定时会跳过。"
            }
            Self::OrphanedEnvironmentEntry => {
                "仅移除指向不存在目录的开发环境变量或 PATH 项；执行前会重新读取注册表并核对原值。系统 PATH 至少保留一项。"
            }
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum KuduSystemManagedCleanupIdentity {
    #[default]
    None,
    PackageCachePath(String),
    DockerEngine {
        context: String,
        endpoint: String,
        daemon_id: String,
    },
    SqliteDatabase {
        path: String,
        size_bytes: u64,
        modified_unix_ms: u64,
        volume_serial: u32,
        file_index: u64,
        link_count: u32,
    },
    WindowsEnvironmentEntry {
        scope: String,
        variable: String,
        value: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduSystemManagedCleanupTarget {
    pub action: KuduSystemManagedCleanupAction,
    pub subcategory: String,
    pub identity: KuduSystemManagedCleanupIdentity,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduSystemManagedCleanupOutcome {
    pub action: Option<KuduSystemManagedCleanupAction>,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub elapsed_milliseconds: u64,
    pub output: String,
    pub summary: String,
}

pub trait KuduSystemManagedCleanupProvider: Send + Sync {
    fn discover_app_actions(
        &self,
        cancellation: &CancellationToken,
    ) -> Vec<KuduSystemManagedCleanupTarget>;

    fn execute(
        &self,
        target: &KuduSystemManagedCleanupTarget,
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
    ) -> Result<KuduSystemManagedCleanupOutcome, String>;
}

pub fn managed_cleanup_authorized(
    action: KuduSystemManagedCleanupAction,
    confirmed: bool,
    confirmation: &str,
) -> bool {
    confirmed && confirmation == action.confirmation_phrase()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduSystemCleanItem {
    pub id: String,
    pub subcategory: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_unix_ms: u64,
    pub recency_cutoff_unix_ms: u64,
    pub bypass_recency_cutoff: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduSystemCleanTargetResult {
    pub subcategory: String,
    pub optional_cache_reset: bool,
    pub items: Vec<KuduSystemCleanItem>,
    pub total_size_bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduSystemCleanScanResult {
    pub scan_id: String,
    pub targets: Vec<KuduSystemCleanTargetResult>,
    pub app_space_inventory: Vec<KuduAppSpaceInstalledProgram>,
    pub app_space_inventory_available: bool,
    pub app_space_inventory_scan_error_count: usize,
    pub app_space_inventory_omitted_count: usize,
    pub managed_actions: Vec<KuduSystemManagedCleanupTarget>,
    pub native_managed_actions_allowed: bool,
    pub skipped_for_elevation: Vec<String>,
    pub unsupported_targets: Vec<String>,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduAppSpaceInstalledProgram {
    pub name: String,
    pub publisher: String,
    pub estimated_size_bytes: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduSystemCleanProgress {
    pub current_path: String,
    pub completed_targets: usize,
    pub total_targets: usize,
    pub items_found: usize,
    pub bytes_found: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduSystemCleanExecutionResult {
    pub recycled_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub bytes_recovered: u64,
    pub browser_processes_terminated: Vec<String>,
    pub browser_process_termination_failures: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduSystemCleanRetryResult {
    pub scan_id: String,
    pub items: Vec<KuduSystemCleanItem>,
    pub execution: KuduSystemCleanExecutionResult,
}

pub trait KuduSystemCleanerProvider: Send + Sync {
    fn scan(
        &self,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduSystemCleanProgress),
    ) -> Result<KuduSystemCleanScanResult, String>;

    fn recycle_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        confirmation: &str,
        close_browsers_before_clean: bool,
    ) -> Result<KuduSystemCleanExecutionResult, String>;

    fn cache_failed_cleanup_receipt(
        &self,
        _receipt_id: &str,
        _scan_id: &str,
        _failed_ids: &[String],
    ) {
    }

    fn cleanup_receipt_retryable_count(&self, _receipt_id: &str) -> usize {
        0
    }

    fn retry_cleanup_receipt(
        &self,
        _receipt_id: &str,
        _confirmed: bool,
    ) -> Result<KuduSystemCleanRetryResult, String> {
        Err("Kudu 清理收据重试尚未由当前平台提供。".to_owned())
    }

    fn clear_cleanup_receipt_retries(&self) {}
}

pub fn validate_system_clean_request(
    scan_id: &str,
    ids: &[String],
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.is_empty() || scan_id.len() > 100 {
        return Err("Kudu 系统清理扫描会话无效。".to_owned());
    }
    if confirmation != KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION {
        return Err("Kudu 系统清理确认短语不匹配。".to_owned());
    }
    if ids.is_empty()
        || ids.len() > KUDU_SYSTEM_CLEANER_MAX_ITEMS
        || ids.iter().any(String::is_empty)
    {
        return Err("Kudu 系统清理选择无效。".to_owned());
    }
    Ok(())
}

pub fn validate_system_clean_scan(result: &KuduSystemCleanScanResult) -> Result<(), String> {
    if result.scan_id.is_empty() || result.scan_id.len() > 100 {
        return Err("Kudu 系统清理扫描会话无效。".to_owned());
    }
    let mut count = 0_usize;
    for target in &result.targets {
        if target.subcategory.is_empty() || target.subcategory.len() > 200 {
            return Err("Kudu 系统清理目标名称无效。".to_owned());
        }
        count = count.saturating_add(target.items.len());
        if count > KUDU_SYSTEM_CLEANER_MAX_ITEMS {
            return Err("Kudu 系统清理扫描结果超过安全上限。".to_owned());
        }
        for item in &target.items {
            if item.id.is_empty()
                || item.id.len() > 100
                || item.subcategory != target.subcategory
                || item.path.is_empty()
                || item.path.len() > 32 * 1024
            {
                return Err("Kudu 系统清理扫描项目无效。".to_owned());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        managed_cleanup_authorized, validate_system_clean_request, validate_system_clean_scan,
        KuduSystemCleanItem, KuduSystemCleanScanResult, KuduSystemCleanTargetResult,
        KuduSystemManagedCleanupAction, KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
    };

    #[test]
    fn scan_contract_rejects_empty_ids_and_targets_mismatched_with_their_items() {
        let mut result = KuduSystemCleanScanResult {
            scan_id: "scan-1".to_owned(),
            targets: vec![KuduSystemCleanTargetResult {
                subcategory: "User Temp Files".to_owned(),
                optional_cache_reset: false,
                items: vec![KuduSystemCleanItem {
                    id: "item-1".to_owned(),
                    subcategory: "Other".to_owned(),
                    path: "C:\\Temp\\file.tmp".to_owned(),
                    size_bytes: 12,
                    modified_unix_ms: 1,
                    recency_cutoff_unix_ms: 1,
                    bypass_recency_cutoff: false,
                    selected: true,
                }],
                total_size_bytes: 12,
            }],
            ..KuduSystemCleanScanResult::default()
        };
        assert!(validate_system_clean_scan(&result).is_err());
        result.targets[0].items[0].subcategory = "User Temp Files".to_owned();
        assert!(validate_system_clean_scan(&result).is_ok());
        result.targets[0].items[0].id.clear();
        assert!(validate_system_clean_scan(&result).is_err());
    }

    #[test]
    fn recycle_requires_a_live_scan_selection_and_exact_confirmation() {
        let ids = vec!["candidate-1".to_owned()];
        assert!(validate_system_clean_request(
            "scan-1",
            &ids,
            KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION
        )
        .is_ok());
        assert!(
            validate_system_clean_request("", &ids, KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION)
                .is_err()
        );
        assert!(validate_system_clean_request("scan-1", &ids, "yes").is_err());
        assert!(validate_system_clean_request(
            "scan-1",
            &[],
            KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION
        )
        .is_err());
    }

    #[test]
    fn managed_cleanup_requires_action_specific_confirmation() {
        let action = KuduSystemManagedCleanupAction::WindowsComponents;
        assert!(managed_cleanup_authorized(
            action,
            true,
            action.confirmation_phrase()
        ));
        assert!(!managed_cleanup_authorized(
            action,
            false,
            action.confirmation_phrase()
        ));
        assert!(!managed_cleanup_authorized(
            action,
            true,
            KuduSystemManagedCleanupAction::DeliveryOptimization.confirmation_phrase()
        ));
        for action in [
            KuduSystemManagedCleanupAction::DockerBuildCache,
            KuduSystemManagedCleanupAction::PnpmUnusedPackages,
            KuduSystemManagedCleanupAction::UvUnusedPackages,
            KuduSystemManagedCleanupAction::DatabaseOptimization,
            KuduSystemManagedCleanupAction::OrphanedEnvironmentEntry,
        ] {
            assert!(managed_cleanup_authorized(
                action,
                true,
                action.confirmation_phrase()
            ));
            assert!(!managed_cleanup_authorized(
                action,
                true,
                KuduSystemManagedCleanupAction::WindowsComponents.confirmation_phrase()
            ));
        }
    }
}
