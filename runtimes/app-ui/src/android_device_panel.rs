use app_core::android_adaptation::{
    generate_android_recipe_draft, summarize_android_adaptation_tsv, validate_android_recipe_draft,
    AndroidAdaptationTsvSummary, AndroidExplorationReport, AndroidRecipeDiagnostic,
    AndroidRecipeDiagnosticSeverity, AndroidRecipeDraft, AndroidToggleSelection,
    ANDROID_ADAPTATION_TSV_MAX_BYTES,
};
use app_core::android_app_update::{
    AndroidAppUpdateCheckResult, AndroidAppUpdateStatus, ANDROID_APP_RELEASE_PAGE,
    ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION,
};
use app_core::android_backup::{AndroidBackupEntry, AndroidBackupManifest};
use app_core::android_cleanup::{
    AndroidCleanupActionResult, AndroidCleanupComponent, AndroidCleanupPlan, AndroidObservedState,
};
use app_core::android_diagnostics::{
    AndroidDeviceCheckSummary, AndroidUiScanSummary, MAX_ANDROID_UI_SCAN_PAGES,
};
use app_core::android_finalize::{
    AndroidDeveloperShutdownPlan, AndroidDeveloperShutdownResult, AndroidStayAwakeRestorePlan,
    AndroidStayAwakeRestoreResult, AndroidUsbDebuggingShutdownState, ANDROID_DEV_OFF_CONFIRMATION,
    ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
};
use app_core::android_notification_channels::{
    AndroidNotificationChannelApplyResult, AndroidNotificationChannelObservedState,
    AndroidNotificationChannelPlan, AndroidNotificationChannelScan,
    AndroidNotificationChannelVerification, AndroidNotificationChannelVerificationRequest,
    ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
};
use app_core::android_quickapps::{
    AndroidLegacyQuickAppSettingBackup, AndroidQuickAppHandlerRecognition,
    AndroidQuickAppServicePlan, AndroidQuickAppServiceResult, AndroidQuickAppServiceState,
    AndroidQuickAppUsageReport, ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
};
use app_core::android_recipe::{
    select_android_recipe, AndroidBuildMatch, AndroidRecipeCatalog, AndroidRecipeFeatureSurface,
    AndroidRecipeImplementationStatus, AndroidRecipeMatchKind, AndroidRecipeMigrationGate,
    AndroidRecipeSourceEvidenceStatus,
};
use app_core::android_recipe_runner::AndroidRecipeCoverageReport;
use app_core::background_task::TaskOrigin;
use app_core::operation_id::OperationId;
use app_core::pause_token::{PauseStatus, PauseToken};
use app_core::status::{OperationStatus, Severity};
use app_core::{android_device::AndroidDeviceInfo, cancellation::CancellationToken};
use app_integration::{
    validate_adb_path, AndroidAdbCandidate, AndroidAdbProvider, AndroidAppVersionChecker,
    AndroidBackupProvider, AndroidBackupRequest, AndroidCleanupScanner, AndroidDeviceSession,
    AndroidDiagnosticsProvider, AndroidFinalizeProvider, AndroidLegacyBackupDiscovery,
    AndroidModelExplorer, AndroidNotificationChannelScanner, AndroidPlatformToolsInstaller,
    AndroidQuickAppServiceProvider, AndroidRecipeCatalogProvider,
};
use app_platform_windows::{
    AndroidAdaptationDraftEnvelope, AndroidAdaptationDraftSummary, AndroidBackupSummary,
    AndroidUsbDevice, WindowsAndroidAdaptationDraftStore, WindowsAndroidAdbSettingsStore,
    WindowsAndroidBackupStore, WindowsAndroidUsbDevices, WindowsAndroidUsbDriverInstaller,
};
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread;

fn redact_android_device_error(message: String, serial: &str) -> String {
    if serial.is_empty() {
        return message;
    }
    let redacted = message.replace(serial, "<已隐藏设备标识>");
    if redacted
        .to_ascii_lowercase()
        .contains(&serial.to_ascii_lowercase())
    {
        "Android 设备操作失败；错误详情已省略以保护设备标识。".to_owned()
    } else {
        redacted
    }
}

static ACTIVE_ANDROID_TASK_CONTROLS: OnceLock<Mutex<HashMap<OperationId, AndroidTaskControls>>> =
    OnceLock::new();

fn read_android_adaptation_tsv_summary(path: &Path) -> Result<AndroidAdaptationTsvSummary, String> {
    let file = std::fs::File::open(path)
        .map_err(|_| "无法读取所选 TSV 文件；没有保存文件内容或路径。".to_owned())?;
    let mut bytes = Vec::new();
    let mut reader = file.take(ANDROID_ADAPTATION_TSV_MAX_BYTES as u64 + 1);
    reader
        .read_to_end(&mut bytes)
        .map_err(|_| "读取所选 TSV 文件失败；没有保存文件内容或路径。".to_owned())?;
    if bytes.len() > ANDROID_ADAPTATION_TSV_MAX_BYTES {
        return Err("探路 TSV 超过 1 MiB 本机解析上限；文件内容未保存。".to_owned());
    }
    summarize_android_adaptation_tsv(&bytes)
}

#[derive(Clone)]
struct AndroidTaskControls {
    cancellation: CancellationToken,
    pause: Option<PauseToken>,
}

struct AndroidCancellationRegistration {
    operation_id: OperationId,
}

impl Drop for AndroidCancellationRegistration {
    fn drop(&mut self) {
        if let Some(active) = ACTIVE_ANDROID_TASK_CONTROLS.get() {
            active
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&self.operation_id);
        }
    }
}

fn begin_cancellable_android_task(
    task_handle: &crate::background_task_center::BackgroundTaskHandle,
    title: &str,
) -> (
    crate::background_task_center::TaskReporter,
    CancellationToken,
    AndroidCancellationRegistration,
) {
    let cancellation = CancellationToken::default();
    let task = task_handle.begin(title, "系统维护", TaskOrigin::User, true);
    let registration = register_android_task(task.id().clone(), cancellation.clone(), None);
    (task, cancellation, registration)
}

fn begin_pausable_android_task(
    task_handle: &crate::background_task_center::BackgroundTaskHandle,
    title: &str,
) -> (
    crate::background_task_center::TaskReporter,
    CancellationToken,
    PauseToken,
    AndroidCancellationRegistration,
) {
    let cancellation = CancellationToken::default();
    let (task, pause) = task_handle.begin_pausable(title, "系统维护", TaskOrigin::User, true);
    let registration =
        register_android_task(task.id().clone(), cancellation.clone(), Some(pause.clone()));
    (task, cancellation, pause, registration)
}

fn register_android_task(
    operation_id: OperationId,
    cancellation: CancellationToken,
    pause: Option<PauseToken>,
) -> AndroidCancellationRegistration {
    ACTIVE_ANDROID_TASK_CONTROLS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(
            operation_id.clone(),
            AndroidTaskControls {
                cancellation: cancellation.clone(),
                pause,
            },
        );
    AndroidCancellationRegistration { operation_id }
}

fn finish_cancellable_android_task(
    task: crate::background_task_center::TaskReporter,
    cancellation: &CancellationToken,
    cancellation_summary: Option<&'static str>,
    status: OperationStatus,
    summary: impl Into<String>,
) {
    if !cancellation.is_cancelled() {
        task.finish(status, summary);
        return;
    }

    if let Some(cancellation_summary) = cancellation_summary {
        if status == OperationStatus::Partial {
            task.finish(OperationStatus::Partial, cancellation_summary);
        } else {
            task.finish(OperationStatus::Unknown, cancellation_summary);
        }
    } else {
        task.finish(
            OperationStatus::Cancelled,
            "Android 读取或本地准备任务已取消；未执行手机设置变更。",
        );
    }
}

enum WorkerMessage {
    Scan(ScanResult),
    AdbPathValidated {
        path: PathBuf,
        result: Result<String, String>,
    },
    Components {
        device_serial: String,
        result: Result<Vec<AndroidCleanupComponent>, String>,
    },
    QuickAppUsage {
        device_serial: String,
        request_id: u64,
        result: Result<AndroidQuickAppUsageReport, String>,
    },
    AndroidDiagnostics {
        device_serial: String,
        result: AndroidDiagnosticsResult,
    },
    AndroidUiScan {
        device_serial: String,
        result: Result<AndroidUiScanSummary, String>,
    },
    NotificationPlan {
        device_serial: String,
        source_backup_id: Option<String>,
        enable: bool,
        result: Result<AndroidNotificationChannelPlan, String>,
    },
    NotificationVerification {
        device_serial: String,
        result: Result<AndroidNotificationChannelVerification, String>,
    },
    NotificationApplied {
        device_serial: String,
        restored: bool,
        enabled: bool,
        result: Result<AndroidNotificationChannelApplyResult, String>,
        scan: Result<AndroidNotificationChannelScan, String>,
        backups: Result<Vec<AndroidBackupSummary>, String>,
    },
    QuickAppPlan {
        device_serial: String,
        result: Result<AndroidQuickAppServicePlan, String>,
        legacy_source: Option<AndroidLegacyQuickAppSettingBackup>,
    },
    QuickAppApplied {
        device_serial: String,
        action: Result<AndroidQuickAppServiceResult, String>,
        state: Result<AndroidQuickAppServiceState, String>,
        backups: Result<Vec<AndroidBackupSummary>, String>,
    },
    StayAwakeRestorePlan {
        device_serial: String,
        result: Result<AndroidStayAwakeRestorePlan, String>,
    },
    StayAwakeRestored {
        device_serial: String,
        result: Result<AndroidStayAwakeRestoreResult, String>,
        backups: Result<Vec<AndroidBackupSummary>, String>,
    },
    DeveloperShutdownPlan {
        device_serial: String,
        result: Result<AndroidDeveloperShutdownPlan, String>,
    },
    DeveloperShutdownApplied {
        device_serial: String,
        result: Result<AndroidDeveloperShutdownResult, String>,
    },
    CleanupPlan {
        device_serial: String,
        result: Result<AndroidCleanupPlan, String>,
    },
    CleanupApplied {
        device_serial: String,
        action: Result<AndroidCleanupActionResult, String>,
        components: Option<Result<Vec<AndroidCleanupComponent>, String>>,
        backups: Result<Vec<AndroidBackupSummary>, String>,
    },
    BackupCreated {
        device_serial: String,
        result: Result<AndroidBackupSummary, String>,
    },
    BackupInspected {
        backup_id: String,
        result: Result<AndroidBackupInspectionSummary, String>,
    },
    BackupExported {
        backup_id: String,
        result: Result<PathBuf, String>,
    },
    BackupDeleted {
        backup_id: String,
        result: Result<(), String>,
        backups: Result<Vec<AndroidBackupSummary>, String>,
    },
    LegacyBackupDiscovery(Result<AndroidLegacyBackupDiscovery, String>),
    AdaptationDraftSaved {
        device_serial: String,
        result: Result<AndroidAdaptationDraftSummary, String>,
    },
    AdaptationDraftList(Result<Vec<AndroidAdaptationDraftSummary>, String>),
    AdaptationDraftLoaded(Result<AndroidAdaptationDraftEnvelope, String>),
    PlatformTools(Result<(), String>),
    Driver(Result<String, String>),
    GoogleDriverPackage {
        device_instance_id: String,
        result: Result<PathBuf, String>,
    },
}

struct ScanResult {
    candidates: Vec<AndroidAdbCandidate>,
    devices: Result<Vec<AndroidDeviceInfo>, String>,
    usb_devices: Result<Vec<AndroidUsbDevice>, String>,
    backups: Result<Vec<AndroidBackupSummary>, String>,
}

struct AndroidDiagnosticsResult {
    device_check: Result<AndroidDeviceCheckSummary, String>,
    notification_channels: Result<AndroidNotificationChannelScan, String>,
    quick_app_state: Result<AndroidQuickAppServiceState, String>,
    quick_app_handler_recognition: AndroidQuickAppHandlerRecognition,
    exploration: Result<AndroidExplorationReport, String>,
}

#[derive(Clone)]
struct AndroidBackupInspectionSummary {
    model: String,
    android_release: String,
    entry_count: usize,
    entry_counts: [usize; 6],
}

fn summarize_android_backup_manifest(
    manifest: AndroidBackupManifest,
) -> AndroidBackupInspectionSummary {
    let mut entry_counts = [0usize; 6];
    for entry in &manifest.entries {
        let index = match entry {
            AndroidBackupEntry::UiToggle { .. } => 0,
            AndroidBackupEntry::NotificationChannel { .. } => 1,
            AndroidBackupEntry::PackageSuspension { .. } => 2,
            AndroidBackupEntry::PackageNetworkAccess { .. } => 3,
            AndroidBackupEntry::QuickAppService { .. } => 4,
            AndroidBackupEntry::GlobalSetting { .. } => 5,
        };
        entry_counts[index] += 1;
    }
    let entry_count = manifest.entries.len();
    AndroidBackupInspectionSummary {
        model: manifest.model,
        android_release: manifest.android_release,
        entry_count,
        entry_counts,
    }
}

#[derive(Clone, Default)]
struct AndroidDraftEditorItem {
    selected: bool,
    page_labels: String,
    target_text: String,
    desired_enabled: Option<bool>,
    protected_terms: String,
    explanation: String,
    confirmation_text: String,
}

fn draft_lines(value: &str) -> Vec<String> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

pub struct AndroidDevicePanel {
    downloads_root: PathBuf,
    adb: AndroidAdbProvider,
    adb_settings_store: WindowsAndroidAdbSettingsStore,
    configured_adb_path: Option<PathBuf>,
    adb_path_input: String,
    adb_path_error: Option<String>,
    adb_path_busy: bool,
    platform_tools: AndroidPlatformToolsInstaller,
    cleanup_scanner: AndroidCleanupScanner,
    backup_provider: AndroidBackupProvider,
    finalize_provider: AndroidFinalizeProvider,
    notification_scanner: AndroidNotificationChannelScanner,
    quick_app_provider: AndroidQuickAppServiceProvider,
    model_explorer: AndroidModelExplorer,
    usb_devices_provider: WindowsAndroidUsbDevices,
    usb_driver_installer: WindowsAndroidUsbDriverInstaller,
    backup_store: WindowsAndroidBackupStore,
    task_handle: crate::background_task_center::BackgroundTaskHandle,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    upstream_version_receiver: Option<mpsc::Receiver<Result<AndroidAppUpdateCheckResult, String>>>,
    upstream_version_check: Option<Result<AndroidAppUpdateCheckResult, String>>,
    upstream_version_check_busy: bool,
    devices: Vec<AndroidDeviceInfo>,
    device_check_summary: Option<AndroidDeviceCheckSummary>,
    device_check_error: Option<String>,
    candidates: Vec<AndroidAdbCandidate>,
    components: Vec<AndroidCleanupComponent>,
    notification_channels: Option<AndroidNotificationChannelScan>,
    notification_error: Option<String>,
    notification_plan_error: Option<String>,
    notification_verification: Option<AndroidNotificationChannelVerification>,
    notification_verification_error: Option<String>,
    notification_apply_confirmed: bool,
    notification_search: String,
    notification_search_matches: Vec<usize>,
    notification_search_cache_query: Option<String>,
    selected_notification_channels: HashSet<(String, String)>,
    pending_notification_plan: Option<AndroidNotificationChannelPlan>,
    pending_notification_restore_backup_id: Option<String>,
    pending_notification_enable: bool,
    quick_app_state: Option<AndroidQuickAppServiceState>,
    quick_app_error: Option<String>,
    quick_app_usage_report: Option<AndroidQuickAppUsageReport>,
    quick_app_usage_error: Option<String>,
    quick_app_usage_cancellation: Option<CancellationToken>,
    quick_app_usage_busy: bool,
    quick_app_usage_generation: u64,
    page_visible: bool,
    quick_app_handler_recognition: Option<AndroidQuickAppHandlerRecognition>,
    exploration: Option<AndroidExplorationReport>,
    exploration_error: Option<String>,
    ui_scan_summary: Option<AndroidUiScanSummary>,
    ui_scan_error: Option<String>,
    adaptation_tsv_summary: Option<AndroidAdaptationTsvSummary>,
    adaptation_tsv_error: Option<String>,
    draft_editors: std::collections::HashMap<String, AndroidDraftEditorItem>,
    draft_preview: Option<AndroidRecipeDraft>,
    draft_diagnostics: Vec<AndroidRecipeDiagnostic>,
    draft_error: Option<String>,
    draft_store_busy: bool,
    draft_store_loaded: bool,
    draft_store_error: Option<String>,
    saved_drafts: Vec<AndroidAdaptationDraftSummary>,
    opened_saved_draft: Option<AndroidAdaptationDraftEnvelope>,
    opened_saved_draft_error: Option<String>,
    pending_quick_app_plan: Option<AndroidQuickAppServicePlan>,
    pending_quick_app_legacy_source: Option<AndroidLegacyQuickAppSettingBackup>,
    pending_stay_awake_restore_plan: Option<AndroidStayAwakeRestorePlan>,
    pending_dev_off_plan: Option<AndroidDeveloperShutdownPlan>,
    finalize_message: Option<(Severity, String)>,
    components_scanned: bool,
    selected_components: HashSet<String>,
    pending_cleanup_plan: Option<AndroidCleanupPlan>,
    cleanup_failures: Vec<(String, String)>,
    usb_devices: Vec<AndroidUsbDevice>,
    backups: Vec<AndroidBackupSummary>,
    backup_inspection: Option<(String, Result<AndroidBackupInspectionSummary, String>)>,
    legacy_backup_discovery: Option<Result<AndroidLegacyBackupDiscovery, String>>,
    selected_device: Option<usize>,
    selected_usb_device: Option<usize>,
    inf_path: String,
    install_tools_confirmed: bool,
    install_driver_confirmed: bool,
    initial_scan_started: bool,
    busy: bool,
    adb_error: Option<String>,
    components_error: Option<String>,
    components_busy: bool,
    diagnostics_busy: bool,
    ui_scan_busy: bool,
    notification_plan_busy: bool,
    notification_verification_busy: bool,
    notification_apply_busy: bool,
    quick_app_plan_busy: bool,
    quick_app_action_busy: bool,
    cleanup_plan_busy: bool,
    cleanup_action_busy: bool,
    backup_busy: bool,
    backup_management_busy: bool,
    backup_inspection_busy: bool,
    legacy_backup_discovery_busy: bool,
    stay_awake_restore_plan_busy: bool,
    stay_awake_restore_busy: bool,
    dev_off_plan_busy: bool,
    dev_off_apply_busy: bool,
    cleanup_confirmed: bool,
    quick_app_confirmed: bool,
    stay_awake_restore_confirmed: bool,
    dev_off_confirmed: bool,
    selected_restore_backup: Option<String>,
    pending_delete_backup: Option<String>,
    usb_error: Option<String>,
    backup_error: Option<String>,
    backup_folder_error: Option<String>,
    operation_message: Option<(Severity, String)>,
    recipe_catalog: Option<AndroidRecipeCatalog>,
    recipe_catalog_error: Option<String>,
    recipe_coverage_reports: HashMap<String, Result<AndroidRecipeCoverageReport, String>>,
}

impl AndroidDevicePanel {
    pub fn new(
        app_root: PathBuf,
        task_handle: crate::background_task_center::BackgroundTaskHandle,
    ) -> Self {
        let downloads_root = app_root.join("downloads");
        let adb_settings_store = WindowsAndroidAdbSettingsStore;
        let (configured_adb_path, adb_path_error) = match adb_settings_store.load() {
            Ok(path) => (path, None),
            Err(error) => (None, Some(error.to_string())),
        };
        let adb_path_input = configured_adb_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (recipe_catalog, recipe_catalog_error) =
            match AndroidRecipeCatalogProvider::default().load() {
                Ok(catalog) => (Some(catalog), None),
                Err(error) => (None, Some(error.to_string())),
            };
        Self {
            adb: AndroidAdbProvider::new(app_root.clone(), configured_adb_path.clone()),
            adb_settings_store,
            configured_adb_path,
            adb_path_input,
            adb_path_error,
            adb_path_busy: false,
            platform_tools: AndroidPlatformToolsInstaller::new(app_root.clone()),
            cleanup_scanner: AndroidCleanupScanner,
            backup_provider: AndroidBackupProvider::new(),
            finalize_provider: AndroidFinalizeProvider,
            notification_scanner: AndroidNotificationChannelScanner,
            quick_app_provider: AndroidQuickAppServiceProvider,
            model_explorer: AndroidModelExplorer,
            usb_devices_provider: WindowsAndroidUsbDevices,
            usb_driver_installer: WindowsAndroidUsbDriverInstaller::new(downloads_root.clone()),
            backup_store: WindowsAndroidBackupStore,
            downloads_root,
            task_handle,
            receiver: None,
            upstream_version_receiver: None,
            upstream_version_check: None,
            upstream_version_check_busy: false,
            devices: Vec::new(),
            device_check_summary: None,
            device_check_error: None,
            candidates: Vec::new(),
            components: Vec::new(),
            notification_channels: None,
            notification_error: None,
            notification_plan_error: None,
            notification_verification: None,
            notification_verification_error: None,
            notification_apply_confirmed: false,
            notification_search: String::new(),
            notification_search_matches: Vec::new(),
            notification_search_cache_query: None,
            selected_notification_channels: HashSet::new(),
            pending_notification_plan: None,
            pending_notification_restore_backup_id: None,
            pending_notification_enable: false,
            quick_app_state: None,
            quick_app_error: None,
            quick_app_usage_report: None,
            quick_app_usage_error: None,
            quick_app_usage_cancellation: None,
            quick_app_usage_busy: false,
            quick_app_usage_generation: 0,
            page_visible: false,
            quick_app_handler_recognition: None,
            exploration: None,
            exploration_error: None,
            ui_scan_summary: None,
            ui_scan_error: None,
            adaptation_tsv_summary: None,
            adaptation_tsv_error: None,
            draft_editors: std::collections::HashMap::new(),
            draft_preview: None,
            draft_diagnostics: Vec::new(),
            draft_error: None,
            draft_store_busy: false,
            draft_store_loaded: false,
            draft_store_error: None,
            saved_drafts: Vec::new(),
            opened_saved_draft: None,
            opened_saved_draft_error: None,
            pending_quick_app_plan: None,
            pending_quick_app_legacy_source: None,
            pending_stay_awake_restore_plan: None,
            pending_dev_off_plan: None,
            finalize_message: None,
            components_scanned: false,
            selected_components: HashSet::new(),
            pending_cleanup_plan: None,
            cleanup_failures: Vec::new(),
            usb_devices: Vec::new(),
            backups: Vec::new(),
            backup_inspection: None,
            legacy_backup_discovery: None,
            selected_device: None,
            selected_usb_device: None,
            inf_path: String::new(),
            install_tools_confirmed: false,
            install_driver_confirmed: false,
            initial_scan_started: false,
            busy: false,
            adb_error: None,
            components_error: None,
            components_busy: false,
            diagnostics_busy: false,
            ui_scan_busy: false,
            notification_plan_busy: false,
            notification_verification_busy: false,
            notification_apply_busy: false,
            quick_app_plan_busy: false,
            quick_app_action_busy: false,
            cleanup_plan_busy: false,
            cleanup_action_busy: false,
            backup_busy: false,
            backup_management_busy: false,
            backup_inspection_busy: false,
            legacy_backup_discovery_busy: false,
            stay_awake_restore_plan_busy: false,
            stay_awake_restore_busy: false,
            dev_off_plan_busy: false,
            dev_off_apply_busy: false,
            cleanup_confirmed: false,
            quick_app_confirmed: false,
            stay_awake_restore_confirmed: false,
            dev_off_confirmed: false,
            selected_restore_backup: None,
            pending_delete_backup: None,
            usb_error: None,
            backup_error: None,
            backup_folder_error: None,
            operation_message: None,
            recipe_catalog,
            recipe_catalog_error,
            recipe_coverage_reports: HashMap::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy
            || self.adb_path_busy
            || self.components_busy
            || self.diagnostics_busy
            || self.ui_scan_busy
            || self.notification_plan_busy
            || self.notification_verification_busy
            || self.notification_apply_busy
            || self.quick_app_plan_busy
            || self.quick_app_action_busy
            || self.quick_app_usage_busy
            || self.cleanup_plan_busy
            || self.cleanup_action_busy
            || self.backup_busy
            || self.backup_management_busy
            || self.backup_inspection_busy
            || self.legacy_backup_discovery_busy
            || self.stay_awake_restore_plan_busy
            || self.stay_awake_restore_busy
            || self.dev_off_plan_busy
            || self.dev_off_apply_busy
            || self.draft_store_busy
    }

    pub fn set_page_visible(&mut self, visible: bool) {
        if self.page_visible == visible {
            return;
        }
        self.page_visible = visible;
        if !visible {
            self.clear_quick_app_usage();
        }
    }

    fn clear_quick_app_usage(&mut self) {
        self.quick_app_usage_generation = self.quick_app_usage_generation.wrapping_add(1);
        if let Some(cancellation) = self.quick_app_usage_cancellation.take() {
            cancellation.cancel();
        }
        self.quick_app_usage_report = None;
        self.quick_app_usage_error = None;
    }

    pub fn cancel_task(&self, operation_id: &OperationId) -> bool {
        let Some(active) = ACTIVE_ANDROID_TASK_CONTROLS.get() else {
            return false;
        };
        let controls = active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(controls) = controls.get(operation_id).cloned() else {
            return false;
        };
        if controls.cancellation.is_cancelled() {
            return false;
        }
        controls.cancellation.cancel();
        if let Some(pause) = controls.pause {
            pause.cancel_wait();
        }
        true
    }

    pub fn pause_task(&self, operation_id: &OperationId) -> bool {
        let Some(active) = ACTIVE_ANDROID_TASK_CONTROLS.get() else {
            return false;
        };
        let controls = active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(controls) = controls.get(operation_id) else {
            return false;
        };
        if controls.cancellation.is_cancelled() {
            return false;
        }
        controls
            .pause
            .as_ref()
            .is_some_and(PauseToken::request_pause)
    }

    pub fn resume_task(&self, operation_id: &OperationId) -> bool {
        let Some(active) = ACTIVE_ANDROID_TASK_CONTROLS.get() else {
            return false;
        };
        let controls = active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(controls) = controls.get(operation_id) else {
            return false;
        };
        if controls.cancellation.is_cancelled() {
            return false;
        }
        let Some(pause) = controls.pause.as_ref() else {
            return false;
        };
        if !matches!(pause.status(), PauseStatus::Requested | PauseStatus::Paused) {
            return false;
        }
        pause.resume();
        true
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let mut upstream_result = None;
        let mut upstream_disconnected = false;
        if let Some(receiver) = &self.upstream_version_receiver {
            match receiver.try_recv() {
                Ok(result) => upstream_result = Some(result),
                Err(mpsc::TryRecvError::Disconnected) => upstream_disconnected = true,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = upstream_result {
            self.upstream_version_receiver = None;
            self.upstream_version_check_busy = false;
            self.upstream_version_check = Some(result);
        } else if upstream_disconnected {
            self.upstream_version_receiver = None;
            self.upstream_version_check_busy = false;
            self.upstream_version_check =
                Some(Err("上游版本检查后台任务意外结束；请稍后重试。".to_owned()));
        }
        let mut messages = Vec::new();
        let mut disconnected = false;
        if let Some(receiver) = &self.receiver {
            loop {
                match receiver.try_recv() {
                    Ok(message) => messages.push(message),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        let had_messages = !messages.is_empty();
        let mut rescan_after_adb_update = false;
        for message in messages {
            let selected_serial = self
                .selected_device
                .and_then(|index| self.devices.get(index))
                .map(|device| device.serial.as_str());
            let result_serial = match &message {
                WorkerMessage::Components { device_serial, .. }
                | WorkerMessage::QuickAppUsage { device_serial, .. }
                | WorkerMessage::AndroidDiagnostics { device_serial, .. }
                | WorkerMessage::AndroidUiScan { device_serial, .. }
                | WorkerMessage::NotificationPlan { device_serial, .. }
                | WorkerMessage::NotificationVerification { device_serial, .. }
                | WorkerMessage::NotificationApplied { device_serial, .. }
                | WorkerMessage::QuickAppPlan { device_serial, .. }
                | WorkerMessage::QuickAppApplied { device_serial, .. }
                | WorkerMessage::StayAwakeRestorePlan { device_serial, .. }
                | WorkerMessage::StayAwakeRestored { device_serial, .. }
                | WorkerMessage::DeveloperShutdownPlan { device_serial, .. }
                | WorkerMessage::DeveloperShutdownApplied { device_serial, .. }
                | WorkerMessage::CleanupPlan { device_serial, .. }
                | WorkerMessage::CleanupApplied { device_serial, .. }
                | WorkerMessage::BackupCreated { device_serial, .. }
                | WorkerMessage::AdaptationDraftSaved { device_serial, .. } => {
                    Some(device_serial.as_str())
                }
                _ => None,
            };
            if result_serial.is_some_and(|serial| selected_serial != Some(serial)) {
                match message {
                    WorkerMessage::Components { .. } => self.components_busy = false,
                    WorkerMessage::QuickAppUsage { .. } => {
                        self.quick_app_usage_busy = false;
                        self.quick_app_usage_cancellation = None;
                        self.clear_quick_app_usage();
                    }
                    WorkerMessage::AndroidDiagnostics { .. } => self.diagnostics_busy = false,
                    WorkerMessage::AndroidUiScan { .. } => {
                        self.ui_scan_busy = false;
                        self.ui_scan_summary = None;
                        self.ui_scan_error =
                            Some("设备选择已变化；已丢弃旧设备的页面扫描结果。".to_owned());
                    }
                    WorkerMessage::NotificationPlan { .. } => {
                        self.notification_plan_busy = false;
                        self.pending_notification_plan = None;
                        self.pending_notification_restore_backup_id = None;
                        self.pending_notification_enable = false;
                    }
                    WorkerMessage::NotificationVerification { .. } => {
                        self.notification_verification_busy = false;
                        self.notification_verification = None;
                    }
                    WorkerMessage::NotificationApplied { .. } => {
                        self.notification_apply_busy = false;
                        self.notification_apply_confirmed = false;
                        self.pending_notification_plan = None;
                        self.pending_notification_restore_backup_id = None;
                        self.pending_notification_enable = false;
                    }
                    WorkerMessage::QuickAppPlan { .. } => {
                        self.quick_app_plan_busy = false;
                        self.pending_quick_app_plan = None;
                        self.pending_quick_app_legacy_source = None;
                    }
                    WorkerMessage::QuickAppApplied { .. } => {
                        self.quick_app_action_busy = false;
                        self.pending_quick_app_plan = None;
                        self.pending_quick_app_legacy_source = None;
                        self.quick_app_confirmed = false;
                    }
                    WorkerMessage::StayAwakeRestorePlan { .. } => {
                        self.stay_awake_restore_plan_busy = false
                    }
                    WorkerMessage::StayAwakeRestored { .. } => self.stay_awake_restore_busy = false,
                    WorkerMessage::DeveloperShutdownPlan { .. } => self.dev_off_plan_busy = false,
                    WorkerMessage::DeveloperShutdownApplied { .. } => {
                        self.dev_off_apply_busy = false
                    }
                    WorkerMessage::CleanupPlan { .. } => self.cleanup_plan_busy = false,
                    WorkerMessage::CleanupApplied { .. } => self.cleanup_action_busy = false,
                    WorkerMessage::BackupCreated { .. } => self.backup_busy = false,
                    WorkerMessage::AdaptationDraftSaved { .. } => self.draft_store_busy = false,
                    _ => {}
                }
                self.clear_finalize_state();
                self.operation_message = Some((
                    Severity::Info,
                    "已丢弃来自旧设备选择的 Android 后台结果；请重新检查当前设备。".to_owned(),
                ));
                continue;
            }
            match message {
                WorkerMessage::AdbPathValidated { path, result } => {
                    self.adb_path_busy = false;
                    match result {
                        Ok(version) => {
                            self.adb.set_user_configured_path(Some(path.clone()));
                            self.configured_adb_path = Some(path.clone());
                            self.adb_path_input = path.to_string_lossy().into_owned();
                            self.adb_path_error = None;
                            self.operation_message = Some((
                                Severity::Info,
                                format!("已保存本机 ADB 路径，版本 {version}。"),
                            ));
                            rescan_after_adb_update = true;
                        }
                        Err(error) => self.adb_path_error = Some(error),
                    }
                }
                WorkerMessage::Scan(result) => {
                    self.candidates = result.candidates;
                    let previous_device_serial = self
                        .selected_device
                        .and_then(|index| self.devices.get(index))
                        .map(|device| device.serial.clone());
                    let previous_usb_instance_id = self
                        .selected_usb_device
                        .and_then(|index| self.usb_devices.get(index))
                        .map(|device| device.instance_id.clone());
                    match result.devices {
                        Ok(devices) => {
                            self.devices = devices;
                            self.adb_error = None;
                        }
                        Err(error) => {
                            self.devices.clear();
                            self.selected_device = None;
                            self.device_check_summary = None;
                            self.device_check_error = None;
                            self.adb_error = Some(error);
                        }
                    }
                    match result.usb_devices {
                        Ok(devices) => {
                            self.usb_devices = devices;
                            self.usb_error = None;
                        }
                        Err(error) => {
                            self.usb_devices.clear();
                            self.selected_usb_device = None;
                            self.usb_error = Some(error);
                        }
                    }
                    match result.backups {
                        Ok(backups) => {
                            self.backups = backups;
                            self.backup_error = None;
                        }
                        Err(error) => self.backup_error = Some(error),
                    }
                    self.selected_device = previous_device_serial.and_then(|serial| {
                        self.devices
                            .iter()
                            .position(|device| device.serial == serial)
                    });
                    self.selected_usb_device = previous_usb_instance_id.and_then(|instance_id| {
                        self.usb_devices
                            .iter()
                            .position(|device| device.instance_id == instance_id)
                    });
                    let selected_device_usable = self
                        .selected_device
                        .and_then(|index| self.devices.get(index))
                        .is_some_and(|device| {
                            device.connection_state
                                == app_core::android_device::AndroidConnectionState::Device
                        });
                    if !selected_device_usable {
                        self.clear_quick_app_usage();
                        self.device_check_summary = None;
                        self.device_check_error = None;
                        self.components.clear();
                        self.components_scanned = false;
                        self.components_error = None;
                        self.selected_components.clear();
                        self.pending_cleanup_plan = None;
                        self.cleanup_confirmed = false;
                        self.notification_channels = None;
                        self.notification_error = None;
                        self.notification_plan_error = None;
                        self.notification_verification = None;
                        self.notification_verification_error = None;
                        self.clear_notification_channel_filter();
                        self.selected_notification_channels.clear();
                        self.pending_notification_plan = None;
                        self.pending_notification_restore_backup_id = None;
                        self.pending_notification_enable = false;
                        self.quick_app_state = None;
                        self.quick_app_error = None;
                        self.quick_app_handler_recognition = None;
                        self.exploration = None;
                        self.exploration_error = None;
                        self.ui_scan_summary = None;
                        self.ui_scan_error = None;
                        self.draft_editors.clear();
                        self.draft_preview = None;
                        self.draft_diagnostics.clear();
                        self.draft_error = None;
                        self.pending_quick_app_plan = None;
                        self.pending_quick_app_legacy_source = None;
                        self.quick_app_confirmed = false;
                        self.clear_finalize_state();
                    }
                    self.operation_message = Some((
                        Severity::Info,
                        format!(
                            "检查完成：找到 {} 个 ADB 设备、{} 个 Android USB 候选设备。",
                            self.devices.len(),
                            self.usb_devices.len()
                        ),
                    ));
                    self.busy = false;
                    if selected_device_usable {
                        self.start_component_scan();
                    }
                }
                WorkerMessage::Components { result, .. } => {
                    self.components_busy = false;
                    match result {
                        Ok(components) => {
                            self.components = components;
                            self.components_scanned = true;
                            self.selected_components.retain(|package_name| {
                                self.components.iter().any(|component| {
                                    component.package_name.eq_ignore_ascii_case(package_name)
                                        && component.suspension_supported
                                        && component.state == AndroidObservedState::Enabled
                                })
                            });
                            self.components_error = None;
                        }
                        Err(error) => {
                            self.components.clear();
                            self.components_scanned = false;
                            self.components_error = Some(error);
                        }
                    }
                }
                WorkerMessage::QuickAppUsage {
                    request_id, result, ..
                } => {
                    let request_cancelled = self
                        .quick_app_usage_cancellation
                        .as_ref()
                        .is_some_and(CancellationToken::is_cancelled);
                    self.quick_app_usage_busy = false;
                    self.quick_app_usage_cancellation = None;
                    if self.page_visible
                        && !request_cancelled
                        && request_id == self.quick_app_usage_generation
                    {
                        match result {
                            Ok(report) => {
                                self.quick_app_usage_report = Some(report);
                                self.quick_app_usage_error = None;
                            }
                            Err(error) => {
                                self.quick_app_usage_report = None;
                                self.quick_app_usage_error = Some(error);
                            }
                        }
                    } else {
                        self.clear_quick_app_usage();
                    }
                }
                WorkerMessage::AndroidDiagnostics { result, .. } => {
                    self.diagnostics_busy = false;
                    self.quick_app_handler_recognition = Some(result.quick_app_handler_recognition);
                    self.draft_editors.clear();
                    self.draft_preview = None;
                    self.draft_diagnostics.clear();
                    self.draft_error = None;
                    self.clear_notification_channel_filter();
                    self.selected_notification_channels.clear();
                    self.pending_notification_plan = None;
                    self.pending_notification_restore_backup_id = None;
                    self.pending_notification_enable = false;
                    self.notification_plan_error = None;
                    self.notification_verification = None;
                    self.notification_verification_error = None;
                    match result.device_check {
                        Ok(summary) => {
                            self.device_check_summary = Some(summary);
                            self.device_check_error = None;
                        }
                        Err(error) => {
                            self.device_check_summary = None;
                            self.device_check_error = Some(error);
                        }
                    }
                    match result.notification_channels {
                        Ok(scan) => {
                            self.notification_channels = Some(scan);
                            self.notification_error = None;
                        }
                        Err(error) => {
                            self.notification_channels = None;
                            self.notification_error = Some(error);
                        }
                    }
                    match result.quick_app_state {
                        Ok(state) => {
                            self.quick_app_state = Some(state);
                            self.quick_app_error = None;
                        }
                        Err(error) => {
                            self.quick_app_state = None;
                            self.quick_app_error = Some(error);
                        }
                    }
                    match result.exploration {
                        Ok(report) => {
                            self.exploration = Some(report);
                            self.exploration_error = None;
                        }
                        Err(error) => {
                            self.exploration = None;
                            self.exploration_error = Some(error);
                        }
                    }
                }
                WorkerMessage::AndroidUiScan { result, .. } => {
                    self.ui_scan_busy = false;
                    match result {
                        Ok(summary) => {
                            self.ui_scan_summary = Some(summary);
                            self.ui_scan_error = None;
                        }
                        Err(error) => {
                            self.ui_scan_summary = None;
                            self.ui_scan_error = Some(error);
                        }
                    }
                }
                WorkerMessage::NotificationPlan {
                    source_backup_id,
                    enable,
                    result,
                    ..
                } => {
                    self.notification_plan_busy = false;
                    self.notification_apply_confirmed = false;
                    if source_backup_id.as_deref().is_some_and(|backup_id| {
                        self.selected_restore_backup.as_deref() != Some(backup_id)
                    }) {
                        self.pending_notification_restore_backup_id = None;
                        self.pending_notification_plan = None;
                        self.pending_notification_enable = false;
                        self.notification_plan_error =
                            Some("备份选择已变化；已丢弃旧预览，请重新生成。".to_owned());
                    } else {
                        match result {
                            Ok(plan) => {
                                self.pending_notification_restore_backup_id = source_backup_id;
                                self.pending_notification_plan = Some(plan);
                                self.pending_notification_enable = enable;
                                self.notification_plan_error = None;
                                self.operation_message = Some((
                                    Severity::Info,
                                    "通知渠道计划已生成；这是只读预览，手机设置未修改。".to_owned(),
                                ));
                            }
                            Err(error) => {
                                self.pending_notification_restore_backup_id = None;
                                self.pending_notification_plan = None;
                                self.pending_notification_enable = false;
                                self.notification_plan_error = Some(error);
                            }
                        }
                    }
                }
                WorkerMessage::NotificationVerification { result, .. } => {
                    self.notification_verification_busy = false;
                    match result {
                        Ok(verification) => {
                            self.notification_verification = Some(verification);
                            self.notification_verification_error = None;
                            self.operation_message = Some((
                                Severity::Info,
                                "通知渠道状态只读复核完成；手机设置未修改。".to_owned(),
                            ));
                        }
                        Err(error) => {
                            self.notification_verification = None;
                            self.notification_verification_error = Some(error);
                        }
                    }
                }
                WorkerMessage::NotificationApplied {
                    restored,
                    enabled,
                    result,
                    scan,
                    backups,
                    ..
                } => {
                    self.notification_apply_busy = false;
                    self.notification_apply_confirmed = false;
                    self.pending_notification_plan = None;
                    self.pending_notification_restore_backup_id = None;
                    self.pending_notification_enable = false;
                    self.selected_notification_channels.clear();
                    match result {
                        Ok(result) => {
                            let summary = format!(
                                "已{} {} 项通知渠道；执行前备份：{}。",
                                if restored {
                                    "恢复"
                                } else if enabled {
                                    "启用"
                                } else {
                                    "关闭"
                                },
                                result.applied_count,
                                result.backup_ids.join("、")
                            );
                            let message = result.stopped_reason.as_ref().map_or_else(
                                || format!("{summary}手机仍停留在系统设置页。"),
                                |reason| format!(
                                    "{summary}批次已停止，后续项目未继续：{reason}；请检查手机状态。"
                                ),
                            );
                            self.operation_message = Some((
                                if result.stopped_reason.is_some() {
                                    Severity::Warning
                                } else {
                                    Severity::Info
                                },
                                message,
                            ));
                        }
                        Err(error) => {
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                    match scan {
                        Ok(scan) => {
                            self.notification_channels = Some(scan);
                            self.notification_error = None;
                        }
                        Err(error) => self.notification_error = Some(error),
                    }
                    match backups {
                        Ok(backups) => {
                            self.backups = backups;
                            self.backup_error = None;
                        }
                        Err(error) => self.backup_error = Some(error),
                    }
                }
                WorkerMessage::QuickAppPlan {
                    result,
                    legacy_source,
                    ..
                } => {
                    self.quick_app_plan_busy = false;
                    self.quick_app_confirmed = false;
                    match result {
                        Ok(plan) if plan.requires_legacy_source() == legacy_source.is_some() => {
                            self.pending_quick_app_plan = Some(plan);
                            self.pending_quick_app_legacy_source = legacy_source;
                            self.quick_app_error = None;
                        }
                        Ok(_) => {
                            self.pending_quick_app_plan = None;
                            self.pending_quick_app_legacy_source = None;
                            self.quick_app_error =
                                Some("快应用恢复来源与预览计划不一致；请重新选择备份。".to_owned());
                        }
                        Err(error) => {
                            self.pending_quick_app_plan = None;
                            self.pending_quick_app_legacy_source = None;
                            self.quick_app_error = Some(error);
                        }
                    }
                }
                WorkerMessage::QuickAppApplied {
                    action,
                    state,
                    backups,
                    ..
                } => {
                    self.quick_app_action_busy = false;
                    self.pending_quick_app_plan = None;
                    self.pending_quick_app_legacy_source = None;
                    self.quick_app_confirmed = false;
                    let force_stop_failed = action
                        .as_ref()
                        .is_ok_and(|result| result.force_stopped == Some(false));
                    match action {
                        Ok(result) => {
                            let severity = if force_stop_failed {
                                Severity::Warning
                            } else {
                                Severity::Info
                            };
                            self.operation_message = Some((
                                severity,
                                format!(
                                    "Vivo 快应用服务已{}。备份：{}。{}",
                                    if result.service_enabled {
                                        "开启"
                                    } else {
                                        "关闭"
                                    },
                                    result.backup_id.as_deref().unwrap_or("无需变更"),
                                    match result.force_stopped {
                                        Some(true) => "服务已结束。",
                                        Some(false) =>
                                            "设置已复核，但结束服务失败；可手动关闭该应用。",
                                        None => "",
                                    }
                                ),
                            ));
                        }
                        Err(error) => {
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                    match state {
                        Ok(state) => {
                            self.quick_app_state = Some(state);
                            self.quick_app_error = None;
                        }
                        Err(error) => {
                            self.quick_app_state = None;
                            self.quick_app_error = Some(error);
                        }
                    }
                    match backups {
                        Ok(backups) => {
                            self.backups = backups;
                            self.backup_error = None;
                        }
                        Err(error) => self.backup_error = Some(error),
                    }
                }
                WorkerMessage::StayAwakeRestorePlan { result, .. } => {
                    self.stay_awake_restore_plan_busy = false;
                    self.pending_stay_awake_restore_plan = None;
                    self.stay_awake_restore_confirmed = false;
                    match result {
                        Ok(plan) => {
                            self.pending_stay_awake_restore_plan = Some(plan);
                            self.finalize_message = None;
                        }
                        Err(error) => {
                            self.finalize_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::StayAwakeRestored {
                    result, backups, ..
                } => {
                    self.stay_awake_restore_busy = false;
                    self.pending_stay_awake_restore_plan = None;
                    self.stay_awake_restore_confirmed = false;
                    match result {
                        Ok(result) => {
                            self.finalize_message = Some((
                                Severity::Info,
                                format!(
                                    "插电常亮已恢复并复读为 {}；未发送 HOME。执行前备份：{}。",
                                    result.restored_stay_on,
                                    result
                                        .pre_restore_backup_id
                                        .as_deref()
                                        .unwrap_or("无需变更")
                                ),
                            ));
                        }
                        Err(error) => {
                            self.finalize_message = Some((Severity::Error, error));
                        }
                    }
                    match backups {
                        Ok(backups) => {
                            self.backups = backups;
                            self.backup_error = None;
                        }
                        Err(error) => self.backup_error = Some(error),
                    }
                }
                WorkerMessage::DeveloperShutdownPlan { result, .. } => {
                    self.dev_off_plan_busy = false;
                    self.pending_dev_off_plan = None;
                    self.dev_off_confirmed = false;
                    match result {
                        Ok(plan) => {
                            self.pending_dev_off_plan = Some(plan);
                            self.finalize_message = None;
                        }
                        Err(error) => {
                            self.finalize_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::DeveloperShutdownApplied { result, .. } => {
                    self.dev_off_apply_busy = false;
                    self.pending_dev_off_plan = None;
                    self.dev_off_confirmed = false;
                    match result {
                        Ok(result) => {
                            let (severity, usb_state) = match result.usb_debugging_state {
                                AndroidUsbDebuggingShutdownState::AlreadyDisabledAtPreflight => {
                                    (Severity::Info, "USB 调试此前已关闭".to_owned())
                                }
                                AndroidUsbDebuggingShutdownState::SettingReadBackDisabledAfterWrite => {
                                    (Severity::Info, "USB 调试已关闭并通过复读确认".to_owned())
                                }
                                AndroidUsbDebuggingShutdownState::StillEnabled => (
                                    Severity::Warning,
                                    "USB 调试仍启用（写后复读确认）".to_owned(),
                                ),
                                AndroidUsbDebuggingShutdownState::ConnectionUnavailableUnconfirmed => (
                                    Severity::Warning,
                                    "结果无法确认，USB 调试可能仍启用；请在手机端检查".to_owned(),
                                ),
                            };
                            self.finalize_message = Some((
                                severity,
                                format!(
                                    "无线调试：{}；开发者选项：{}；{}。",
                                    if result.wireless_debugging_disabled {
                                        "已关闭/此前已关闭"
                                    } else {
                                        "未确认关闭"
                                    },
                                    if result.development_options_disabled {
                                        "已关闭/此前已关闭"
                                    } else {
                                        "未确认关闭"
                                    },
                                    usb_state
                                ),
                            ));
                        }
                        Err(error) => {
                            self.finalize_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::CleanupPlan { result, .. } => {
                    self.cleanup_plan_busy = false;
                    self.cleanup_confirmed = false;
                    match result {
                        Ok(plan) => {
                            self.pending_cleanup_plan = Some(plan);
                            self.components_error = None;
                        }
                        Err(error) => {
                            self.pending_cleanup_plan = None;
                            self.components.clear();
                            self.components_scanned = false;
                            self.selected_components.clear();
                            self.components_error = Some(error);
                        }
                    }
                }
                WorkerMessage::CleanupApplied {
                    action,
                    components,
                    backups,
                    ..
                } => {
                    self.cleanup_action_busy = false;
                    self.pending_cleanup_plan = None;
                    self.cleanup_confirmed = false;
                    self.selected_components.clear();
                    match action {
                        Ok(result) => {
                            self.cleanup_failures = result.failed.clone();
                            let severity = if result.cancelled
                                || !result.failed.is_empty()
                                || !result.warnings.is_empty()
                            {
                                Severity::Warning
                            } else {
                                Severity::Info
                            };
                            let warning_summary = if result.warnings.is_empty() {
                                String::new()
                            } else {
                                format!(" 提示：{}", result.warnings.join("；"))
                            };
                            self.operation_message = Some((
                                severity,
                                format!(
                                    "组件操作结束：完成 {} 项，失败 {} 项，备份 {}。{}",
                                    result.completed.len(),
                                    result.failed.len(),
                                    result.backup_id,
                                    warning_summary
                                ),
                            ));
                        }
                        Err(error) => {
                            self.cleanup_failures.clear();
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                    if let Some(result) = components {
                        match result {
                            Ok(components) => {
                                self.components = components;
                                self.components_scanned = true;
                                self.components_error = None;
                            }
                            Err(error) => {
                                self.components.clear();
                                self.components_scanned = false;
                                self.components_error = Some(error);
                            }
                        }
                    } else {
                        self.components.clear();
                        self.components_scanned = false;
                        self.components_error =
                            Some("操作后无法重新读取手机组件状态；请重新连接并检查。".to_owned());
                    }
                    match backups {
                        Ok(backups) => {
                            self.backups = backups;
                            self.backup_error = None;
                        }
                        Err(error) => self.backup_error = Some(error),
                    }
                }
                WorkerMessage::BackupCreated { result, .. } => {
                    self.backup_busy = false;
                    match result {
                        Ok(backup) => {
                            self.operation_message = Some((
                                Severity::Info,
                                format!("已创建 {} 项设备状态备份。", backup.entry_count),
                            ));
                            self.backups.insert(0, backup);
                        }
                        Err(error) => {
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::BackupInspected { backup_id, result } => {
                    self.backup_inspection_busy = false;
                    if self.selected_restore_backup.as_deref() == Some(backup_id.as_str()) {
                        self.operation_message = Some(match &result {
                            Ok(_) => (
                                Severity::Info,
                                "本机备份清单检查通过；设备绑定未核对，恢复前仍会单独验证。"
                                    .to_owned(),
                            ),
                            Err(error) => (Severity::Error, error.clone()),
                        });
                        self.backup_inspection = Some((backup_id, result));
                    }
                }
                WorkerMessage::BackupExported { backup_id, result } => {
                    self.backup_management_busy = false;
                    match result {
                        Ok(path) => {
                            self.operation_message = Some((
                                Severity::Info,
                                format!("Android 备份 {backup_id} 已导出至：{}", path.display()),
                            ));
                        }
                        Err(error) => {
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::BackupDeleted {
                    backup_id,
                    result,
                    backups,
                } => {
                    self.backup_management_busy = false;
                    let refreshed = backups.is_ok();
                    match backups {
                        Ok(backups) => {
                            self.backups = backups;
                            self.backup_error = None;
                        }
                        Err(error) => self.backup_error = Some(error),
                    }
                    if result.is_ok()
                        && self.selected_restore_backup.as_deref() == Some(backup_id.as_str())
                    {
                        self.selected_restore_backup = None;
                    }
                    match result {
                        Ok(()) if refreshed => {
                            self.operation_message = Some((
                                Severity::Info,
                                format!("Android 备份 {backup_id} 已永久删除。"),
                            ));
                        }
                        Ok(()) => {
                            self.operation_message = Some((
                                Severity::Warning,
                                format!(
                                    "Android 备份 {backup_id} 已删除，但列表刷新失败；请重新检查本机备份。"
                                ),
                            ));
                        }
                        Err(error) => {
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::LegacyBackupDiscovery(result) => {
                    self.legacy_backup_discovery_busy = false;
                    self.operation_message = Some(match &result {
                        Ok(discovery) if !discovery.legacy_root_present => (
                            Severity::Info,
                            "未发现旧版 AndroidAdCleaner 备份目录。".to_owned(),
                        ),
                        Ok(discovery) if discovery.scan_limited => (
                            Severity::Warning,
                            "旧版 Android 备份只读盘点已达到扫描上限或发现目录变化；计数可能不完整。"
                                .to_owned(),
                        ),
                        Ok(_) => (
                            Severity::Info,
                            "旧版 Android 备份只读盘点完成；未读取文件内容或核验可恢复性。"
                                .to_owned(),
                        ),
                        Err(error) => (Severity::Error, error.clone()),
                    });
                    self.legacy_backup_discovery = Some(result);
                }
                WorkerMessage::AdaptationDraftSaved { result, .. } => {
                    self.draft_store_busy = false;
                    match result {
                        Ok(summary) => {
                            self.saved_drafts
                                .retain(|existing| existing.draft_id != summary.draft_id);
                            self.saved_drafts.push(summary);
                            self.saved_drafts.sort_by(|left, right| {
                                right
                                    .created_at_unix_ms
                                    .cmp(&left.created_at_unix_ms)
                                    .then_with(|| left.draft_id.cmp(&right.draft_id))
                            });
                            self.draft_store_loaded = true;
                            self.draft_store_error = None;
                            self.operation_message = Some((
                                Severity::Info,
                                "不可执行机型草稿已保存到当前 Windows 用户数据目录。".to_owned(),
                            ));
                        }
                        Err(error) => self.draft_store_error = Some(error),
                    }
                }
                WorkerMessage::AdaptationDraftList(result) => {
                    self.draft_store_busy = false;
                    match result {
                        Ok(summaries) => {
                            self.saved_drafts = summaries;
                            self.draft_store_loaded = true;
                            self.draft_store_error = None;
                        }
                        Err(error) => self.draft_store_error = Some(error),
                    }
                }
                WorkerMessage::AdaptationDraftLoaded(result) => {
                    self.draft_store_busy = false;
                    match result {
                        Ok(envelope) => {
                            self.opened_saved_draft = Some(envelope);
                            self.opened_saved_draft_error = None;
                        }
                        Err(error) => {
                            self.opened_saved_draft = None;
                            self.opened_saved_draft_error = Some(error);
                        }
                    }
                }
                WorkerMessage::PlatformTools(result) => {
                    self.busy = false;
                    match result {
                        Ok(()) => {
                            self.operation_message =
                                Some((Severity::Info, "Google Platform-Tools 已安装。".to_owned()));
                            self.start_scan();
                        }
                        Err(error) => {
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::Driver(result) => {
                    self.busy = false;
                    match result {
                        Ok(message) => {
                            self.operation_message = Some((Severity::Info, message));
                            self.start_scan();
                        }
                        Err(error) => {
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                }
                WorkerMessage::GoogleDriverPackage {
                    device_instance_id,
                    result,
                } => {
                    self.busy = false;
                    let selected_device_matches = self
                        .selected_usb_device
                        .and_then(|index| self.usb_devices.get(index))
                        .is_some_and(|device| device.instance_id == device_instance_id);
                    if !selected_device_matches {
                        self.install_driver_confirmed = false;
                        self.inf_path.clear();
                        self.operation_message = Some((
                            Severity::Info,
                            "USB 设备选择已变化；已忽略旧预检路径，请为当前设备重新预检。"
                                .to_owned(),
                        ));
                        continue;
                    }
                    match result {
                        Ok(inf_path) => {
                            self.inf_path = inf_path.to_string_lossy().into_owned();
                            self.install_driver_confirmed = false;
                            self.operation_message = Some((
                                Severity::Info,
                                "Google 官方驱动包已下载并完成设备匹配与签名预检；尚未安装。请复核后单独确认安装。"
                                    .to_owned(),
                            ));
                        }
                        Err(error) => {
                            self.install_driver_confirmed = false;
                            self.operation_message = Some((Severity::Error, error));
                        }
                    }
                }
            }
        }
        if disconnected && !had_messages && self.is_busy() {
            let ui_scan_disconnected = self.ui_scan_busy;
            let quick_app_usage_disconnected = self.quick_app_usage_busy;
            self.busy = false;
            self.adb_path_busy = false;
            self.components_busy = false;
            self.diagnostics_busy = false;
            self.ui_scan_busy = false;
            if ui_scan_disconnected {
                self.ui_scan_summary = None;
                self.ui_scan_error =
                    Some("Android 后台连接意外结束；页面扫描结果无法确认，请重新扫描。".to_owned());
            }
            self.notification_plan_busy = false;
            self.notification_verification_busy = false;
            self.notification_apply_busy = false;
            self.notification_apply_confirmed = false;
            self.quick_app_plan_busy = false;
            self.quick_app_action_busy = false;
            self.pending_quick_app_plan = None;
            self.pending_quick_app_legacy_source = None;
            self.quick_app_usage_busy = false;
            self.quick_app_usage_cancellation = None;
            if quick_app_usage_disconnected {
                self.quick_app_usage_report = None;
                self.quick_app_usage_error =
                    Some("使用统计后台任务意外结束；结果未知，未保存设备输出。".to_owned());
            }
            self.cleanup_plan_busy = false;
            self.cleanup_action_busy = false;
            self.backup_busy = false;
            self.backup_management_busy = false;
            self.backup_inspection_busy = false;
            self.backup_inspection = None;
            self.legacy_backup_discovery_busy = false;
            self.pending_delete_backup = None;
            self.stay_awake_restore_plan_busy = false;
            self.stay_awake_restore_busy = false;
            self.dev_off_plan_busy = false;
            self.dev_off_apply_busy = false;
            self.pending_stay_awake_restore_plan = None;
            self.pending_dev_off_plan = None;
            self.stay_awake_restore_confirmed = false;
            self.dev_off_confirmed = false;
            self.finalize_message = Some((
                Severity::Warning,
                "后台连接意外结束；收尾结果无法确认，请在手机上检查相关设置。".to_owned(),
            ));
            self.draft_store_busy = false;
            self.operation_message = Some((
                Severity::Error,
                "Android 后台操作意外结束；请重新检查设备状态。".to_owned(),
            ));
        }
        if rescan_after_adb_update {
            self.start_scan();
        }
        if self.is_busy() || self.upstream_version_check_busy {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        if !self.initial_scan_started && !host_busy {
            self.initial_scan_started = true;
            self.start_scan();
        }
        egui::ScrollArea::vertical()
            .id_source("android_cleaner_panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading("安卓清理");
                ui.label("连接 Android 设备、检查 ADB 与 USB 驱动，并查看广告服务和快应用组件状态。本页扫描只读；任何手机设置变更都会先预览并备份。");
                ui.add_space(10.0);
                self.show_upstream_version_check(ui, host_busy);
                ui.add_space(12.0);
                self.show_adb_section(ui, host_busy);
                ui.add_space(12.0);
                self.show_cleanup_components(ui, host_busy);
                ui.add_space(12.0);
                self.show_notification_channels(ui, host_busy);
                ui.add_space(12.0);
                self.show_quick_app_service(ui, host_busy);
                ui.add_space(12.0);
                self.show_finalize_controls(ui, host_busy);
                ui.add_space(12.0);
                self.show_android_exploration(ui, host_busy);
                ui.add_space(12.0);
                self.show_usb_section(ui, host_busy);
                ui.add_space(12.0);
                let device_ready = self
                    .selected_device
                    .and_then(|index| self.devices.get(index))
                    .is_some_and(|device| {
                        device.connection_state
                            == app_core::android_device::AndroidConnectionState::Device
                    });
                self.show_backup_section(ui, host_busy, device_ready);
                if let Some((severity, message)) = &self.operation_message {
                    let color = match severity {
                        Severity::Trace => crate::material::primary(),
                        Severity::Info => crate::material::primary(),
                        Severity::Warning => crate::material::warning(),
                        Severity::Error => crate::material::error(),
                    };
                    ui.add_space(8.0);
                    ui.colored_label(color, message);
                }
            });
    }

    fn show_upstream_version_check(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.strong("AndroidAdCleaner 上游版本");
                if ui
                    .add_enabled(
                        !self.upstream_version_check_busy && !host_busy,
                        egui::Button::new("检查上游版本"),
                    )
                    .clicked()
                {
                    self.start_upstream_version_check();
                }
            });
            ui.small(format!(
                "仅比较固定迁移基线 {} 与 AndroidAdCleaner 上游版本；这不是 AntiDefender 更新检查。请求只含固定版本端点所需的通用 HTTP 头，不含设备、电脑或安装信息；远端服务器仍可能看到请求来源 IP。不下载或安装更新。",
                ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION
            ));
            match self.upstream_version_check.as_ref() {
                Some(Ok(result)) => {
                    let status = match result.status {
                        AndroidAppUpdateStatus::UpdateAvailable => {
                            "上游存在比迁移基线更新的版本。"
                        }
                        AndroidAppUpdateStatus::UpToDate => {
                            "迁移基线不低于上游最新版本。"
                        }
                    };
                    ui.label(format!(
                        "迁移基线 {} · 上游最新 {} · {status}",
                        result.current_version, result.latest_version
                    ));
                    ui.hyperlink_to("打开固定上游发布/下载说明页", ANDROID_APP_RELEASE_PAGE);
                }
                Some(Err(error)) => {
                    ui.colored_label(crate::material::warning(), error);
                }
                None => {
                    ui.label("点击按钮后才会发起版本查询；打开本页不会联网检查。");
                }
            }
        });
    }

    fn start_upstream_version_check(&mut self) {
        if self.upstream_version_check_busy {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.upstream_version_receiver = Some(receiver);
        self.upstream_version_check = None;
        self.upstream_version_check_busy = true;
        let task_handle = self.task_handle.clone();
        thread::spawn(move || {
            let mut task = task_handle.begin(
                "检查 AndroidAdCleaner 上游版本",
                "系统维护",
                TaskOrigin::User,
                false,
            );
            task.progress(
                "请求上游版本号",
                None,
                None,
                "仅在用户点击后查询固定 HTTPS 端点；不传设备、电脑或安装标识。服务器仍可能看到来源 IP。",
            );
            let result = AndroidAppVersionChecker
                .check_latest(ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION)
                .map_err(|_| "无法读取 AndroidAdCleaner 上游版本；请检查网络后重试。".to_owned());
            let success = result.is_ok();
            let _ = sender.send(result);
            task.finish(
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "AndroidAdCleaner 上游版本查询结束；未下载或安装更新。",
            );
        });
    }

    fn start_configure_adb_path(&mut self) {
        if self.is_busy() {
            return;
        }
        let raw_path = self.adb_path_input.trim();
        if raw_path.is_empty() {
            self.adb_path_error = Some("请输入 adb.exe 路径或 Platform-Tools 文件夹。".to_owned());
            return;
        }
        let supplied_path = PathBuf::from(raw_path);
        if !supplied_path.is_absolute() {
            self.adb_path_error = Some("ADB 路径必须是绝对路径。".to_owned());
            return;
        }
        let adb_path = if supplied_path.is_dir() {
            supplied_path.join("adb.exe")
        } else {
            supplied_path
        };
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.adb_path_busy = true;
        self.adb_path_error = None;
        let task_handle = self.task_handle.clone();
        let adb_settings_store = self.adb_settings_store;
        thread::spawn(move || {
            let mut task =
                task_handle.begin("校验 Android ADB 路径", "系统维护", TaskOrigin::User, false);
            task.progress(
                "检查 ADB 版本",
                None,
                None,
                "先运行 adb version；通过后才保存当前用户的本地路径配置。",
            );
            let result = validate_adb_path(&adb_path)
                .map_err(|error| error.to_string())
                .and_then(|version| {
                    adb_settings_store
                        .save(&adb_path)
                        .map(|()| version)
                        .map_err(|error| error.to_string())
                });
            let status = if result.is_ok() {
                OperationStatus::Success
            } else {
                OperationStatus::Failure
            };
            let summary = if result.is_ok() {
                "ADB 路径校验通过并已保存本机配置。"
            } else {
                "ADB 路径校验或本机配置保存失败；此前有效设置未被覆盖。"
            };
            let _ = sender.send(WorkerMessage::AdbPathValidated {
                path: adb_path,
                result,
            });
            task.finish(status, summary);
        });
    }

    fn clear_configured_adb_path(&mut self) {
        if self.is_busy() {
            return;
        }
        match self.adb_settings_store.clear() {
            Ok(()) => {
                self.adb.set_user_configured_path(None);
                self.configured_adb_path = None;
                self.adb_path_input.clear();
                self.adb_path_error = None;
                self.operation_message =
                    Some((Severity::Info, "已清除本机手动 ADB 路径。".to_owned()));
                self.start_scan();
            }
            Err(error) => self.adb_path_error = Some(error.to_string()),
        }
    }

    fn show_adb_section(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading("ADB 与设备");
                if ui
                    .add_enabled(!self.is_busy() && !host_busy, egui::Button::new("重新检查"))
                    .clicked()
                {
                    self.start_scan();
                }
            });
            if let Some(candidate) = self.candidates.iter().find(|candidate| candidate.usable) {
                ui.label(format!(
                    "ADB：{}（{}）",
                    candidate.version.as_deref().unwrap_or("可用"),
                    candidate.source.label()
                ));
            } else if let Some(error) = &self.adb_error {
                ui.colored_label(crate::material::warning(), error);
            } else if !self.busy {
                ui.label("尚未找到可用的 ADB。可使用官方 Platform-Tools 或配置现有 ADB。");
            }
            let mut apply_adb_path = false;
            let mut clear_adb_path = false;
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled(
                    !self.is_busy() && !host_busy,
                    egui::TextEdit::singleline(&mut self.adb_path_input)
                        .desired_width(360.0)
                        .hint_text("adb.exe 完整路径或 Platform-Tools 文件夹"),
                );
                apply_adb_path = ui
                    .add_enabled(
                        !self.is_busy() && !host_busy,
                        egui::Button::new("验证并使用"),
                    )
                    .clicked();
                clear_adb_path = ui
                    .add_enabled(
                        !self.is_busy()
                            && !host_busy
                            && (self.configured_adb_path.is_some()
                                || self.adb_path_error.is_some()),
                        egui::Button::new("恢复自动查找"),
                    )
                    .clicked();
            });
            ui.small("路径仅保存在当前 Windows 用户的 LocalAppData；校验通过后才生效。清除后按环境变量、Android SDK、PATH 和管理副本自动查找。");
            if let Some(path) = &self.configured_adb_path {
                ui.small(format!("当前手动路径：{}", path.display()));
            }
            if let Some(error) = &self.adb_path_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if apply_adb_path {
                self.start_configure_adb_path();
            }
            if clear_adb_path {
                self.clear_configured_adb_path();
            }
            if self.devices.is_empty() {
                ui.label("未发现已连接设备。请启用手机 USB 调试并确认手机上的授权提示。");
            } else {
                let previous_selection = self.selected_device;
                let selected_label = self
                    .selected_device
                    .and_then(|index| self.devices.get(index))
                    .map(|device| {
                        format!(
                            "{} · 设备 {}",
                            device.redacted_label(),
                            self.selected_device.unwrap_or_default() + 1
                        )
                    })
                    .unwrap_or_else(|| "选择要操作的设备".to_owned());
                ui.add_enabled_ui(!self.is_busy() && !host_busy, |ui| {
                    egui::ComboBox::from_id_source("android_device_select")
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            for (index, device) in self.devices.iter().enumerate() {
                                let label = format!(
                                    "{} · 设备 {} · {}",
                                    device.redacted_label(),
                                    index + 1,
                                    device.connection_state.label()
                                );
                                ui.selectable_value(&mut self.selected_device, Some(index), label);
                            }
                        });
                });
                if self.selected_device != previous_selection {
                    self.clear_quick_app_usage();
                    self.device_check_summary = None;
                    self.device_check_error = None;
                    self.components.clear();
                    self.components_scanned = false;
                    self.components_error = None;
                    self.selected_components.clear();
                    self.pending_cleanup_plan = None;
                    self.cleanup_confirmed = false;
                    self.cleanup_failures.clear();
                    self.notification_channels = None;
                    self.notification_error = None;
                    self.notification_plan_error = None;
                    self.notification_verification = None;
                    self.notification_verification_error = None;
                    self.clear_notification_channel_filter();
                    self.selected_notification_channels.clear();
                    self.pending_notification_plan = None;
                    self.pending_notification_restore_backup_id = None;
                    self.pending_notification_enable = false;
                    self.quick_app_state = None;
                    self.quick_app_error = None;
                    self.quick_app_handler_recognition = None;
                    self.exploration = None;
                    self.exploration_error = None;
                    self.ui_scan_summary = None;
                    self.ui_scan_error = None;
                    self.draft_editors.clear();
                    self.draft_preview = None;
                    self.draft_diagnostics.clear();
                    self.draft_error = None;
                    self.pending_quick_app_plan = None;
                    self.pending_quick_app_legacy_source = None;
                    self.quick_app_confirmed = false;
                    self.clear_finalize_state();
                    if self.device_ready() && !host_busy {
                        self.start_component_scan();
                    }
                }
                if let Some(device) = self
                    .selected_device
                    .and_then(|index| self.devices.get(index))
                    .cloned()
                {
                    ui.label(format!("连接状态：{}", device.connection_state.label()));
                    if device.connection_state
                        != app_core::android_device::AndroidConnectionState::Device
                    {
                        ui.colored_label(
                            crate::material::warning(),
                            "设备未授权或当前不可用；清理与设置变更不可用。",
                        );
                    } else {
                        if let Some(summary) = self.device_check_summary.clone() {
                            self.show_recipe_diagnostic(ui, &device, &summary);
                        } else if let Some(error) = &self.device_check_error {
                            ui.colored_label(crate::material::warning(), error);
                        } else if !self.diagnostics_busy {
                            ui.small("选择已授权设备后读取设备属性与配方匹配；该操作只读。");
                        }
                    }
                }
            }
            ui.separator();
            ui.checkbox(
                &mut self.install_tools_confirmed,
                "我确认下载并安装 Google 官方 Platform-Tools 到 runtimes/android。",
            );
            if ui
                .add_enabled(
                    self.install_tools_confirmed && !self.is_busy() && !host_busy,
                    egui::Button::new("安装官方 ADB 工具"),
                )
                .clicked()
            {
                self.install_tools_confirmed = false;
                self.start_platform_tools_install();
            }
        });
    }

    fn show_recipe_diagnostic(
        &mut self,
        ui: &mut egui::Ui,
        device: &AndroidDeviceInfo,
        summary: &AndroidDeviceCheckSummary,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "品牌：{} · 型号：{}",
                summary.brand.as_deref().unwrap_or("无法确认"),
                summary.model.as_deref().unwrap_or("无法确认")
            ));
            ui.label(format!(
                "Android：{} · 系统构建：{}",
                summary.android_release.as_deref().unwrap_or("无法确认"),
                summary.build.as_deref().unwrap_or("无法确认")
            ));
        });
        ui.label(match summary.stay_on_while_plugged_in {
            Some(value) => format!("插电常亮设置位掩码：{value}"),
            None => "插电常亮设置：无法确认".to_owned(),
        });
        ui.label(match summary.developer_options_enabled {
            Some(true) => "开发者选项：开启".to_owned(),
            Some(false) => "开发者选项：关闭".to_owned(),
            None => "开发者选项：无法确认".to_owned(),
        });
        if !summary.recipe_catalog_available {
            ui.colored_label(
                crate::material::warning(),
                "本地机型配方目录不可用；未能核对配方或构建版本。",
            );
            return;
        }
        let Some(catalog) = &self.recipe_catalog else {
            if let Some(error) = &self.recipe_catalog_error {
                ui.colored_label(crate::material::warning(), error);
            }
            return;
        };
        let checked_device = AndroidDeviceInfo {
            serial: device.serial.clone(),
            brand: summary.brand.clone().unwrap_or_default(),
            model: summary.model.clone().unwrap_or_default(),
            android_release: summary.android_release.clone().unwrap_or_default(),
            build: summary.build.clone().unwrap_or_default(),
            vendor_os_version: summary.vendor_os_version.clone().unwrap_or_default(),
            connection_state: device.connection_state,
        };
        let selection = select_android_recipe(&checked_device, catalog);
        let Some(recipe) = selection.recipe.as_ref() else {
            ui.small(format!("机型配方：{}", selection.explanation));
            return;
        };
        let match_label = match selection.match_kind {
            AndroidRecipeMatchKind::ExactModel => "本型号",
            AndroidRecipeMatchKind::SameBrandFallback => "同品牌参考",
            AndroidRecipeMatchKind::Unsupported => "未匹配",
        };
        let build_label = match selection.build_match {
            AndroidBuildMatch::Unspecified => "未标注版本",
            AndroidBuildMatch::Matched => "版本匹配",
            AndroidBuildMatch::Mismatch => "版本不匹配",
            AndroidBuildMatch::DeviceVersionUnavailable => "设备版本未读取",
        };
        ui.small(format!(
            "机型配方：{} · {} · {} · 来源步骤 {} 项",
            recipe.id,
            match_label,
            build_label,
            recipe.source_steps.len()
        ));
        let implementation_message = match recipe.implementation_status {
            AndroidRecipeImplementationStatus::DiagnosticOnly => {
                "该配方仍为诊断态；未迁移交互动作，应用不会执行上游脚本。"
            }
            AndroidRecipeImplementationStatus::PartiallyMigrated => {
                "该配方只有部分步骤完成审查；共享安全门或配方门未解除前不会生成动作计划。"
            }
            AndroidRecipeImplementationStatus::Executable => {
                "该配方已完成静态映射；执行计划仍要求精确机型与系统版本命中，并通过共享安全门。"
            }
        };
        ui.colored_label(crate::material::warning(), implementation_message);
        if !self.recipe_coverage_reports.contains_key(&recipe.id) {
            let report = AndroidRecipeCoverageReport::from_catalog(catalog, &recipe.id);
            self.recipe_coverage_reports
                .insert(recipe.id.clone(), report);
        }
        let Some(report_result) = self.recipe_coverage_reports.get(&recipe.id) else {
            return;
        };
        match report_result {
            Ok(report) => {
                ui.collapsing("查看配方静态迁移覆盖", |ui| {
                    ui.small("以下内容来自应用内固定配方台账，不读取手机页面，也不代表当前设备上已验证或可执行。");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("来源步骤：{}", report.steps.len()));
                        ui.label(format!("仅分类映射：{}", report.mapped_metadata_count));
                        ui.label(format!("部分来源证据：{}", report.partial_source_evidence_count));
                        ui.label(format!("缺少来源证据：{}", report.unsupported_source_evidence_count));
                        ui.label(format!("未支持执行步骤：{}", report.unsupported_step_count));
                        ui.label(format!("可执行步骤：{}", report.executable_step_count));
                    });
                    if !report.shared_migration_gates.is_empty() {
                        ui.strong(format!("共享执行安全门（{} 项）", report.shared_migration_gates.len()));
                        for gate in &report.shared_migration_gates {
                            ui.small(format!("• {}", android_recipe_migration_gate_label(*gate)));
                        }
                    }
                    if !report.recipe_migration_gates.is_empty() {
                        ui.strong(format!("本配方未解除的迁移门槛（{} 项）", report.recipe_migration_gates.len()));
                        for gate in &report.recipe_migration_gates {
                            ui.small(format!("• {}", android_recipe_migration_gate_label(*gate)));
                        }
                    }
                    ui.collapsing(format!("来源步骤明细（{} 项）", report.steps.len()), |ui| {
                        for step in &report.steps {
                            ui.group(|ui| {
                                ui.label(format!("{}. {}", step.index + 1, step.source_label));
                                ui.small(format!(
                                    "功能面：{} · 元数据：{} · 来源证据：{} · 执行状态：{}",
                                    android_recipe_surface_label(step.surface),
                                    android_recipe_metadata_status_label(step.metadata_status),
                                    android_recipe_source_evidence_status_label(
                                        step.source_evidence.status
                                    ),
                                    android_recipe_execution_status_label(step.execution_status),
                                ));
                            });
                        }
                    });
                });
            }
            Err(_) => {
                ui.colored_label(
                    crate::material::warning(),
                    "暂时无法读取该配方的静态覆盖报告；配方仍不可执行。",
                );
            }
        }
    }

    fn show_notification_channels(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.group(|ui| {
            ui.heading("通知渠道候选");
            ui.small("候选默认不勾选。关闭可批量处理所选渠道，但会逐项核对已识别的系统通知页和唯一渠道开关；任一项无法确认时停止后续项目，不按坐标猜测。请保持手机亮屏并解锁。");
            if let Some(error) = &self.notification_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if let Some(error) = &self.notification_plan_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if let Some(error) = &self.notification_verification_error {
                ui.colored_label(crate::material::warning(), error);
            }
            let (candidate_count, matching_count) = {
                let Some(scan) = &self.notification_channels else {
                    if !self.diagnostics_busy && self.notification_error.is_none() {
                        ui.label("选择一台已授权设备后读取通知渠道。");
                    }
                    return;
                };
                ui.label(format!(
                    "发现 {} 个候选；跳过 {} 个保护、服务或不确定渠道。",
                    scan.candidates.len(),
                    scan.skipped.disabled
                        + scan.skipped.deleted
                        + scan.skipped.app_notifications_blocked
                        + scan.skipped.not_marketing
                        + scan.skipped.service_or_system
                        + scan.skipped.protected
                        + scan.skipped.foreground_service
                        + scan.skipped.truncated_id
                        + scan.skipped.system_locked
                        + scan.skipped.unknown
                ));
                ui.horizontal(|ui| {
                    ui.label("搜索");
                    ui.add_sized(
                        [ui.available_width(), ui.spacing().interact_size.y],
                        egui::TextEdit::singleline(&mut self.notification_search)
                            .hint_text("包名、渠道名或渠道 ID"),
                    );
                });

                let query = self.notification_search.trim().to_lowercase();
                if self.notification_search_cache_query.as_deref() != Some(query.as_str()) {
                    self.notification_search_matches = if query.is_empty() {
                        (0..scan.candidates.len()).collect()
                    } else {
                        scan.candidates
                            .iter()
                            .enumerate()
                            .filter_map(|(index, candidate)| {
                                (candidate.package_name.to_lowercase().contains(&query)
                                    || candidate.name.to_lowercase().contains(&query)
                                    || candidate.channel_id.to_lowercase().contains(&query))
                                .then_some(index)
                            })
                            .collect()
                    };
                    self.notification_search_cache_query = Some(query);
                }

                let selection_enabled =
                    self.device_ready() && !self.is_busy() && !host_busy;
                let updates = {
                    let selected_channels = &self.selected_notification_channels;
                    let mut updates = Vec::new();
                    if self.notification_search_matches.is_empty() {
                        ui.label("没有匹配的通知渠道候选。");
                    } else {
                        egui::ScrollArea::vertical()
                            .id_source("android_notification_channel_candidates")
                            .max_height(180.0)
                            .show_rows(
                                ui,
                                ui.spacing().interact_size.y,
                                self.notification_search_matches.len(),
                                |ui, rows| {
                                    for visible_index in rows {
                                        let candidate_index =
                                            self.notification_search_matches[visible_index];
                                        let candidate = &scan.candidates[candidate_index];
                                        let key = (
                                            candidate.package_name.clone(),
                                            candidate.channel_id.clone(),
                                        );
                                        let mut selected = selected_channels.contains(&key);
                                        let enabled =
                                            selection_enabled && !candidate.default_selected;
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add_enabled(
                                                    enabled,
                                                    egui::Checkbox::new(
                                                        &mut selected,
                                                        format!(
                                            "{} · {} · {} · {}",
                                                            candidate.package_name,
                                                            candidate.name,
                                            candidate.channel_id,
                                            if candidate.enabled { "已开启" } else { "已关闭" }
                                                        ),
                                                    ),
                                                )
                                                .changed()
                                            {
                                                updates.push((key, selected));
                                            }
                                        });
                                    }
                                },
                            );
                    }
                    updates
                };
                let changed_selection = !updates.is_empty();
                for (key, selected) in updates {
                    if selected {
                        self.selected_notification_channels.insert(key);
                    } else {
                        self.selected_notification_channels.remove(&key);
                    }
                }
                if changed_selection {
                    self.notification_apply_confirmed = false;
                    self.pending_notification_plan = None;
                    self.pending_notification_restore_backup_id = None;
                    self.pending_notification_enable = false;
                    self.notification_plan_error = None;
                    self.notification_verification = None;
                    self.notification_verification_error = None;
                }
                (scan.candidates.len(), self.notification_search_matches.len())
            };
            let selected_notification_state = self.selected_notification_channels_state();
            ui.horizontal(|ui| {
                ui.label(format!(
                    "搜索结果 {matching_count}/{candidate_count} · 已选 {} 项",
                    self.selected_notification_channels.len(),
                ));
                if ui
                    .add_enabled(
                        selected_notification_state == Some(true)
                            && self.device_ready()
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("预览关闭所选渠道"),
                    )
                    .clicked()
                {
                    self.start_notification_disable_preview();
                }
                if ui
                    .add_enabled(
                        selected_notification_state == Some(false)
                            && self.device_ready()
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("预览启用所选渠道"),
                    )
                    .clicked()
                {
                    self.start_notification_enable_preview();
                }
                if ui
                    .add_enabled(
                        self.selected_restore_backup.as_deref().is_some_and(|backup_id| {
                            self.backups
                                .iter()
                                .any(|backup| backup.backup_id == backup_id)
                        })
                            && self.device_ready()
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("从所选备份预览恢复"),
                    )
                    .clicked()
                {
                    self.start_notification_restore_preview();
                }
                if ui
                    .add_enabled(
                        !self.selected_notification_channels.is_empty()
                            && self.selected_notification_channels.len() <= 512
                            && self.device_ready()
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("复核所选渠道状态"),
                    )
                    .clicked()
                {
                    self.start_notification_channel_verification();
                }
                if ui
                    .add_enabled(
                        self.pending_notification_plan.is_some() && !self.notification_plan_busy,
                        egui::Button::new("清除预览"),
                    )
                    .clicked()
                {
                    self.pending_notification_plan = None;
                    self.pending_notification_restore_backup_id = None;
                    self.pending_notification_enable = false;
                    self.notification_apply_confirmed = false;
                    self.notification_plan_error = None;
                }
            });
            if self.selected_notification_channels.len() > 512 {
                ui.small("单次最多复核 512 个渠道；请减少选择数量。");
            }
            if let Some(plan) = &self.pending_notification_plan {
                ui.separator();
                ui.strong(format!("只读预览：{} 个目标渠道", plan.changes().len()));
                ui.label(if self.pending_notification_restore_backup_id.is_some() {
                    "尚未执行设置变更。恢复将处理所选同设备备份中的渠道记录；先生成一份覆盖全部目标的执行前备份，再逐项复读系统状态与页面开关。任一项无法确认时停止后续操作。"
                } else if self.pending_notification_enable {
                    "尚未执行设置变更。仅会启用当前已关闭且通过营销候选、保护项、系统锁定和服务通知规则复核的所选渠道；先备份全部目标的当前状态，再逐项复读系统状态与页面开关。任一项无法确认时停止后续操作。"
                } else {
                    "尚未执行设置变更。关闭将处理所选渠道；先生成一份覆盖全部目标的执行前备份，再逐项复读系统状态与页面开关。任一项无法确认时停止后续操作。"
                });
                egui::ScrollArea::vertical()
                    .id_source("android_notification_channel_plan")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for change in plan.changes() {
                            ui.label(format!(
                                "{} · {} · {}：{} → {}",
                                change.package_name,
                                change.name,
                                change.channel_id,
                                if change.expected_enabled {
                                    "已启用"
                                } else {
                                    "已关闭"
                                },
                                if change.desired_enabled {
                                    "启用"
                                } else {
                                    "关闭"
                                }
                            ));
                        }
                    });
            }
            if self.pending_notification_plan.is_some() {
                let plan_count = self
                    .pending_notification_plan
                    .as_ref()
                    .map(|plan| plan.changes().len())
                    .unwrap_or_default();
                if plan_count > 0 {
                    ui.checkbox(
                        &mut self.notification_apply_confirmed,
                        if self.pending_notification_restore_backup_id.is_some() {
                            format!(
                                "我已核对手机、来源备份和 {} 个目标渠道，并确认逐项恢复。",
                                plan_count
                            )
                        } else if self.pending_notification_enable {
                            format!(
                                "我已核对手机、{} 个目标渠道和备份说明，并确认逐项启用。",
                                plan_count
                            )
                        } else {
                            format!(
                                "我已核对手机、{} 个目标渠道和备份说明，并确认逐项关闭。",
                                plan_count
                            )
                        },
                    );
                    ui.small(format!(
                        "执行确认短语：{}",
                        if self.pending_notification_restore_backup_id.is_some() {
                            ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION
                        } else if self.pending_notification_enable {
                            ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION
                        } else {
                            ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION
                        }
                    ));
                    if ui
                        .add_enabled(
                            self.notification_apply_confirmed
                                && self.device_ready()
                                && !self.is_busy()
                                && !host_busy,
                            egui::Button::new(
                                if self.pending_notification_restore_backup_id.is_some() {
                                    format!("备份并恢复 {plan_count} 项")
                                } else if self.pending_notification_enable {
                                    format!("备份并启用 {plan_count} 项")
                                } else {
                                    format!("备份并关闭 {plan_count} 项")
                                },
                            ),
                        )
                        .clicked()
                    {
                        if self.pending_notification_restore_backup_id.is_some() {
                            self.start_notification_channel_restore();
                        } else if self.pending_notification_enable {
                            self.start_notification_channel_enable();
                        } else {
                            self.start_notification_channel_disable();
                        }
                    }
                }
            }
            if let Some(verification) = &self.notification_verification {
                ui.separator();
                ui.strong(format!("只读状态复核：{} 个所选渠道", verification.items.len()));
                ui.label(format!(
                    "仍开启且未命中保护规则：{} 项 · 未知：{} 项",
                    verification.still_enabled_unprotected, verification.unknown_count
                ));
                ui.colored_label(
                    crate::material::primary(),
                    "此结果只报告当前可读状态；不会更改通知设置，也不表示已执行清理。",
                );
                egui::ScrollArea::vertical()
                    .id_source("android_notification_channel_verification")
                    .max_height(132.0)
                    .show_rows(ui, 20.0, verification.items.len(), |ui, rows| {
                        for index in rows {
                            let item = &verification.items[index];
                            let state = notification_channel_state_label(item.state);
                            let protected = if item.protected { " · 保护规则命中" } else { "" };
                            ui.label(format!(
                                "{} · {}：{}{}",
                                item.package_name, item.channel_id, state, protected
                            ));
                        }
                    });
            }
        });
    }

    fn show_quick_app_service(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.group(|ui| {
            ui.heading("Vivo / iQOO 快应用服务");
            ui.small("只有上游明确验证过的 Vivo/iQOO 服务开关提供写入；其他品牌仅保留固定组件的只读检查。旧版快应用备份可从当前用户旧备份目录中显式选择，原文件会保留。");
            if let Some(error) = &self.quick_app_error {
                ui.colored_label(crate::material::warning(), error);
            } else if let Some(state) = self.quick_app_state {
                ui.label(format!("状态：{}", state.label()));
            } else if !self.diagnostics_busy {
                ui.label("选择一台已授权设备后检查服务状态。");
            }
            ui.label("关闭会先备份设置，再结束固定进程 com.vivo.hybrid；恢复只还原服务开关，不会启动应用。");

            let state = self.quick_app_state;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        state == Some(AndroidQuickAppServiceState::Enabled)
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("预览关闭服务"),
                    )
                    .clicked()
                {
                    self.start_quick_app_disable_preview();
                }
                if ui
                    .add_enabled(
                        self.selected_restore_backup.is_some()
                            && self.device_ready()
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("按备份预览恢复"),
                    )
                    .clicked()
                {
                    self.start_quick_app_restore_preview();
                }
                if ui
                    .add_enabled(
                        self.device_ready() && !self.is_busy() && !host_busy,
                        egui::Button::new("选择旧备份恢复…"),
                    )
                    .clicked()
                {
                    let legacy_root = std::env::var_os("APPDATA")
                        .map(PathBuf::from)
                        .map(|path| path.join("AndroidAdCleaner").join("backups"))
                        .filter(|path| path.is_dir());
                    let mut dialog =
                        rfd::FileDialog::new().add_filter("快应用备份 JSON", &["json"]);
                    if let Some(root) = legacy_root {
                        dialog = dialog.set_directory(root);
                    }
                    if let Some(path) = dialog.pick_file() {
                        self.start_quick_app_legacy_restore_preview(path);
                    }
                }
            });
            let Some(plan) = self.pending_quick_app_plan.clone() else {
                return;
            };
            ui.separator();
            ui.strong("快应用服务变更预览");
            ui.label(format!(
                "目标状态：{} → {}",
                if plan.expected_enabled() { "开启" } else { "关闭" },
                if plan.desired_enabled() { "开启" } else { "关闭" }
            ));
            if let Some(backup_id) = plan.source_backup_id() {
                ui.label(format!("恢复来源备份：{backup_id}"));
            } else if self.pending_quick_app_legacy_source.is_some() {
                ui.label("恢复来源：你选择的旧版备份；原文件不会删除或改写。");
            }
            if plan.force_stop_required() {
                ui.colored_label(
                    crate::material::warning(),
                    "确认后将关闭开关，并 force-stop 固定包 com.vivo.hybrid。",
                );
            }
            if plan.requires_confirmation() {
                ui.label("恢复范围：仅快应用服务开关。请核对确认短语：");
                ui.code(ANDROID_QUICKAPP_SERVICE_CONFIRMATION);
                ui.checkbox(
                    &mut self.quick_app_confirmed,
                    "我已核对上方精确确认短语，并确认执行此变更。",
                );
            } else {
                ui.label("开关已处于目标状态；无需写入或 force-stop。");
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.device_ready()
                            && !self.is_busy()
                            && !host_busy
                            && (!plan.requires_confirmation() || self.quick_app_confirmed),
                        egui::Button::new("确认并执行快应用变更"),
                    )
                    .clicked()
                {
                    self.start_apply_quick_app_plan();
                }
                if ui
                    .add_enabled(!self.quick_app_action_busy, egui::Button::new("取消预览"))
                    .clicked()
                {
                    self.pending_quick_app_plan = None;
                    self.pending_quick_app_legacy_source = None;
                    self.quick_app_confirmed = false;
                }
            });
        });
    }

    fn show_finalize_controls(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.group(|ui| {
            ui.heading("收尾与调试设置");
            ui.small("所有写入都绑定当前选中的手机，并在执行前重新核对状态。关闭 USB 调试可能立即断开连接，断连不代表已成功关闭。");
            let device_ready = self.device_ready();
            if !device_ready {
                ui.label("选择一台已授权设备后，才能生成收尾预览。");
            }

            ui.separator();
            ui.strong("仅恢复插电常亮");
            ui.small("只恢复所选同设备备份中的插电常亮值；执行前保存当前值并在写入后复读验证。不会发送 HOME，也不会恢复其他设置。");
            if ui
                .add_enabled(
                    self.selected_restore_backup.is_some()
                        && device_ready
                        && !self.is_busy()
                        && !host_busy,
                    egui::Button::new("预览插电常亮恢复"),
                )
                .clicked()
            {
                self.start_stay_awake_restore_preview();
            }
            if let Some(plan) = self.pending_stay_awake_restore_plan.clone() {
                ui.label(format!(
                    "同设备备份 {}：插电常亮值 {} → {}。确认后先创建执行前备份，再写入并复读目标值；不会执行其他操作。",
                    plan.source_backup_id(),
                    plan.expected_stay_on(),
                    plan.desired_stay_on()
                ));
                ui.label("精确确认短语：");
                ui.code(ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION);
                ui.checkbox(
                    &mut self.stay_awake_restore_confirmed,
                    "我已核对手机、来源备份和恢复值，并确认仅恢复插电常亮。",
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            device_ready
                                && self.stay_awake_restore_confirmed
                                && !self.is_busy()
                                && !host_busy,
                            egui::Button::new("确认并仅恢复此设置"),
                        )
                        .clicked()
                    {
                        self.start_stay_awake_restore();
                    }
                    if ui
                        .add_enabled(
                            !self.stay_awake_restore_busy,
                            egui::Button::new("取消预览"),
                        )
                        .clicked()
                    {
                        self.clear_stay_awake_restore_state();
                    }
                });
            }
            ui.separator();
            ui.strong("关闭开发者选项与调试");
            ui.small("顺序为无线调试、开发者选项、USB 调试。USB 调试最后关闭；若连接中断，结果可能无法确认，需在手机端检查。");
            if ui
                .add_enabled(
                    device_ready && !self.is_busy() && !host_busy,
                    egui::Button::new("检查并生成关闭预览"),
                )
                .clicked()
            {
                self.start_dev_off_preview();
            }
            if let Some(plan) = self.pending_dev_off_plan.clone() {
                ui.label(format!(
                    "当前状态：无线调试 {} · 开发者选项 {} · USB 调试 {}。",
                    enabled_state_label(plan.wireless_debugging_enabled()),
                    enabled_state_label(plan.development_options_enabled()),
                    enabled_state_label(plan.usb_debugging_enabled())
                ));
                if plan.has_changes() {
                    ui.colored_label(
                        crate::material::warning(),
                        "确认后会按预览顺序关闭；USB 调试最后关闭可能使结果无法从电脑复读。",
                    );
                    ui.label("精确确认短语：");
                    ui.code(ANDROID_DEV_OFF_CONFIRMATION);
                    ui.checkbox(
                        &mut self.dev_off_confirmed,
                        "我已确认断开连接后可能需要在手机上重新开启调试。",
                    );
                } else {
                    ui.label("三项设置均已关闭；无需写入。");
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            plan.has_changes()
                                && device_ready
                                && self.dev_off_confirmed
                                && !self.is_busy()
                                && !host_busy,
                            egui::Button::new("确认并关闭调试"),
                        )
                        .clicked()
                    {
                        self.start_apply_dev_off_plan();
                    }
                    if ui
                        .add_enabled(!self.dev_off_apply_busy, egui::Button::new("取消预览"))
                        .clicked()
                    {
                        self.pending_dev_off_plan = None;
                        self.dev_off_confirmed = false;
                    }
                });
            }
            if let Some((severity, message)) = &self.finalize_message {
                let color = match severity {
                    Severity::Trace | Severity::Info => crate::material::primary(),
                    Severity::Warning => crate::material::warning(),
                    Severity::Error => crate::material::error(),
                };
                ui.colored_label(color, message);
            }
        });
    }

    fn show_android_exploration(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let report_snapshot = self.exploration.clone();
        let exploration_error = self.exploration_error.clone();
        let ui_scan_summary = self.ui_scan_summary.clone();
        let ui_scan_error = self.ui_scan_error.clone();
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading("机型探路（只读）");
                if ui
                    .add_enabled(
                        self.device_ready() && !self.is_busy(),
                        egui::Button::new("重新读取当前页面"),
                    )
                    .clicked()
                {
                    self.start_component_scan();
                }
            });
            ui.small(
                "探路只保留开关临时编号和状态，不会自动保存页面文字、控件 ID 或截图；草稿标签由你手工填写。",
            );
            ui.horizontal_wrapped(|ui| {
                ui.strong("当前页面开关扫描");
                if ui
                    .add_enabled(
                        self.device_ready() && !self.is_busy() && !host_busy,
                        egui::Button::new("扫描并显示开关"),
                    )
                    .on_hover_text(format!(
                        "逐屏滚动当前前台应用中可安全识别的纵向列表，最多 {} 屏。",
                        MAX_ANDROID_UI_SCAN_PAGES
                    ))
                    .clicked()
                {
                    self.start_ui_scan();
                }
            });
            ui.small("扫描会滚动手机当前页面并停留在扫描位置；只读取当前应用的开关标签和状态，不点击控件、不修改设置。标签和状态仅在本次页面显示，持久日志、报告与备份不保存明细；过程和计数显示在任务中心控制台。");
            if let Some(error) = &ui_scan_error {
                ui.colored_label(crate::material::warning(), error);
            } else if let Some(summary) = ui_scan_summary.as_ref() {
                let stop_reason = if summary.reached_end {
                    "已到页面末尾".to_owned()
                } else {
                    format!("达到 {} 屏上限", MAX_ANDROID_UI_SCAN_PAGES)
                };
                ui.label(format!(
                    "扫描 {} 屏 · 找到 {} 个有唯一标签的标准开关 · {}",
                    summary.pages_scanned,
                    summary.toggles.len(),
                    stop_reason
                ));
                if summary.output_truncated {
                    ui.colored_label(
                        crate::material::warning(),
                        "部分开关缺少唯一标签或结果达到容量上限，列表不完整。",
                    );
                }
                if summary.toggles.is_empty() {
                    ui.small("没有识别到带唯一标签的标准开关；这不表示页面没有其他控件。");
                } else {
                    egui::ScrollArea::vertical()
                        .id_source("android_ui_scan_results")
                        .max_height(180.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for toggle in &summary.toggles {
                                let state = match toggle.checked {
                                    Some(true) => "已开启",
                                    Some(false) => "已关闭",
                                    None => "状态未知",
                                };
                                ui.small(format!(
                                    "{} · {} · {}",
                                    toggle.label.as_deref().unwrap_or("未识别标签"),
                                    state,
                                    if toggle.enabled { "可操作" } else { "不可操作" }
                                ));
                            }
                        });
                }
            }
            if let Some(error) = &exploration_error {
                ui.colored_label(crate::material::warning(), error);
            } else if let Some(report) = report_snapshot.as_ref() {
                ui.label(format!(
                    "{} {} · Android {} · {}×{} · 发现 {} 个开关控件。",
                    report.brand,
                    report.model,
                    report.android_release,
                    report.screen_width,
                    report.screen_height,
                    report.toggles.len()
                ));
                egui::ScrollArea::vertical()
                    .id_source("android_exploration_toggle_states")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        for toggle in &report.toggles {
                            ui.small(format!(
                                "{} · {} · {}",
                                toggle.target_id,
                                if toggle.checked {
                                    "已开启"
                                } else {
                                    "已关闭"
                                },
                                if toggle.enabled {
                                    "可操作"
                                } else {
                                    "不可操作"
                                }
                            ));
                        }
                    });
            } else if !self.diagnostics_busy {
                ui.label("等待读取当前页面。探路结果为瞬时快照，不能直接作为可执行配方。");
            }
            if let Some(report) = report_snapshot.as_ref() {
                ui.separator();
                self.show_adaptation_draft_editor(ui, report, host_busy);
            }
        });
        ui.add_space(12.0);
        self.show_adaptation_tsv_summary(ui);
        ui.add_space(12.0);
        self.show_saved_adaptation_drafts(ui);
    }

    fn show_adaptation_tsv_summary(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.strong("上游探路 TSV 本机摘要");
            ui.small("仅统计人工勾选、保护项、未选中疑似广告和占位行数量；不生成或执行配方。");
            ui.small("文件仅在内存中解析；原始包名、页面、开关标题和路径不会显示、保存、写入日志或上传。");
            if ui.button("选择 TSV 文件并统计").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Android 探路 TSV", &["tsv"])
                    .pick_file()
                {
                    self.adaptation_tsv_summary = None;
                    self.adaptation_tsv_error = match read_android_adaptation_tsv_summary(&path) {
                        Ok(summary) => {
                            self.adaptation_tsv_summary = Some(summary);
                            None
                        }
                        Err(error) => Some(error),
                    };
                }
            }
            if let Some(error) = &self.adaptation_tsv_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if let Some(summary) = self.adaptation_tsv_summary {
                ui.label(format!(
                    "数据行 {} · 候选开关 {} · 探路失败占位行 {}",
                    summary.data_rows,
                    summary.candidate_switches,
                    summary.ignored_placeholder_rows
                ));
                ui.label(format!(
                    "人工选择：{} 个常规项 · {} 个保护项已跳过 · {} 个语义不明确项",
                    summary.selected_action_switches,
                    summary.selected_protection_switches,
                    summary.selected_unsupported_switches
                ));
                ui.label(format!(
                    "未选中疑似广告 {} · 当前开启疑似广告 {} · 重复选择 {}",
                    summary.unselected_suspected_ad_switches,
                    summary.currently_open_suspected_ad_switches,
                    summary.duplicate_selected_switch_rows
                ));
            }
        });
    }

    fn show_adaptation_draft_editor(
        &mut self,
        ui: &mut egui::Ui,
        report: &AndroidExplorationReport,
        host_busy: bool,
    ) {
        ui.strong("人工机型配方草稿");
        ui.small("逐项填写页面和开关信息。设备页面文字不会被自动猜测；草稿始终不可执行。");
        let controls_enabled = !self.is_busy() && !host_busy;
        let mut editor_changed = false;
        egui::ScrollArea::vertical()
            .id_source("android_adaptation_draft_editor")
            .max_height(280.0)
            .show(ui, |ui| {
                for toggle in &report.toggles {
                    let label = format!(
                        "{} · 当前{} · {}",
                        toggle.target_id,
                        if toggle.checked { "开启" } else { "关闭" },
                        if toggle.enabled {
                            "可操作"
                        } else {
                            "不可操作"
                        }
                    );
                    let editor = self
                        .draft_editors
                        .entry(toggle.target_id.clone())
                        .or_default();
                    egui::CollapsingHeader::new(label)
                        .id_source(("android_adaptation_draft_toggle", &toggle.target_id))
                        .show(ui, |ui| {
                            ui.add_enabled_ui(toggle.enabled && controls_enabled, |ui| {
                                editor_changed |= ui
                                    .checkbox(&mut editor.selected, "把这一项加入草稿")
                                    .changed();
                            });
                            if !toggle.enabled {
                                ui.small("当前快照显示此开关不可操作，无法加入草稿。");
                            }
                            if !editor.selected {
                                return;
                            }
                            ui.label("页面标签（每行一个，按顺序填写）：");
                            editor_changed |= ui
                                .add(
                                    egui::TextEdit::multiline(&mut editor.page_labels)
                                        .desired_rows(2)
                                        .desired_width(f32::INFINITY)
                                        .hint_text("例如：设置、隐私、个性化广告"),
                                )
                                .changed();
                            ui.label("开关目标标签（人工填写）：");
                            editor_changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut editor.target_text)
                                        .desired_width(f32::INFINITY)
                                        .hint_text("例如：个性化广告"),
                                )
                                .changed();
                            ui.horizontal(|ui| {
                                ui.label("目标状态：");
                                editor_changed |= ui
                                    .radio_value(&mut editor.desired_enabled, Some(true), "开启")
                                    .changed();
                                editor_changed |= ui
                                    .radio_value(&mut editor.desired_enabled, Some(false), "关闭")
                                    .changed();
                            });
                            ui.label("保护词（每行一个，必填）：");
                            editor_changed |= ui
                                .add(
                                    egui::TextEdit::multiline(&mut editor.protected_terms)
                                        .desired_rows(2)
                                        .desired_width(f32::INFINITY)
                                        .hint_text("填写应阻止该操作的系统/安全相关词"),
                                )
                                .changed();
                            ui.label("变更说明：");
                            editor_changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut editor.explanation)
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                            ui.label("执行前确认短语：");
                            editor_changed |= ui
                                .add(
                                    egui::TextEdit::singleline(&mut editor.confirmation_text)
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                        });
                }
            });
        if editor_changed {
            self.draft_preview = None;
            self.draft_diagnostics.clear();
            self.draft_error = None;
        }

        let mut generate_clicked = false;
        let can_generate =
            !self.is_busy() && !host_busy && self.draft_editors.values().any(|item| item.selected);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_generate, egui::Button::new("生成并自检草稿"))
                .clicked()
            {
                generate_clicked = true;
            }
        });
        if generate_clicked {
            self.generate_adaptation_draft(report);
        }
        if let Some(error) = &self.draft_error {
            ui.colored_label(crate::material::warning(), error);
        }
        for diagnostic in &self.draft_diagnostics {
            let color = match diagnostic.severity {
                AndroidRecipeDiagnosticSeverity::Warning => crate::material::warning(),
                AndroidRecipeDiagnosticSeverity::Error => crate::material::error(),
            };
            ui.colored_label(color, &diagnostic.message);
        }
        if let Some(draft) = self.draft_preview.clone() {
            let already_saved = self
                .saved_drafts
                .iter()
                .any(|saved| saved.draft_id == draft.draft_id);
            ui.label(format!(
                "草稿 {} · {} · {} 项 · executable=false",
                draft.draft_id,
                draft
                    .models
                    .first()
                    .map(String::as_str)
                    .unwrap_or("未知型号"),
                draft.steps.len()
            ));
            if already_saved {
                ui.small("此探路快照的草稿 ID 已保存；请重新探路后再保存新的草稿版本。");
            }
            let can_save = !self.is_busy()
                && !host_busy
                && self.device_ready()
                && !already_saved
                && !self
                    .draft_diagnostics
                    .iter()
                    .any(|item| item.severity == AndroidRecipeDiagnosticSeverity::Error);
            if ui
                .add_enabled(can_save, egui::Button::new("保存不可执行草稿"))
                .clicked()
            {
                if let Some(device) = self
                    .selected_device
                    .and_then(|index| self.devices.get(index))
                {
                    self.start_save_adaptation_draft(report.clone(), draft, device.serial.clone());
                }
            }
        }
    }

    fn generate_adaptation_draft(&mut self, report: &AndroidExplorationReport) {
        self.draft_error = None;
        self.draft_preview = None;
        self.draft_diagnostics.clear();
        let selections = report
            .toggles
            .iter()
            .filter_map(|toggle| {
                let editor = self.draft_editors.get(&toggle.target_id)?;
                editor.selected.then(|| {
                    Ok(AndroidToggleSelection {
                        target_id: toggle.target_id.clone(),
                        page_labels: draft_lines(&editor.page_labels),
                        target_text: editor.target_text.trim().to_owned(),
                        desired_enabled: editor
                            .desired_enabled
                            .ok_or_else(|| "请为每个所选开关明确选择目标状态。".to_owned())?,
                        protected_terms: draft_lines(&editor.protected_terms),
                        explanation: editor.explanation.trim().to_owned(),
                        confirmation_text: editor.confirmation_text.trim().to_owned(),
                    })
                })
            })
            .collect::<Result<Vec<_>, String>>();
        let draft = selections
            .and_then(|selections| generate_android_recipe_draft(report, &selections))
            .map_err(|error| error.to_owned());
        match draft {
            Ok(draft) => {
                let diagnostics = validate_android_recipe_draft(report, &draft);
                if diagnostics
                    .iter()
                    .any(|item| item.severity == AndroidRecipeDiagnosticSeverity::Error)
                {
                    self.draft_error = Some("草稿自检未通过；请修正错误后重新生成。".to_owned());
                } else {
                    self.draft_preview = Some(draft);
                }
                self.draft_diagnostics = diagnostics;
            }
            Err(error) => self.draft_error = Some(error),
        }
    }

    fn show_saved_adaptation_drafts(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.strong("本机保存的机型草稿");
                if ui
                    .add_enabled(!self.is_busy(), egui::Button::new("刷新列表"))
                    .clicked()
                {
                    self.start_list_adaptation_drafts();
                }
            });
            if let Some(error) = &self.draft_store_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if !self.draft_store_loaded && !self.draft_store_busy {
                ui.label("点击刷新列表查看当前 Windows 用户保存的不可执行草稿。");
            } else if self.saved_drafts.is_empty() && self.draft_store_loaded {
                ui.label("没有已保存的机型草稿。");
            }
            for summary in self.saved_drafts.clone() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} {} · {} 项 · {}",
                        summary.brand_family, summary.model, summary.step_count, summary.draft_id
                    ));
                    if ui
                        .add_enabled(!self.is_busy(), egui::Button::new("查看"))
                        .clicked()
                    {
                        self.start_inspect_adaptation_draft(summary.draft_id);
                    }
                });
            }
            if let Some(error) = &self.opened_saved_draft_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if let Some(envelope) = &self.opened_saved_draft {
                ui.separator();
                ui.label(format!(
                    "已查看草稿 {} · {} · {} 项；仅供人工审查，不会执行。",
                    envelope.draft.draft_id,
                    envelope.report.model,
                    envelope.draft.steps.len()
                ));
                for step in &envelope.draft.steps {
                    ui.small(format!("{} · {}", step.step_id, step.label));
                }
            }
        });
    }

    fn start_list_adaptation_drafts(&mut self) {
        if self.is_busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.draft_store_busy = true;
        self.draft_store_error = None;
        let task_handle = self.task_handle.clone();
        thread::spawn(move || {
            let mut task = task_handle.begin(
                "读取 Android 机型草稿列表",
                "系统维护",
                TaskOrigin::User,
                false,
            );
            task.progress(
                "扫描本机草稿",
                None,
                None,
                "仅读取 AntiDefender 用户数据目录中的草稿摘要。",
            );
            let result = WindowsAndroidAdaptationDraftStore
                .list()
                .map_err(|error| error.to_string());
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::AdaptationDraftList(result));
            task.finish(
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 机型草稿列表读取结束。",
            );
        });
    }

    fn start_inspect_adaptation_draft(&mut self, draft_id: String) {
        if self.is_busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.draft_store_busy = true;
        self.opened_saved_draft = None;
        self.opened_saved_draft_error = None;
        let task_handle = self.task_handle.clone();
        thread::spawn(move || {
            let mut task =
                task_handle.begin("查看 Android 机型草稿", "系统维护", TaskOrigin::User, false);
            task.progress(
                "验证并读取草稿",
                None,
                None,
                "重新校验草稿、来源报告和不可执行状态。",
            );
            let result = WindowsAndroidAdaptationDraftStore
                .inspect(&draft_id)
                .map_err(|error| error.to_string());
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::AdaptationDraftLoaded(result));
            task.finish(
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 机型草稿读取结束；未执行任何设备操作。",
            );
        });
    }

    fn start_save_adaptation_draft(
        &mut self,
        report: AndroidExplorationReport,
        draft: AndroidRecipeDraft,
        device_serial: String,
    ) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.draft_store_busy = true;
        self.draft_store_error = None;
        let task_handle = self.task_handle.clone();
        thread::spawn(move || {
            let mut task =
                task_handle.begin("保存 Android 机型草稿", "系统维护", TaskOrigin::User, false);
            task.progress(
                "再次自检并保存草稿",
                None,
                None,
                "只保存用户录入的非执行草稿，不修改手机。",
            );
            let result = WindowsAndroidAdaptationDraftStore
                .create(report, draft)
                .map_err(|error| error.to_string());
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::AdaptationDraftSaved {
                device_serial,
                result,
            });
            task.finish(
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 机型草稿保存结束；草稿仍不可执行。",
            );
        });
    }

    fn show_usb_section(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading("Android USB 驱动");
                ui.label(format!("{} 个候选设备", self.usb_devices.len()));
            });
            if let Some(error) = &self.usb_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if self.usb_devices.is_empty() {
                ui.label("未发现需处理的 Android USB 接口。");
                return;
            }
            ui.add_enabled_ui(!self.is_busy() && !host_busy, |ui| {
                for (index, device) in self.usb_devices.iter().enumerate() {
                    let selected = self.selected_usb_device == Some(index);
                    let label = format!(
                        "{} · {} · {}{}",
                        device.vendor_name,
                        device.friendly_name,
                        device.health.label(),
                        if device.adb_interface_present {
                            " · ADB 接口已就绪"
                        } else {
                            " · 缺少 ADB 接口"
                        }
                    );
                    if ui.selectable_label(selected, label).clicked() {
                        self.selected_usb_device = Some(index);
                        self.install_driver_confirmed = false;
                        self.inf_path.clear();
                    }
                }
            });
            let Some(device) = self
                .selected_usb_device
                .and_then(|index| self.usb_devices.get(index))
                .cloned()
            else {
                return;
            };
            if device.vendor_id.eq_ignore_ascii_case("18D1")
                && device.installation_supported
                && ui
                    .add_enabled(
                        !self.is_busy() && !host_busy,
                        egui::Button::new("下载并预检 Google 官方驱动"),
                    )
                    .on_hover_text("仅从清单固定的 Google HTTPS 地址下载；校验包结构、设备硬件 ID 与 Google CAT 签名，不安装驱动。")
                    .clicked()
            {
                self.install_driver_confirmed = false;
                self.inf_path.clear();
                self.start_google_driver_download(device.clone());
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("驱动包 INF：");
                if ui
                    .add(egui::TextEdit::singleline(&mut self.inf_path).desired_width(360.0))
                    .changed()
                {
                    self.install_driver_confirmed = false;
                }
                if ui.button("选择 INF").clicked() {
                    let folder = self
                        .downloads_root
                        .join("android-drivers")
                        .join(device.vendor_id.to_ascii_uppercase());
                    if let Some(path) = rfd::FileDialog::new().set_directory(folder).pick_file() {
                        self.inf_path = path.to_string_lossy().into_owned();
                        self.install_driver_confirmed = false;
                    }
                }
                if ui.link("厂商官方驱动页面").clicked() {
                    let _ = webbrowser::open(&device.driver_page_url);
                }
            });
            ui.label(&device.installation_note);
            ui.small(android_usb_connection_hint(&device));
            ui.checkbox(
                &mut self.install_driver_confirmed,
                "我确认安装已核实签名的官方驱动。PnPUtil 可能同时更新其他兼容设备。",
            );
            let install_allowed = device.installation_supported
                && self.install_driver_confirmed
                && Path::new(self.inf_path.trim()).is_absolute()
                && !self.is_busy()
                && !host_busy;
            if ui
                .add_enabled(install_allowed, egui::Button::new("安装已验证的驱动"))
                .clicked()
            {
                let inf_path = PathBuf::from(self.inf_path.trim());
                self.install_driver_confirmed = false;
                self.start_driver_install(device, inf_path);
            }
        });
    }

    fn show_cleanup_components(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading("广告与快应用组件");
                let device_ready = self.device_ready();
                if ui
                    .add_enabled(
                        device_ready && !self.is_busy() && !host_busy,
                        egui::Button::new("检查手机组件状态"),
                    )
                    .clicked()
                {
                    self.start_component_scan();
                }
            });
            let hap_handler_status = self
                .quick_app_handler_recognition
                .map(AndroidQuickAppHandlerRecognition::label)
                .unwrap_or(if self.components_busy {
                    "正在检查"
                } else {
                    "尚未检查"
                });
            ui.label(format!("hap:// 快应用链接入口：{hap_handler_status}"));
            ui.small("仅识别固定快应用清单中的处理器；不表示广告已被阻止或链接已打开。");
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.device_ready()
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("读取快应用使用次数"),
                    )
                    .clicked()
                {
                    self.start_quick_app_usage_read();
                }
                if self.quick_app_usage_busy {
                    ui.spinner();
                    ui.small("正在读取；原始系统输出不会展示或保存。 ");
                }
            });
            ui.small("查询固定快应用清单的 ACTIVITY_RESUMED 事件；无匹配时显示未知。结果仅暂存于本页内存，切换设备或离开本页后清除。");
            if let Some(error) = &self.quick_app_usage_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if let Some(report) = &self.quick_app_usage_report {
                ui.group(|ui| {
                    ui.strong("本次使用统计");
                    for item in &report.items {
                        let display_name = self
                            .components
                            .iter()
                            .find(|component| {
                                component.package_name.as_str() == item.package_name.as_str()
                            })
                            .map(|component| component.display_name.as_str())
                            .unwrap_or(item.package_name.as_str());
                        match item.activity_resumed_count {
                            Some(count) => ui.label(format!(
                                "{display_name}：系统记录到 {count} 次 ACTIVITY_RESUMED 事件"
                            )),
                            None => ui.label(format!(
                                "{display_name}：未知（没有匹配的使用事件）"
                            )),
                        };
                    }
                    if !report.has_observed_events() {
                        ui.small("本次没有匹配到任何目标事件；未将其解释为 0 次使用。");
                    }
                });
            }
            if let Some(error) = &self.components_error {
                ui.colored_label(crate::material::warning(), error);
            }
            if self.components.is_empty()
                && self.components_error.is_none()
                && !self.components_scanned
            {
                ui.label("点击检查后，仅显示固定策略清单中且当前已安装的组件；此检查只读。");
            } else if self.components.is_empty() && self.components_scanned {
                ui.label("此设备上未发现固定清单中的已安装组件。");
            }
            let eligible_count = self
                .components
                .iter()
                .filter(|component| {
                    component.suspension_supported
                        && component.state == AndroidObservedState::Enabled
                })
                .count();
            ui.horizontal(|ui| {
                ui.label(format!("可操作的已启用组件：{eligible_count}"));
                if ui
                    .add_enabled(
                        eligible_count > 0 && !self.is_busy() && !host_busy,
                        egui::Button::new("全选可操作项"),
                    )
                    .clicked()
                {
                    self.selected_components = self
                        .components
                        .iter()
                        .filter(|component| {
                            component.suspension_supported
                                && component.state == AndroidObservedState::Enabled
                        })
                        .map(|component| component.package_name.clone())
                        .collect();
                }
                if ui
                    .add_enabled(
                        !self.selected_components.is_empty() && !self.is_busy(),
                        egui::Button::new("清除选择"),
                    )
                    .clicked()
                {
                    self.selected_components.clear();
                }
            });
            for component in self.components.clone() {
                ui.horizontal_wrapped(|ui| {
                    let can_select = component.suspension_supported
                        && component.state == AndroidObservedState::Enabled;
                    let mut selected = self.selected_components.contains(&component.package_name);
                    if ui
                        .add_enabled(
                            can_select && !self.is_busy() && !host_busy,
                            egui::Checkbox::new(&mut selected, ""),
                        )
                        .changed()
                    {
                        if selected {
                            self.selected_components
                                .insert(component.package_name.clone());
                        } else {
                            self.selected_components.remove(&component.package_name);
                        }
                    }
                    ui.strong(&component.display_name);
                    ui.label(format!(
                        "{} · {}",
                        component.kind.label(),
                        component.state.label()
                    ));
                    ui.small(format!(
                        "{} · {}",
                        component.brand_family, component.package_name
                    ));
                    if let Some(running) = component.running {
                        ui.label(if running { "运行中" } else { "未运行" });
                    }
                    if !component.suspension_supported {
                        ui.colored_label(
                            crate::material::warning(),
                            component
                                .protected_reason
                                .as_deref()
                                .unwrap_or("上游未实测；当前仅允许查看。"),
                        );
                    }
                });
            }
            for (package_name, reason) in &self.cleanup_failures {
                ui.colored_label(
                    crate::material::error(),
                    format!("{package_name}：{reason}"),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.selected_components.is_empty()
                            && !self.is_busy()
                            && !host_busy
                            && self.device_ready(),
                        egui::Button::new("预览挂起方案"),
                    )
                    .clicked()
                {
                    self.start_suspend_preview();
                }
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy && self.device_ready(),
                        egui::Button::new("备份当前组件状态"),
                    )
                    .clicked()
                {
                    self.start_manual_backup();
                }
            });
            self.show_cleanup_plan(ui, host_busy);
        });
    }

    fn show_cleanup_plan(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let Some(plan) = self.pending_cleanup_plan.clone() else {
            return;
        };
        ui.separator();
        ui.strong(if plan.unbound_legacy_source {
            "旧版恢复预览"
        } else if plan.source_backup_id.is_some() {
            "恢复预览"
        } else {
            "挂起预览"
        });
        if plan.unbound_legacy_source {
            ui.label("来源：用户选择的旧版 suspended.txt（文件不含设备绑定；原文件保持不变）。");
        }
        if let Some(backup_id) = &plan.source_backup_id {
            ui.label(format!("来源备份：{backup_id}"));
        }
        for warning in &plan.warnings {
            ui.colored_label(crate::material::warning(), warning);
        }
        if plan.changes.is_empty() {
            ui.label("没有可执行变更。未对手机进行修改。");
        } else {
            ui.label(format!("将变更 {} 个已核验组件：", plan.changes.len()));
            for change in &plan.changes {
                ui.label(format!(
                    "{}（{}）→ {}",
                    change.display_name,
                    change.expected_state.label(),
                    if change.desired_suspended {
                        "挂起"
                    } else {
                        "恢复为未挂起"
                    }
                ));
                if let Some(network_access) = &change.network_access {
                    ui.small(if network_access.desired_enabled {
                        "同时恢复原联网允许状态"
                    } else {
                        "同时限制联网（MSA）"
                    });
                }
            }
        }
        if !plan.skipped.is_empty() {
            ui.label(format!("已跳过 {} 项，原因如下：", plan.skipped.len()));
            egui::ScrollArea::vertical()
                .id_source("android_cleanup_skipped_reasons")
                .max_height(120.0)
                .show_rows(ui, 20.0, plan.skipped.len(), |ui, rows| {
                    for index in rows {
                        let item = &plan.skipped[index];
                        let display_name = item
                            .display_name
                            .as_deref()
                            .or(item.package_name.as_deref())
                            .or_else(|| item.record_kind.map(|kind| kind.label()))
                            .unwrap_or("其他备份状态");
                        let package_suffix = item
                            .package_name
                            .as_deref()
                            .filter(|package| *package != display_name)
                            .map(|package| format!(" · {package}"))
                            .unwrap_or_default();
                        ui.label(format!(
                            "{display_name}{package_suffix}：{}",
                            item.reason.label()
                        ));
                    }
                });
        }
        if !plan.changes.is_empty() {
            ui.checkbox(
                &mut self.cleanup_confirmed,
                if plan.unbound_legacy_source {
                    "我确认此 suspended.txt 属于当前连接的手机；已核对变更，并确认先备份后恢复（MSA 联网设置保持不变）。"
                } else {
                    "我已核对上述手机组件变更，并确认先创建可恢复备份后执行。"
                },
            );
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !plan.changes.is_empty()
                        && self.cleanup_confirmed
                        && self.device_ready()
                        && !self.is_busy()
                        && !host_busy,
                    egui::Button::new("确认、备份并执行"),
                )
                .clicked()
            {
                self.start_apply_cleanup();
            }
            if ui
                .add_enabled(!self.cleanup_action_busy, egui::Button::new("取消预览"))
                .clicked()
            {
                self.pending_cleanup_plan = None;
                self.cleanup_confirmed = false;
            }
        });
    }

    fn show_backup_section(&mut self, ui: &mut egui::Ui, host_busy: bool, device_ready: bool) {
        let context = ui.ctx().clone();
        ui.group(|ui| {
            ui.heading("本机备份");
            let previous_backup = self.selected_restore_backup.clone();
            if let Some(error) = &self.backup_error {
                ui.colored_label(crate::material::warning(), error);
            } else if self.backups.is_empty() {
                ui.label("尚无 Android 设备状态备份。" );
            } else {
                egui::ComboBox::from_id_source("android_backup_restore_select")
                    .selected_text(
                        self.selected_restore_backup
                            .as_deref()
                            .and_then(|id| self.backups.iter().find(|backup| backup.backup_id == id))
                            .map(|backup| {
                                format!(
                                    "{} · Android {} · {} 项 · {}",
                                    backup.model,
                                    backup.android_release,
                                    backup.entry_count,
                                    format_backup_time(backup.created_at_unix_ms)
                                )
                            })
                            .unwrap_or_else(|| "选择要预览的备份".to_owned()),
                    )
                    .show_ui(ui, |ui| {
                        for backup in self.backups.iter().take(50) {
                            ui.selectable_value(
                                &mut self.selected_restore_backup,
                                Some(backup.backup_id.clone()),
                                format!(
                                    "{} · Android {} · {} 项 · {}",
                                    backup.model,
                                    backup.android_release,
                                    backup.entry_count,
                                    format_backup_time(backup.created_at_unix_ms)
                                ),
                            );
                        }
                    });
            }
            if self.selected_restore_backup != previous_backup {
                self.backup_inspection = None;
                self.pending_cleanup_plan = None;
                self.cleanup_confirmed = false;
                self.pending_quick_app_plan = None;
                self.pending_quick_app_legacy_source = None;
                self.quick_app_confirmed = false;
                self.clear_stay_awake_restore_state();
                self.pending_notification_plan = None;
                self.pending_notification_restore_backup_id = None;
                self.pending_notification_enable = false;
                self.notification_apply_confirmed = false;
            }
            let selected_backup = self
                .selected_restore_backup
                .as_deref()
                .filter(|backup_id| {
                    self.backups
                        .iter()
                        .any(|backup| backup.backup_id.as_str() == *backup_id)
                })
                .map(str::to_owned);
            let actions_enabled = selected_backup.is_some() && !self.is_busy() && !host_busy;
            let mut open_backup_directory_clicked = false;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy,
                        egui::Button::new("打开备份文件夹"),
                    )
                    .clicked()
                {
                    open_backup_directory_clicked = true;
                }
                if ui
                    .add_enabled(actions_enabled, egui::Button::new("检查清单"))
                    .clicked()
                {
                    if let Some(backup_id) = selected_backup.as_ref() {
                        self.start_backup_inspection(backup_id.clone());
                    }
                }
                if ui
                    .add_enabled(actions_enabled, egui::Button::new("导出 JSON"))
                    .clicked()
                {
                    if let Some(backup_id) = selected_backup.as_ref() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("Android设备状态备份.json")
                            .add_filter("JSON 文件", &["json"])
                            .save_file()
                        {
                            self.start_backup_export(backup_id.clone(), path);
                        }
                    }
                }
                if ui
                    .add_enabled(actions_enabled, egui::Button::new("永久删除备份"))
                    .clicked()
                {
                    self.pending_delete_backup = selected_backup.clone();
                }
                if ui
                    .add_enabled(
                        selected_backup.is_some()
                            && device_ready
                            && !self.is_busy()
                            && !host_busy,
                        egui::Button::new("预览恢复"),
                    )
                    .clicked()
                {
                    self.start_restore_preview();
                }
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy,
                        egui::Button::new("盘点旧版备份"),
                    )
                    .clicked()
                {
                    self.start_legacy_backup_discovery();
                }
                if self.legacy_backup_discovery_busy {
                    ui.spinner();
                    ui.label("正在只读检查本机旧版备份目录…");
                }
            });
            if ui
                .add_enabled(
                    device_ready && !self.is_busy() && !host_busy,
                    egui::Button::new("选择旧版 suspended.txt 并预览恢复"),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("旧版组件挂起备份", &["txt"])
                    .pick_file()
                {
                    self.start_legacy_suspended_restore_preview(path);
                }
            }
            ui.small("只接受当前用户旧版 Android 备份目录下的 suspended.txt；需在预览后明确确认文件属于当前手机。未知组件与 MSA 项会跳过。" );
            if self.backup_inspection_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("正在校验本机备份清单…");
                });
            }
            if let Some((inspection_id, result)) = &self.backup_inspection {
                if selected_backup.as_deref() == Some(inspection_id.as_str()) {
                    ui.separator();
                    match result {
                        Ok(summary) => {
                            ui.strong("本机备份清单校验通过");
                            ui.label(format!(
                                "{} · Android {} · {} 项记录",
                                summary.model,
                                summary.android_release,
                                summary.entry_count
                            ));
                            ui.label(format!(
                                "界面开关 {} · 通知渠道 {} · 组件挂起 {} · 联网策略 {} · 快应用服务 {} · 全局设置 {}",
                                summary.entry_counts[0],
                                summary.entry_counts[1],
                                summary.entry_counts[2],
                                summary.entry_counts[3],
                                summary.entry_counts[4],
                                summary.entry_counts[5]
                            ));
                            ui.small("设备绑定未核对；这些类型计数不代表当前可恢复。恢复前仍会重新检查设备绑定和目标状态。未显示或记录具体包名、渠道、目标值或备份路径。");
                        }
                        Err(error) => {
                            ui.colored_label(crate::material::warning(), error);
                        }
                    }
                }
            }
            if let Some(result) = &self.legacy_backup_discovery {
                match result {
                    Ok(discovery) => {
                        if !discovery.legacy_root_present {
                            ui.label("未发现旧版 AndroidAdCleaner 备份目录。");
                        } else if discovery.scan_limited {
                            ui.colored_label(
                                crate::material::warning(),
                                "扫描达到数量上限或发现目录变化；以下计数可能不完整。",
                            );
                        } else {
                            ui.label("旧版备份目录只读盘点完成。");
                        }
                        ui.label(format!(
                            "识别到 {} 个候选目录、{} 个已知普通文件。",
                            discovery.recognized_backup_directories,
                            discovery.recognized_regular_files
                        ));
                        ui.small("只按目录名、文件名和类型计数；未读取内容、未核验设备绑定，不能直接用于恢复。旧文件不会被导入、移动或删除。");
                    }
                    Err(error) => {
                        ui.colored_label(crate::material::warning(), error);
                    }
                }
            }
            if open_backup_directory_clicked {
                self.backup_folder_error = self
                    .backup_store
                    .open_backup_directory()
                    .err()
                    .map(|error| error.to_string());
            }
            if let Some(error) = &self.backup_folder_error {
                ui.colored_label(
                    crate::material::warning(),
                    format!("打开 Android 备份文件夹失败：{error}"),
                );
            }
            ui.colored_label(
                crate::material::warning(),
                "导出的 JSON 含设备型号、系统版本、应用包名和设置/组件状态，以及不可逆设备标识摘要；不含明文序列号。请谨慎保存与分享。",
            );
            ui.small("永久删除会移除本机备份记录，无法从 AntiDefender 恢复；包含未知文件或重解析点的目录会拒绝删除。" );
            ui.small("备份目录：当前用户 AntiDefender 数据目录下的 Android/backups。设备序列号不会写入备份清单。" );
        });

        if let Some(backup_id) = self.pending_delete_backup.clone() {
            let backup_description = self
                .backups
                .iter()
                .find(|backup| backup.backup_id == backup_id)
                .map(|backup| {
                    format!(
                        "{} · Android {} · {} 项 · {}",
                        backup.model,
                        backup.android_release,
                        backup.entry_count,
                        format_backup_time(backup.created_at_unix_ms)
                    )
                })
                .unwrap_or_else(|| "该备份已不在当前有效备份列表中。".to_owned());
            let mut open = true;
            let mut confirmed = false;
            let mut cancelled = false;
            egui::Window::new("确认永久删除 Android 备份")
                .id(egui::Id::new("android_backup_delete_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(&context, |ui| {
                    ui.colored_label(
                        crate::material::warning(),
                        "此操作不可恢复，将永久删除本机备份 JSON。不会连接或修改手机。",
                    );
                    ui.label(backup_description);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.is_busy()
                                    && !host_busy
                                    && self
                                        .backups
                                        .iter()
                                        .any(|backup| backup.backup_id.as_str() == backup_id),
                                egui::Button::new("确认永久删除"),
                            )
                            .clicked()
                        {
                            confirmed = true;
                        }
                        if ui.button("取消").clicked() {
                            cancelled = true;
                        }
                    });
                });
            if confirmed {
                self.pending_delete_backup = None;
                self.start_backup_delete(backup_id);
            } else if cancelled || !open {
                self.pending_delete_backup = None;
            }
        }
    }

    fn start_backup_inspection(&mut self, backup_id: String) {
        if self.is_busy()
            || !self
                .backups
                .iter()
                .any(|backup| backup.backup_id.as_str() == backup_id.as_str())
        {
            return;
        }
        let provider = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.backup_inspection_busy = true;
        self.backup_inspection = None;
        self.operation_message = None;
        thread::spawn(move || {
            let mut task = task_handle.begin(
                "只读检查 Android 本机备份",
                "数据迁移",
                TaskOrigin::User,
                false,
            );
            task.progress(
                "校验本机备份清单",
                None,
                None,
                "仅读取已选备份的本机清单，不连接手机或显示具体记录值。",
            );
            let result = provider
                .inspect(&backup_id)
                .map(summarize_android_backup_manifest)
                .map_err(|_| {
                    "无法安全读取所选 Android 备份清单；未连接手机或显示本地路径。".to_owned()
                });
            let status = if result.is_ok() {
                OperationStatus::Success
            } else {
                OperationStatus::Failure
            };
            task.finish(status, "Android 本机备份清单检查结束。");
            let _ = sender.send(WorkerMessage::BackupInspected { backup_id, result });
        });
    }

    fn start_legacy_backup_discovery(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.legacy_backup_discovery_busy = true;
        self.legacy_backup_discovery = None;
        self.operation_message = None;
        thread::spawn(move || {
            let mut task = task_handle.begin(
                "只读盘点旧版 Android 备份",
                "数据迁移",
                TaskOrigin::User,
                false,
            );
            task.progress(
                "枚举本机旧版备份",
                None,
                None,
                "仅检查固定本机目录中的目录名、已知文件名和文件类型；不连接手机或打开备份内容。",
            );
            let result = provider
                .discover_legacy_backups(&CancellationToken::default())
                .map_err(|_| {
                    "无法安全检查旧版 Android 备份；未读取备份内容或修改文件。".to_owned()
                });
            let status = match &result {
                Ok(discovery) if discovery.scan_limited => OperationStatus::Partial,
                Ok(_) => OperationStatus::Success,
                Err(_) => OperationStatus::Failure,
            };
            task.finish(status, "旧版 Android 本机备份只读盘点结束。");
            let _ = sender.send(WorkerMessage::LegacyBackupDiscovery(result));
        });
    }

    fn start_backup_export(&mut self, backup_id: String, destination: PathBuf) {
        if self.is_busy()
            || !self
                .backups
                .iter()
                .any(|backup| backup.backup_id.as_str() == backup_id.as_str())
        {
            return;
        }
        let store = self.backup_store;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.backup_management_busy = true;
        self.operation_message = None;
        thread::spawn(move || {
            let mut task = task_handle.begin(
                "导出 Android 设备状态备份",
                "数据迁移",
                TaskOrigin::User,
                false,
            );
            task.progress(
                "验证并写入 JSON",
                None,
                None,
                "验证本机有效备份、检查绝对目标路径并拒绝覆盖现有文件。",
            );
            let result = store
                .export_json(&backup_id, &destination)
                .map(|()| destination.clone())
                .map_err(|error| error.to_string());
            let success = result.is_ok();
            task.finish(
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 设备状态备份 JSON 导出结束。",
            );
            let _ = sender.send(WorkerMessage::BackupExported { backup_id, result });
        });
    }

    fn start_backup_delete(&mut self, backup_id: String) {
        if self.is_busy()
            || !self
                .backups
                .iter()
                .any(|backup| backup.backup_id.as_str() == backup_id.as_str())
        {
            return;
        }
        let store = self.backup_store;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.backup_management_busy = true;
        self.operation_message = None;
        thread::spawn(move || {
            let mut task = task_handle.begin(
                "永久删除 Android 本机备份",
                "数据迁移",
                TaskOrigin::User,
                false,
            );
            task.progress(
                "校验记录目录",
                None,
                None,
                "仅删除索引中的有效记录，且目录只能包含普通 manifest.json。",
            );
            let mut result = store.delete(&backup_id).map_err(|error| error.to_string());
            let backups = store.list().map_err(|error| error.to_string());
            if result.is_ok()
                && backups
                    .as_ref()
                    .is_ok_and(|items| items.iter().any(|item| item.backup_id == backup_id))
            {
                result = Err(
                    "本机备份目录已删除，但刷新列表时发现相同 ID 再次出现；请重新检查备份状态。"
                        .to_owned(),
                );
            }
            let status = match (&result, &backups) {
                (Ok(()), Ok(_)) => OperationStatus::Success,
                (Ok(()), Err(_)) => OperationStatus::Partial,
                (Err(_), _) => OperationStatus::Failure,
            };
            task.finish(status, "Android 本机备份删除及列表复核结束。");
            let _ = sender.send(WorkerMessage::BackupDeleted {
                backup_id,
                result,
                backups,
            });
        });
    }

    fn clear_notification_channel_filter(&mut self) {
        self.notification_search.clear();
        self.notification_search_matches.clear();
        self.notification_search_cache_query = None;
    }

    fn selected_notification_channels_state(&self) -> Option<bool> {
        let Some(scan) = &self.notification_channels else {
            return None;
        };
        if self.selected_notification_channels.is_empty()
            || self.selected_notification_channels.len() > 512
        {
            return None;
        }
        let mut selected_state = None;
        for (package_name, channel_id) in &self.selected_notification_channels {
            let index = scan
                .candidates
                .binary_search_by(|candidate| {
                    candidate
                        .package_name
                        .cmp(package_name)
                        .then_with(|| candidate.channel_id.cmp(channel_id))
                })
                .ok()?;
            let state = scan.candidates[index].enabled;
            if selected_state.is_some_and(|previous| previous != state) {
                return None;
            }
            selected_state = Some(state);
        }
        selected_state
    }

    fn clear_stay_awake_restore_state(&mut self) {
        self.pending_stay_awake_restore_plan = None;
        self.stay_awake_restore_confirmed = false;
        self.stay_awake_restore_plan_busy = false;
        self.stay_awake_restore_busy = false;
    }

    fn clear_finalize_state(&mut self) {
        self.clear_stay_awake_restore_state();
        self.pending_dev_off_plan = None;
        self.dev_off_confirmed = false;
        self.dev_off_plan_busy = false;
        self.dev_off_apply_busy = false;
        self.finalize_message = None;
    }

    fn device_ready(&self) -> bool {
        self.selected_device
            .and_then(|index| self.devices.get(index))
            .is_some_and(|device| {
                device.connection_state == app_core::android_device::AndroidConnectionState::Device
            })
    }

    fn start_stay_awake_restore_preview(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(backup_id) = self.selected_restore_backup.clone() else {
            return;
        };
        let adb = self.adb.clone();
        let provider = self.finalize_provider;
        let backups = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.stay_awake_restore_plan_busy = true;
        self.pending_stay_awake_restore_plan = None;
        self.stay_awake_restore_confirmed = false;
        self.finalize_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 插电常亮恢复预览");
            task.progress(
                "核对设备与来源备份",
                None,
                None,
                "读取同设备备份中的插电常亮值并复核当前设置；此预览不修改手机。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| {
                provider.plan_stay_awake_restore(&session, &backup_id, &backups, &cancellation)
            })
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::StayAwakeRestorePlan {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 插电常亮恢复预览结束；没有执行手机变更。",
            );
        });
    }

    fn start_stay_awake_restore(&mut self) {
        if self.is_busy() || !self.device_ready() || !self.stay_awake_restore_confirmed {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(plan) = self.pending_stay_awake_restore_plan.clone() else {
            return;
        };
        let adb = self.adb.clone();
        let provider = self.finalize_provider;
        let backups = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.stay_awake_restore_busy = true;
        self.finalize_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "仅恢复 Android 插电常亮");
            task.progress(
                "创建执行前备份并恢复插电常亮",
                None,
                None,
                "再次核对设备和预览值；完成前置备份、单项设置写入和读回验证，不发送 HOME。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| {
                provider.apply_stay_awake_restore(
                    &session,
                    &plan,
                    ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
                    &backups,
                    &cancellation,
                )
            })
            .map_err(|error| error.to_string());
            let status = if result.is_ok() {
                OperationStatus::Success
            } else {
                OperationStatus::Failure
            };
            let error_message = result.as_ref().err().map(ToString::to_string);
            let rollback_confirmed = error_message
                .as_deref()
                .is_some_and(|message| message.contains("已复原执行前状态"));
            let cancelled_before_write = error_message.as_deref().is_some_and(|message| {
                message.contains("Android 设备任务已取消。")
                    || message.contains("Android 收尾操作已取消；后续命令未执行。")
            });
            let summary = match &result {
                Ok(result) => format!(
                    "插电常亮已复读为 {}；未发送 HOME。执行前备份：{}。",
                    result.restored_stay_on,
                    result
                        .pre_restore_backup_id
                        .as_deref()
                        .unwrap_or("无需变更")
                ),
                Err(error) => format!("插电常亮恢复结束但未能确认全部步骤：{error}"),
            };
            let backup_list = backups.list().map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::StayAwakeRestored {
                device_serial,
                result,
                backups: backup_list,
            });
            if status == OperationStatus::Success {
                task.finish(status, summary);
            } else if cancellation.is_cancelled() && rollback_confirmed {
                task.finish(
                    OperationStatus::Cancelled,
                    "插电常亮恢复已取消；执行前值已复原并复读验证，备份已保留。未发送 HOME。",
                );
            } else if cancellation.is_cancelled() && cancelled_before_write {
                task.finish(
                    OperationStatus::Cancelled,
                    "插电常亮恢复已取消；设置写入尚未开始，未修改手机设置。",
                );
            } else {
                finish_cancellable_android_task(
                    task,
                    &cancellation,
                    Some("Android 插电常亮结果未能确认；执行前备份已保留。请重新读取当前值并检查手机；未发送 HOME。"),
                    status,
                    summary,
                );
            }
        });
    }

    fn start_dev_off_preview(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let provider = self.finalize_provider;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.dev_off_plan_busy = true;
        self.pending_dev_off_plan = None;
        self.dev_off_confirmed = false;
        self.finalize_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 开发者选项关闭预览");
            task.progress(
                "读取调试设置",
                None,
                None,
                "读取无线调试、开发者选项和 USB 调试当前值；不修改手机。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| provider.plan_dev_off(&session, &cancellation))
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::DeveloperShutdownPlan {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 开发者选项关闭预览生成结束；没有执行手机变更。",
            );
        });
    }

    fn start_apply_dev_off_plan(&mut self) {
        if self.is_busy() || !self.device_ready() || !self.dev_off_confirmed {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(plan) = self.pending_dev_off_plan.clone() else {
            return;
        };
        if !plan.has_changes() {
            return;
        }
        let adb = self.adb.clone();
        let provider = self.finalize_provider;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.dev_off_apply_busy = true;
        self.finalize_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "关闭 Android 开发者选项与调试");
            task.progress(
                "关闭无线调试与开发者选项",
                None,
                None,
                "USB 调试会最后关闭；连接中断时不会推断操作成功。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| {
                provider.apply_dev_off(&session, &plan, ANDROID_DEV_OFF_CONFIRMATION, &cancellation)
            })
            .map_err(|error| error.to_string());
            let status = match &result {
                Ok(result) if result.all_reported_settings_disabled() => OperationStatus::Success,
                Ok(_) => OperationStatus::Partial,
                Err(_) => OperationStatus::Failure,
            };
            let summary = match &result {
                Ok(result) => match result.usb_debugging_state {
                    AndroidUsbDebuggingShutdownState::AlreadyDisabledAtPreflight => {
                        "无线调试与开发者选项已关闭/此前已关闭；USB 调试此前已关闭。".to_owned()
                    }
                    AndroidUsbDebuggingShutdownState::SettingReadBackDisabledAfterWrite => {
                        "无线调试与开发者选项已关闭/此前已关闭；USB 调试已关闭并通过复读确认。"
                            .to_owned()
                    }
                    AndroidUsbDebuggingShutdownState::StillEnabled => {
                        "USB 调试仍启用，写后复读已确认；部分设置可能已关闭。".to_owned()
                    }
                    AndroidUsbDebuggingShutdownState::ConnectionUnavailableUnconfirmed => {
                        "结果无法确认，USB 调试可能仍启用；请在手机端检查。".to_owned()
                    }
                },
                Err(error) => format!("关闭流程未能确认全部步骤：{error}"),
            };
            let _ = sender.send(WorkerMessage::DeveloperShutdownApplied {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                Some("Android 调试关闭已取消；部分开关可能已修改，USB 调试可能仍启用。请在手机端检查并核对本机备份。"),
                status,
                summary,
            );
        });
    }

    fn start_suspend_preview(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let mut package_names = self.selected_components.iter().cloned().collect::<Vec<_>>();
        package_names.sort_unstable();
        if package_names.is_empty() {
            return;
        }
        let adb = self.adb.clone();
        let scanner = self.cleanup_scanner;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.cleanup_plan_busy = true;
        self.components_error = None;
        self.pending_cleanup_plan = None;
        self.cleanup_confirmed = false;
        self.cleanup_failures.clear();
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 挂起预览");
            task.progress(
                "复核组件状态",
                None,
                None,
                "重新检查设备和每个组件的当前状态。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| scanner.plan_suspend(&session, &package_names, &cancellation))
            .map_err(|error| error.to_string());
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::CleanupPlan {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 挂起预览生成结束；没有执行手机变更。",
            );
        });
    }

    fn start_restore_preview(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(backup_id) = self.selected_restore_backup.clone() else {
            return;
        };
        let adb = self.adb.clone();
        let scanner = self.cleanup_scanner;
        let provider = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.cleanup_plan_busy = true;
        self.components_error = None;
        self.pending_cleanup_plan = None;
        self.cleanup_confirmed = false;
        self.cleanup_failures.clear();
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 恢复预览");
            task.progress(
                "核对备份设备",
                None,
                None,
                "比较当前设备与备份，并生成逐项恢复差异。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| {
                scanner.plan_restore(&session, &backup_id, &provider, &cancellation)
            })
            .map_err(|error| error.to_string());
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::CleanupPlan {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 恢复预览生成结束；没有执行手机变更。",
            );
        });
    }

    fn start_legacy_suspended_restore_preview(&mut self, selected_path: PathBuf) {
        if self.is_busy() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let scanner = self.cleanup_scanner;
        let backup_store = self.backup_store;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.cleanup_plan_busy = true;
        self.components_error = None;
        self.pending_cleanup_plan = None;
        self.cleanup_confirmed = false;
        self.cleanup_failures.clear();
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "旧版 Android 组件恢复预览");
            task.progress(
                "校验旧备份并检查设备",
                None,
                None,
                "只读取用户明确选择的旧版挂起清单；没有写入手机。",
            );
            let device_serial = device.serial.clone();
            let result = backup_store
                .read_legacy_suspended_backup(&selected_path, &cancellation)
                .and_then(|source| {
                    AndroidDeviceSession::new_with_pause(
                        adb,
                        device.serial.clone(),
                        cancellation.clone(),
                        pause.clone(),
                    )
                    .and_then(|session| {
                        scanner.plan_restore_legacy(&session, &source, &cancellation)
                    })
                })
                .map_err(|error| redact_android_device_error(error.to_string(), &device_serial));
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::CleanupPlan {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "旧版 Android 恢复预览结束；没有执行手机变更。",
            );
        });
    }

    fn start_manual_backup(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let scanner = self.cleanup_scanner;
        let provider = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.backup_busy = true;
        self.operation_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "备份 Android 组件状态");
            task.progress(
                "读取当前状态",
                None,
                None,
                "记录已实测的组件挂起状态；系统支持时同时保存 Xiaomi MSA 的原联网策略。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| {
                let components = scanner.scan_components(&session, &cancellation)?;
                let entries = components
                    .into_iter()
                    .filter(|component| {
                        component.suspension_supported
                            && matches!(
                                component.state,
                                AndroidObservedState::Enabled | AndroidObservedState::Suspended
                            )
                    })
                    .map(|component| AndroidBackupEntry::PackageSuspension {
                        package_name: component.package_name,
                        suspended: component.state == AndroidObservedState::Suspended,
                    })
                    .collect::<Vec<_>>();
                provider
                    .create(&session, AndroidBackupRequest { entries }, &cancellation)
                    .map(|manifest| AndroidBackupSummary {
                        backup_id: manifest.backup_id,
                        model: manifest.model,
                        android_release: manifest.android_release,
                        created_at_unix_ms: manifest.created_at_unix_ms,
                        entry_count: manifest.entries.len(),
                    })
            })
            .map_err(|error| error.to_string());
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::BackupCreated {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 组件状态备份结束。",
            );
        });
    }

    fn start_apply_cleanup(&mut self) {
        if self.is_busy() || !self.cleanup_confirmed {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(plan) = self.pending_cleanup_plan.clone() else {
            return;
        };
        let adb = self.adb.clone();
        let scanner = self.cleanup_scanner;
        let provider = self.backup_provider.clone();
        let backup_store = self.backup_store;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.cleanup_action_busy = true;
        self.operation_message = None;
        self.cleanup_failures.clear();
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "执行 Android 组件变更");
            task.progress(
                "创建前置备份",
                None,
                None,
                "设备和当前状态复核后，先保存可恢复状态。",
            );
            let device_serial = device.serial.clone();
            let session = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            );
            let action = session
                .as_ref()
                .map_err(|error| error.to_string())
                .and_then(|session| {
                    scanner
                        .apply_plan(
                            session,
                            plan,
                            true,
                            &provider,
                            &cancellation,
                            |done, total| {
                                task.progress(
                                    "执行并复核 Android 组件",
                                    Some(done),
                                    Some(total),
                                    "逐项执行固定策略中的组件操作并复读目标状态。",
                                );
                            },
                        )
                        .map_err(|error| error.to_string())
                });
            let components = session.as_ref().ok().map(|session| {
                scanner
                    .scan_components(session, &CancellationToken::default())
                    .map_err(|error| error.to_string())
            });
            let backups = backup_store.list().map_err(|error| error.to_string());
            let status = match &action {
                Ok(result) if result.failed.is_empty() && !result.cancelled => {
                    OperationStatus::Success
                }
                Ok(_) => OperationStatus::Partial,
                Err(_) => OperationStatus::Failure,
            };
            let _ = sender.send(WorkerMessage::CleanupApplied {
                device_serial,
                action,
                components,
                backups,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                Some(
                    "Android 组件变更已取消；部分组件可能已挂起或恢复。请重新扫描设备并核对备份。",
                ),
                status,
                "Android 组件变更与复核流程结束；前置备份保留在本机。",
            );
        });
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let adb = self.adb.clone();
        let usb_provider = self.usb_devices_provider;
        let backup_store = self.backup_store;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.busy = true;
        self.adb_error = None;
        self.usb_error = None;
        self.operation_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, _cancel_registration) =
                begin_cancellable_android_task(&task_handle, "Android 设备检查");
            task.progress("检查本机 ADB", None, None, "读取 ADB 版本和设备连接状态。");
            let candidates = adb.resolve_candidates();
            let devices = if cancellation.is_cancelled() {
                Err("Android 设备检查已取消。".to_owned())
            } else if candidates.iter().any(|candidate| candidate.usable) {
                adb.list_devices(&cancellation)
                    .map_err(|error| error.to_string())
            } else {
                Err("没有找到可用的 ADB 1.0.41 或更新版本。".to_owned())
            };
            task.progress(
                "检查 Android USB",
                None,
                None,
                "读取本机 Android USB 接口和驱动状态。",
            );
            let usb_devices = if cancellation.is_cancelled() {
                Err("Android 设备检查已取消。".to_owned())
            } else {
                usb_provider.scan()
            };
            task.progress(
                "读取备份索引",
                None,
                None,
                "检查当前用户中的 Android 状态备份。",
            );
            let backups = if cancellation.is_cancelled() {
                Err("Android 设备检查已取消。".to_owned())
            } else {
                backup_store.list().map_err(|error| error.to_string())
            };
            let complete = devices.is_ok() && usb_devices.is_ok() && backups.is_ok();
            let _ = sender.send(WorkerMessage::Scan(ScanResult {
                candidates,
                devices,
                usb_devices,
                backups,
            }));
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if complete {
                    OperationStatus::Success
                } else {
                    OperationStatus::Partial
                },
                "Android ADB 与 USB 设备检查结束。",
            );
        });
    }

    fn start_platform_tools_install(&mut self) {
        if self.is_busy() {
            return;
        }
        let installer = self.platform_tools.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.busy = true;
        self.operation_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, _cancel_registration) =
                begin_cancellable_android_task(&task_handle, "安装官方 ADB 工具");
            task.progress(
                "下载并校验 Platform-Tools",
                None,
                None,
                "从 Google 官方来源下载并校验固定版本。",
            );
            let result = installer
                .install_pinned(&cancellation)
                .map(|_| ())
                .map_err(|error| error.to_string());
            let success = result.is_ok();
            let summary = if success {
                "Google Platform-Tools 安装完成。"
            } else {
                "Google Platform-Tools 安装失败。"
            };
            let _ = sender.send(WorkerMessage::PlatformTools(result));
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                summary,
            );
        });
    }

    fn start_ui_scan(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };

        let adb = self.adb.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.ui_scan_busy = true;
        self.ui_scan_summary = None;
        self.ui_scan_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 当前页面开关扫描");
            task.progress(
                "扫描当前页面开关",
                None,
                None,
                &format!(
                    "在当前前台应用的已识别纵向列表中滚动，最多 {} 屏；只读取开关，不点击或修改设置。",
                    MAX_ANDROID_UI_SCAN_PAGES
                ),
            );
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial.clone(),
                cancellation.clone(),
                pause,
            )
            .and_then(|session| {
                AndroidDiagnosticsProvider.ui_scan(
                    &session,
                    &cancellation,
                    MAX_ANDROID_UI_SCAN_PAGES,
                )
            })
            .map_err(|error| error.to_string());
            let status = match result.as_ref() {
                Ok(summary) if summary.reached_end && !summary.output_truncated => {
                    OperationStatus::Success
                }
                Ok(_) => OperationStatus::Partial,
                Err(_) => OperationStatus::Failure,
            };
            let task_summary = match result.as_ref() {
                Ok(summary) => {
                    let stop_reason = if summary.reached_end {
                        "到达页面末尾".to_owned()
                    } else {
                        format!("达到 {} 屏上限", MAX_ANDROID_UI_SCAN_PAGES)
                    };
                    format!(
                        "Android 当前页面扫描结束：读取 {} 屏，识别 {} 个标准开关；{}。",
                        summary.pages_scanned,
                        summary.toggles.len(),
                        stop_reason
                    )
                }
                Err(_) => {
                    "Android 当前页面扫描失败或已安全停止；请查看页面错误并确认手机当前状态。"
                        .to_owned()
                }
            };
            let _ = sender.send(WorkerMessage::AndroidUiScan {
                device_serial: device.serial,
                result,
            });
            finish_cancellable_android_task(task, &cancellation, None, status, task_summary);
        });
    }

    fn start_quick_app_usage_read(&mut self) {
        if self.is_busy() || !self.page_visible || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let scanner = self.cleanup_scanner;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        let cancellation = CancellationToken::default();
        let mut task = task_handle.begin("读取快应用使用次数", "系统维护", TaskOrigin::User, true);
        let registration = register_android_task(task.id().clone(), cancellation.clone(), None);
        self.receiver = Some(receiver);
        self.quick_app_usage_busy = true;
        self.quick_app_usage_cancellation = Some(cancellation.clone());
        self.quick_app_usage_report = None;
        self.quick_app_usage_error = None;
        self.quick_app_usage_generation = self.quick_app_usage_generation.wrapping_add(1);
        let request_id = self.quick_app_usage_generation;
        thread::spawn(move || {
            let _cancel_registration = registration;
            task.progress(
                "读取固定清单使用统计",
                None,
                None,
                "仅执行一次有界只读查询；设备原始输出和统计值不写入任务日志。",
            );
            let result =
                AndroidDeviceSession::new(adb, device.serial.clone(), cancellation.clone())
                    .map_err(|_| "无法建立所选 Android 设备会话；使用统计结果未知。".to_owned())
                    .and_then(|session| {
                        scanner
                            .inspect_quick_app_usage(&session, &cancellation)
                            .map_err(|_| {
                                "快应用使用统计读取失败或结果未知；未保存设备输出。".to_owned()
                            })
                    });
            let result = if cancellation.is_cancelled() {
                Err("快应用使用统计查询已取消；结果未知。".to_owned())
            } else {
                result
            };
            let status = match &result {
                Ok(report) if report.has_observed_events() => OperationStatus::Success,
                Ok(_) => OperationStatus::Unknown,
                Err(_) if cancellation.is_cancelled() => OperationStatus::Unknown,
                Err(_) => OperationStatus::Failure,
            };
            let device_serial = device.serial;
            let _ = sender.send(WorkerMessage::QuickAppUsage {
                device_serial,
                request_id,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                Some("快应用使用统计查询已取消；本次结果未知，未保存设备数据。"),
                status,
                "固定快应用清单只读查询结束；未保存原始系统输出或统计结果。",
            );
        });
    }

    fn start_component_scan(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let scanner = self.cleanup_scanner;
        let notification_scanner = self.notification_scanner;
        let quick_app_provider = self.quick_app_provider;
        let model_explorer = self.model_explorer;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.components_busy = true;
        self.diagnostics_busy = true;
        self.device_check_summary = None;
        self.device_check_error = None;
        self.components.clear();
        self.components_scanned = false;
        self.selected_components.clear();
        self.pending_cleanup_plan = None;
        self.cleanup_confirmed = false;
        self.notification_channels = None;
        self.notification_error = None;
        self.notification_plan_error = None;
        self.notification_verification = None;
        self.notification_verification_error = None;
        self.notification_apply_confirmed = false;
        self.clear_notification_channel_filter();
        self.selected_notification_channels.clear();
        self.pending_notification_plan = None;
        self.pending_notification_restore_backup_id = None;
        self.pending_notification_enable = false;
        self.quick_app_state = None;
        self.quick_app_error = None;
        self.quick_app_handler_recognition = None;
        self.pending_quick_app_plan = None;
        self.pending_quick_app_legacy_source = None;
        self.quick_app_confirmed = false;
        self.exploration = None;
        self.exploration_error = None;
        self.ui_scan_summary = None;
        self.ui_scan_error = None;
        self.draft_editors.clear();
        self.draft_preview = None;
        self.draft_diagnostics.clear();
        self.draft_error = None;
        self.cleanup_failures.clear();
        self.components_error = None;
        self.operation_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "安卓清理候选扫描");
            task.progress(
                "读取固定组件清单",
                None,
                None,
                "只检查 Android-cleanad 的广告与快应用清单。",
            );
            let session = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial.clone(),
                cancellation.clone(),
                pause.clone(),
            );
            let (components, diagnostics) = match session {
                Ok(session) => {
                    task.progress(
                        "读取所选设备信息",
                        None,
                        None,
                        "只读获取品牌、型号、Android 版本、系统构建号与本地配方匹配。",
                    );
                    let device_check = AndroidDiagnosticsProvider
                        .check(&session, &device, &cancellation)
                        .map_err(|error| error.to_string());
                    let components = scanner
                        .scan_components(&session, &cancellation)
                        .map_err(|error| error.to_string());
                    task.progress(
                        "读取通知渠道元数据",
                        None,
                        None,
                        "仅读取渠道名称与标识，不读取通知正文。",
                    );
                    let notification_channels = notification_scanner
                        .scan_for_management(&session, &cancellation)
                        .map_err(|error| error.to_string());
                    task.progress(
                        "检查快应用服务状态",
                        None,
                        None,
                        "只检查受支持的 Vivo/iQOO 固定服务开关。",
                    );
                    let quick_app_state = quick_app_provider
                        .inspect(&session)
                        .map_err(|error| error.to_string());
                    task.progress(
                        "检查快应用链接入口",
                        None,
                        None,
                        "仅将固定 hap:// 查询结果与内置快应用清单比对。",
                    );
                    let quick_app_handler_recognition = scanner
                        .quick_app_policy_package_names()
                        .map(|packages| quick_app_provider.inspect_hap_handler(&session, &packages))
                        .unwrap_or(AndroidQuickAppHandlerRecognition::Unknown);
                    task.progress(
                        "只读探查当前页面开关",
                        None,
                        None,
                        "只返回临时开关编号和状态，不保存页面文本、控件 ID 或原始结构。",
                    );
                    let exploration = model_explorer
                        .explore(&session, &device, &cancellation)
                        .map_err(|error| error.to_string());
                    (
                        components,
                        AndroidDiagnosticsResult {
                            device_check,
                            notification_channels,
                            quick_app_state,
                            quick_app_handler_recognition,
                            exploration,
                        },
                    )
                }
                Err(error) => {
                    let error = error.to_string();
                    (
                        Err(error.clone()),
                        AndroidDiagnosticsResult {
                            device_check: Err(error.clone()),
                            notification_channels: Err(error.clone()),
                            quick_app_state: Err(error.clone()),
                            quick_app_handler_recognition:
                                AndroidQuickAppHandlerRecognition::Unknown,
                            exploration: Err(error),
                        },
                    )
                }
            };
            let successful_checks = [
                components.is_ok(),
                diagnostics.device_check.is_ok(),
                diagnostics.notification_channels.is_ok(),
                diagnostics.quick_app_state.is_ok(),
                diagnostics.quick_app_handler_recognition
                    != AndroidQuickAppHandlerRecognition::Unknown,
                diagnostics.exploration.is_ok(),
            ]
            .into_iter()
            .filter(|succeeded| *succeeded)
            .count();
            let task_status = if successful_checks == 6 {
                OperationStatus::Success
            } else if successful_checks > 0 {
                OperationStatus::Partial
            } else {
                OperationStatus::Failure
            };
            let device_serial = device.serial.clone();
            let _ = sender.send(WorkerMessage::Components {
                device_serial: device_serial.clone(),
                result: components,
            });
            let _ = sender.send(WorkerMessage::AndroidDiagnostics {
                device_serial,
                result: diagnostics,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                task_status,
                "Android 设备属性、组件、通知渠道、快应用状态和当前页面只读检查结束。",
            );
        });
    }

    fn start_notification_disable_preview(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let mut selected = self
            .selected_notification_channels
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        selected.sort_unstable();
        if selected.is_empty() {
            return;
        }

        let adb = self.adb.clone();
        let scanner = self.notification_scanner;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.notification_plan_busy = true;
        self.pending_notification_plan = None;
        self.pending_notification_restore_backup_id = None;
        self.pending_notification_enable = false;
        self.notification_plan_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 通知渠道预览");
            task.progress(
                "复核通知渠道状态",
                None,
                None,
                "重新读取当前设备的渠道状态并生成只读目标预览。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| scanner.plan_disable(&session, &selected, &cancellation))
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::NotificationPlan {
                device_serial,
                source_backup_id: None,
                enable: false,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 通知渠道只读预览生成结束；没有执行手机变更。",
            );
        });
    }

    fn start_notification_enable_preview(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let mut selected = self
            .selected_notification_channels
            .iter()
            .map(
                |(package_name, channel_id)| AndroidNotificationChannelVerificationRequest {
                    package_name: package_name.clone(),
                    channel_id: channel_id.clone(),
                    label: String::new(),
                },
            )
            .collect::<Vec<_>>();
        selected.sort_by(|left, right| {
            left.package_name
                .cmp(&right.package_name)
                .then_with(|| left.channel_id.cmp(&right.channel_id))
        });
        if selected.is_empty() || selected.len() > 512 {
            return;
        }

        let adb = self.adb.clone();
        let scanner = self.notification_scanner;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.notification_plan_busy = true;
        self.pending_notification_plan = None;
        self.pending_notification_restore_backup_id = None;
        self.pending_notification_enable = false;
        self.notification_plan_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 通知渠道启用预览");
            task.progress(
                "复核已关闭渠道与保护条件",
                None,
                None,
                "只为明确选择且当前关闭的营销候选生成启用计划；系统锁定、服务通知和未知状态均拒绝。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| scanner.plan_enable(&session, &selected, &cancellation))
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::NotificationPlan {
                device_serial,
                source_backup_id: None,
                enable: true,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 通知渠道启用预览结束；没有执行手机变更。",
            );
        });
    }

    fn start_notification_restore_preview(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(source_backup_id) = self.selected_restore_backup.clone() else {
            return;
        };
        let adb = self.adb.clone();
        let scanner = self.notification_scanner;
        let backups = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.notification_plan_busy = true;
        self.pending_notification_plan = None;
        self.pending_notification_restore_backup_id = Some(source_backup_id.clone());
        self.pending_notification_enable = false;
        self.notification_apply_confirmed = false;
        self.notification_plan_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 通知渠道恢复预览");
            task.progress(
                "核对来源备份与当前渠道",
                None,
                None,
                "确认同设备备份包含所选渠道，再重新读取当前状态；此预览不修改手机。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| {
                scanner.plan_restore(&session, &source_backup_id, &backups, &cancellation)
            })
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::NotificationPlan {
                device_serial,
                source_backup_id: Some(source_backup_id),
                enable: false,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 通知渠道恢复预览结束；没有执行手机变更。",
            );
        });
    }

    fn start_notification_channel_disable(&mut self) {
        self.start_notification_channel_apply(None, false);
    }

    fn start_notification_channel_enable(&mut self) {
        self.start_notification_channel_apply(None, true);
    }

    fn start_notification_channel_restore(&mut self) {
        let Some(source_backup_id) = self.pending_notification_restore_backup_id.clone() else {
            return;
        };
        self.start_notification_channel_apply(Some(source_backup_id), false);
    }

    fn start_notification_channel_apply(
        &mut self,
        restore_source_backup_id: Option<String>,
        enable: bool,
    ) {
        if self.is_busy() || !self.device_ready() || !self.notification_apply_confirmed {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(plan) = self.pending_notification_plan.clone() else {
            return;
        };
        if plan.changes().is_empty() || plan.changes().len() > 512 {
            return;
        }

        let adb = self.adb.clone();
        let scanner = self.notification_scanner;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.notification_apply_busy = true;
        self.notification_apply_confirmed = false;
        self.pending_notification_plan = None;
        self.pending_notification_restore_backup_id = None;
        self.pending_notification_enable = false;
        self.notification_plan_error = None;
        let restored = restore_source_backup_id.is_some();
        let enabled = enable && !restored;
        let task_title = if restored {
            "批量恢复 Android 通知渠道"
        } else if enabled {
            "批量启用 Android 通知渠道"
        } else {
            "批量关闭 Android 通知渠道"
        };
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, task_title);
            task.progress(
                if restored {
                    "保存当前状态并核对通知页面"
                } else if enabled {
                    "保存当前关闭状态并核对通知页面"
                } else {
                    "保存目标状态并核对通知页面"
                },
                None,
                None,
                if restored {
                    "先验证来源备份、设备绑定、渠道状态和应用通知权限；未知页面不会点击。"
                } else if enabled {
                    "先检查设备绑定、关闭状态、营销候选资格和应用通知权限；未知页面不会点击。"
                } else {
                    "先检查设备绑定、渠道状态和应用通知权限；未知页面不会点击。"
                },
            );
            let device_serial = device.serial.clone();
            let (result, scan) = match AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause,
            ) {
                Ok(session) => {
                    let backups = AndroidBackupProvider::new();
                    let result = if let Some(source_backup_id) = &restore_source_backup_id {
                        scanner.apply_restore(
                            &session,
                            &plan,
                            source_backup_id,
                            ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
                            &backups,
                            &cancellation,
                        )
                    } else if enabled {
                        scanner.apply_enable(
                            &session,
                            &plan,
                            ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
                            &backups,
                            &cancellation,
                        )
                    } else {
                        scanner.apply_disable(
                            &session,
                            &plan,
                            ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
                            &backups,
                            &cancellation,
                        )
                    }
                    .map_err(|error| error.to_string());
                    let scan = scanner
                        .scan_for_management(&session, &cancellation)
                        .map_err(|error| error.to_string());
                    (result, scan)
                }
                Err(error) => (Err(error.to_string()), Err(error.to_string())),
            };
            let backups = AndroidBackupProvider::new()
                .list()
                .map_err(|error| error.to_string());
            let success = result
                .as_ref()
                .is_ok_and(|result| result.stopped_reason.is_none());
            let _ = sender.send(WorkerMessage::NotificationApplied {
                device_serial,
                restored,
                enabled,
                result,
                scan,
                backups,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Partial
                },
                if restored {
                    "Android 通知渠道批量恢复结束；已提供各项执行前备份并在可行时复读当前状态。"
                } else {
                    "Android 通知渠道批量关闭结束；已提供各项执行前备份并在可行时复读当前状态。"
                },
            );
        });
    }

    fn start_notification_channel_verification(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let mut selected = self
            .selected_notification_channels
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        selected.sort_unstable();
        if selected.is_empty() || selected.len() > 512 {
            return;
        }
        let requested = selected
            .into_iter()
            .map(
                |(package_name, channel_id)| AndroidNotificationChannelVerificationRequest {
                    package_name,
                    channel_id,
                    label: String::new(),
                },
            )
            .collect::<Vec<_>>();

        let adb = self.adb.clone();
        let scanner = self.notification_scanner;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.notification_verification_busy = true;
        self.notification_verification = None;
        self.notification_verification_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Android 通知渠道状态复核");
            task.progress(
                "复核所选渠道状态",
                None,
                None,
                "只读取手动选择的通知渠道状态；不会读取通知正文或修改手机。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| scanner.verify_selected(&session, &requested, &cancellation))
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::NotificationVerification {
                device_serial,
                result,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Android 通知渠道只读状态复核结束；没有执行手机变更。",
            );
        });
    }

    fn start_quick_app_disable_preview(&mut self) {
        if self.is_busy()
            || !self.device_ready()
            || self.quick_app_state != Some(AndroidQuickAppServiceState::Enabled)
        {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let provider = self.quick_app_provider;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.quick_app_plan_busy = true;
        self.pending_quick_app_plan = None;
        self.pending_quick_app_legacy_source = None;
        self.quick_app_confirmed = false;
        self.quick_app_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Vivo 快应用关闭预览");
            task.progress(
                "重新读取服务开关",
                None,
                None,
                "复核品牌、组件和当前开关状态；此阶段不修改手机。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| provider.plan_disable(&session, &cancellation))
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::QuickAppPlan {
                device_serial,
                result,
                legacy_source: None,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Vivo 快应用关闭预览已生成；没有执行手机变更。",
            );
        });
    }

    fn start_quick_app_restore_preview(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let Some(backup_id) = self.selected_restore_backup.clone() else {
            return;
        };
        let adb = self.adb.clone();
        let provider = self.quick_app_provider;
        let backups = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.quick_app_plan_busy = true;
        self.pending_quick_app_plan = None;
        self.pending_quick_app_legacy_source = None;
        self.quick_app_confirmed = false;
        self.quick_app_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Vivo 快应用恢复预览");
            task.progress(
                "核对备份和设备",
                None,
                None,
                "仅为当前设备匹配的快应用服务设置备份生成恢复预览。",
            );
            let device_serial = device.serial.clone();
            let result = AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            )
            .and_then(|session| {
                provider.plan_restore(&session, &backup_id, &backups, &cancellation)
            })
            .map_err(|error| error.to_string());
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::QuickAppPlan {
                device_serial,
                result,
                legacy_source: None,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Vivo 快应用恢复预览已生成；没有执行手机变更。",
            );
        });
    }

    fn start_quick_app_legacy_restore_preview(&mut self, selected_path: PathBuf) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let provider = self.quick_app_provider;
        let backup_store = self.backup_store;
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.quick_app_plan_busy = true;
        self.pending_quick_app_plan = None;
        self.pending_quick_app_legacy_source = None;
        self.quick_app_confirmed = false;
        self.quick_app_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "Vivo 快应用旧备份恢复预览");
            task.progress(
                "读取并校验用户选择的备份",
                None,
                None,
                "只读取当前用户旧备份目录中的固定 JSON 文件；不修改或删除来源文件。",
            );
            let device_serial = device.serial.clone();
            let (result, legacy_source) = match backup_store.read_legacy_quickapp_setting_backup(
                &selected_path,
                &device_serial,
                &cancellation,
            ) {
                Err(error) => (
                    Err(redact_android_device_error(
                        error.to_string(),
                        &device_serial,
                    )),
                    None,
                ),
                Ok(source) => {
                    task.progress(
                        "核对设备与当前开关",
                        None,
                        None,
                        "将已校验的原值绑定到当前设备和预览；仍为只读操作。",
                    );
                    match AndroidDeviceSession::new_with_pause(
                        adb,
                        device.serial,
                        cancellation.clone(),
                        pause.clone(),
                    ) {
                        Err(error) => (
                            Err(redact_android_device_error(
                                error.to_string(),
                                &device_serial,
                            )),
                            None,
                        ),
                        Ok(session) => {
                            match provider.plan_restore_legacy(&session, &source, &cancellation) {
                                Ok(plan) => (Ok(plan), Some(source)),
                                Err(error) => (
                                    Err(redact_android_device_error(
                                        error.to_string(),
                                        &device_serial,
                                    )),
                                    None,
                                ),
                            }
                        }
                    }
                }
            };
            let succeeded = result.is_ok();
            let _ = sender.send(WorkerMessage::QuickAppPlan {
                device_serial,
                result,
                legacy_source,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                None,
                if succeeded {
                    OperationStatus::Success
                } else {
                    OperationStatus::Failure
                },
                "Vivo 快应用旧备份恢复预览已生成；手机未变更，旧备份保留。",
            );
        });
    }

    fn start_apply_quick_app_plan(&mut self) {
        if self.is_busy() || !self.device_ready() {
            return;
        }
        let Some(plan) = self.pending_quick_app_plan.clone() else {
            return;
        };
        let legacy_source = self.pending_quick_app_legacy_source.clone();
        if plan.requires_legacy_source() != legacy_source.is_some() {
            self.pending_quick_app_plan = None;
            self.pending_quick_app_legacy_source = None;
            self.quick_app_confirmed = false;
            self.quick_app_error = Some("快应用恢复来源与预览计划不一致；未执行变更。".to_owned());
            return;
        }
        if plan.requires_confirmation() && !self.quick_app_confirmed {
            return;
        }
        let Some(device) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
        else {
            return;
        };
        let adb = self.adb.clone();
        let provider = self.quick_app_provider;
        let backups = self.backup_provider.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.quick_app_action_busy = true;
        self.quick_app_error = None;
        thread::spawn(move || {
            let (mut task, cancellation, pause, _cancel_registration) =
                begin_pausable_android_task(&task_handle, "应用 Vivo 快应用服务计划");
            task.progress(
                "备份并复核服务开关",
                None,
                None,
                "验证设备绑定和预览状态；写入前保存原开关值。",
            );
            let device_serial = device.serial.clone();
            let confirmation = if plan.requires_confirmation() {
                ANDROID_QUICKAPP_SERVICE_CONFIRMATION
            } else {
                ""
            };
            let (action, state, backup_list) = match AndroidDeviceSession::new_with_pause(
                adb,
                device.serial,
                cancellation.clone(),
                pause.clone(),
            ) {
                Ok(session) => {
                    let action = match legacy_source.as_ref() {
                        Some(source) => provider.apply_legacy_plan(
                            &session,
                            &plan,
                            source,
                            confirmation,
                            &backups,
                            &cancellation,
                        ),
                        None => provider.apply_plan(
                            &session,
                            &plan,
                            confirmation,
                            &backups,
                            &cancellation,
                        ),
                    }
                    .map_err(|error| {
                        redact_android_device_error(error.to_string(), &device_serial)
                    });
                    task.progress(
                        "复读服务开关与备份",
                        None,
                        None,
                        "核实变更后的服务状态并刷新本机备份列表。",
                    );
                    let state = provider.inspect(&session).map_err(|error| {
                        redact_android_device_error(error.to_string(), &device_serial)
                    });
                    let backup_list = backups.list().map_err(|error| error.to_string());
                    (action, state, backup_list)
                }
                Err(error) => {
                    let error = redact_android_device_error(error.to_string(), &device_serial);
                    (Err(error.clone()), Err(error.clone()), Err(error))
                }
            };
            let status = match &action {
                Ok(result) if result.force_stopped == Some(false) => OperationStatus::Partial,
                Ok(_) if state.is_ok() && backup_list.is_ok() => OperationStatus::Success,
                Ok(_) => OperationStatus::Partial,
                Err(_) => OperationStatus::Failure,
            };
            let _ = sender.send(WorkerMessage::QuickAppApplied {
                device_serial,
                action,
                state,
                backups: backup_list,
            });
            finish_cancellable_android_task(
                task,
                &cancellation,
                Some("Vivo 快应用服务变更已取消；服务开关或进程状态可能部分改变，请重新检查状态并核对备份。"),
                status,
                "Vivo 快应用服务操作结束；结果已复核，备份保持可用。",
            );
        });
    }

    fn start_driver_install(&mut self, device: AndroidUsbDevice, inf_path: PathBuf) {
        if self.is_busy() {
            return;
        }
        let installer = self.usb_driver_installer.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.busy = true;
        self.operation_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, _cancel_registration) =
                begin_cancellable_android_task(&task_handle, "安装 Android USB 驱动");
            task.progress(
                "验证驱动签名",
                None,
                None,
                "复核设备、INF 目标、驱动签名和发布者。",
            );
            let result = installer
                .install_signed_inf(&device, &inf_path, true, &cancellation)
                .map_err(|error| error.to_owned())
                .and_then(|result| {
                    if result.succeeded {
                        Ok("Android USB 驱动安装完成，设备状态已重新检查。".to_owned())
                    } else {
                        Err(result.message)
                    }
                });
            let success = result.is_ok();
            let summary = if success {
                "Android USB 驱动安装流程完成。"
            } else {
                "Android USB 驱动未安装或未能确认生效。"
            };
            let _ = sender.send(WorkerMessage::Driver(result));
            finish_cancellable_android_task(
                task,
                &cancellation,
                Some("Android USB 驱动安装已取消；Windows 可能已写入部分驱动包，请重新扫描设备并核对驱动状态。"),
                if success {
                    OperationStatus::Success
                } else {
                    OperationStatus::Partial
                },
                summary,
            );
        });
    }

    fn start_google_driver_download(&mut self, device: AndroidUsbDevice) {
        if self.is_busy() {
            return;
        }
        let device_instance_id = device.instance_id.clone();
        let installer = self.usb_driver_installer.clone();
        let task_handle = self.task_handle.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.busy = true;
        self.operation_message = None;
        thread::spawn(move || {
            let (mut task, cancellation, _cancel_registration) =
                begin_cancellable_android_task(&task_handle, "下载并预检 Google USB 驱动");
            task.progress(
                "下载并验证官方驱动包",
                None,
                None,
                "仅下载到本地暂存目录，校验当前设备硬件 ID 和 Google CAT 签名；不安装驱动。",
            );
            let result = installer
                .download_google_official_package(&device, &cancellation)
                .map_err(|error| error.to_owned());
            let success = result.is_ok();
            let _ = sender.send(WorkerMessage::GoogleDriverPackage {
                device_instance_id,
                result,
            });
            if cancellation.is_cancelled() {
                task.finish(
                    OperationStatus::Cancelled,
                    "Google USB 驱动下载已取消；暂存内容已清理，未安装或写入系统。",
                );
            } else if success {
                task.finish(
                    OperationStatus::Success,
                    "Google USB 驱动包已暂存并通过设备匹配与签名预检；等待用户单独确认安装。",
                );
            } else {
                task.finish(
                    OperationStatus::Failure,
                    "Google USB 驱动包未能完成安全暂存或预检；未安装驱动。",
                );
            }
        });
    }
}

fn android_usb_connection_hint(device: &AndroidUsbDevice) -> &'static str {
    if device.adb_interface_present {
        if matches!(
            &device.health,
            app_platform_windows::AndroidUsbDeviceHealth::Problem(_)
        ) {
            "已检测到 ADB 接口，但 Windows 报告该接口有问题。请使用设备卡片上的厂商官方驱动来源修复后重新检查。"
        } else {
            "已检测到 ADB 接口；如果设备列表仍没有手机，请退出其他手机助手或模拟器，重新插线并在手机上接受 USB 调试授权。"
        }
    } else if device.vendor_id.eq_ignore_ascii_case("12D1") {
        "未发现 ADB 接口。请确认 USB 调试已打开并接受授权提示，也在开发者选项中开启“仅充电模式下允许 ADB 调试”。华为 USB 驱动可通过华为手机助手获取，安装后退出手机助手并重新连接。原生 HarmonyOS NEXT 5.0 及以上不属于此 Android ADB 工作流支持范围；本应用不会改用 HDC。"
    } else if device.vendor_id.eq_ignore_ascii_case("339B") {
        "未发现 ADB 接口。请确认 USB 调试已打开并接受授权提示，也在开发者选项中开启“仅充电模式下允许 ADB 调试”。荣耀 USB 驱动可通过荣耀手机助手获取，安装后退出手机助手并重新连接。"
    } else if device.vendor_id.eq_ignore_ascii_case("04E8") {
        "未发现 ADB 接口。请安装 Samsung 官方 Android USB Driver，确认手机已开启 USB 调试并接受电脑上的授权提示，然后重新连接。"
    } else {
        "未发现 ADB 调试接口。请确认手机已开启 USB 调试并接受授权提示，再从厂商官方来源安装驱动后重新连接。"
    }
}

fn android_recipe_surface_label(surface: AndroidRecipeFeatureSurface) -> &'static str {
    match surface {
        AndroidRecipeFeatureSurface::AdvertisingPrivacy => "广告与隐私",
        AndroidRecipeFeatureSurface::AssistantRecommendations => "助手推荐",
        AndroidRecipeFeatureSurface::Search => "搜索",
        AndroidRecipeFeatureSurface::Launcher => "桌面",
        AndroidRecipeFeatureSurface::AppMarket => "应用市场",
        AndroidRecipeFeatureSurface::Browser => "浏览器",
        AndroidRecipeFeatureSurface::ThemeStore => "主题商店",
        AndroidRecipeFeatureSurface::Video => "视频",
        AndroidRecipeFeatureSurface::DeviceManager => "设备管理",
        AndroidRecipeFeatureSurface::Music => "音乐",
        AndroidRecipeFeatureSurface::Reading => "阅读",
        AndroidRecipeFeatureSurface::LockScreenContent => "锁屏内容",
        AndroidRecipeFeatureSurface::WeatherCalendar => "天气与日历",
        AndroidRecipeFeatureSurface::DownloadManager => "下载管理器",
        AndroidRecipeFeatureSurface::GameCenter => "游戏中心",
        AndroidRecipeFeatureSurface::Other => "其他",
    }
}

fn android_recipe_migration_gate_label(gate: AndroidRecipeMigrationGate) -> &'static str {
    match gate {
        AndroidRecipeMigrationGate::SourceActionBodyNotTranslated => "上游动作主体尚未迁移",
        AndroidRecipeMigrationGate::ConditionalBranchesNotMapped => "条件分支尚未映射",
        AndroidRecipeMigrationGate::ActivityOwnerUnverified => "Activity 归属尚未验证",
        AndroidRecipeMigrationGate::ControlRowBindingUnverified => "控件行绑定尚未验证",
        AndroidRecipeMigrationGate::ProtectionSnapshotNotImplemented => "保护项快照尚未实现",
        AndroidRecipeMigrationGate::PerRecipeToggleSemanticsNotMapped => "具体配方开关语义尚未核对",
        AndroidRecipeMigrationGate::SingleSelectionSemanticsNotMapped => "单选语义尚未映射",
        AndroidRecipeMigrationGate::PerStepRollbackNotImplemented => "分步回滚尚未实现",
        AndroidRecipeMigrationGate::PostWriteReadbackNotImplemented => "写后复读尚未实现",
    }
}

fn android_recipe_source_evidence_status_label(
    status: AndroidRecipeSourceEvidenceStatus,
) -> &'static str {
    match status {
        AndroidRecipeSourceEvidenceStatus::Partial => "部分记录",
        AndroidRecipeSourceEvidenceStatus::Unsupported => "未提供",
        AndroidRecipeSourceEvidenceStatus::Complete => "完整审查",
    }
}

fn android_recipe_metadata_status_label(
    status: app_core::android_recipe::AndroidRecipeStepMetadataStatus,
) -> &'static str {
    match status {
        app_core::android_recipe::AndroidRecipeStepMetadataStatus::SurfaceLabelOnly => "仅分类标签",
        app_core::android_recipe::AndroidRecipeStepMetadataStatus::SemanticsReviewed => {
            "语义已审查"
        }
    }
}

fn android_recipe_execution_status_label(
    status: app_core::android_recipe::AndroidRecipeStepExecutionStatus,
) -> &'static str {
    match status {
        app_core::android_recipe::AndroidRecipeStepExecutionStatus::Unsupported => "未支持",
        app_core::android_recipe::AndroidRecipeStepExecutionStatus::Executable => "已映射",
    }
}

fn format_backup_time(unix_ms: u64) -> String {
    let seconds = unix_ms / 1_000;
    format!("Unix 时间 {seconds}")
}

fn enabled_state_label(enabled: bool) -> &'static str {
    if enabled {
        "开启"
    } else {
        "关闭"
    }
}

fn notification_channel_state_label(
    state: AndroidNotificationChannelObservedState,
) -> &'static str {
    match state {
        AndroidNotificationChannelObservedState::Enabled => "开启",
        AndroidNotificationChannelObservedState::Disabled => "关闭",
        AndroidNotificationChannelObservedState::Deleted => "已删除",
        AndroidNotificationChannelObservedState::AppNotificationsBlocked => "应用通知总开关关闭",
        AndroidNotificationChannelObservedState::NotFound => "未找到",
        AndroidNotificationChannelObservedState::Unknown => "未知",
    }
}

#[cfg(test)]
mod android_device_error_tests {
    use super::redact_android_device_error;

    #[test]
    fn device_errors_hide_exact_and_case_variant_serials() {
        assert_eq!(
            redact_android_device_error("failed for device-123".to_owned(), "device-123"),
            "failed for <已隐藏设备标识>"
        );
        assert_eq!(
            redact_android_device_error("failed for DEVICE-123".to_owned(), "device-123"),
            "Android 设备操作失败；错误详情已省略以保护设备标识。"
        );
    }
}
