use app_core::audit_report::AuditReportWriter;
use app_core::clamav_scan::{ClamAvScanRequest, ClamAvScanner, ClamAvStatus};
use app_core::cleanup_audit::CleanupAuditProvider;
use app_core::cleanup_operation::CleanupExecutor;
use app_core::combined_scan::{
    CombinedScanRequest, CombinedScanStatus, CombinedScanUpdatePolicy, CombinedScanner,
};
use app_core::defender_management::{
    DefenderManagementCommand, DefenderManagementProvider, DefenderManagementRequest,
};
use app_core::defender_scan::{
    DefenderScanLevel, DefenderScanOptions, DefenderScanRequest, DefenderScanStatus,
    DefenderScanner,
};
use app_core::definition_update::{DefenderUpdateOptions, DefinitionUpdater, UpdateStepStatus};
use app_core::high_resource_process::{
    HighResourceProcessScanner, HighResourceScanRequest, HighResourceScanStatus,
};
use app_core::operation_id::OperationId;
use app_core::platform::PlatformInfo;
use app_core::portable_migration::PortableMigrationExecutor;
use app_core::rootkit_detect::{run_rootkit_detection, RootkitStatus};
use app_core::scheduled_cleanup_task::{
    normalize_scheduled_cleanup_task_name, ScheduledCleanupDeletionMode, ScheduledCleanupSchedule,
    ScheduledCleanupWeekday, SCHEDULED_CLEANUP_TASK_CONFIRMATION,
};
use app_core::software_update::{SoftwareUpdateEngine, SoftwareUpdateProvider, SoftwareUpdateStatus};
use app_core::system_audit::run_system_audit_with_config_directory;
use app_core::win11_upgrade_compatibility::Win11UpgradeCompatibilityProvider;
use app_core::yara_maintenance::{YaraMaintainer, YaraMaintenanceStatus};
use app_core::yara_scan::{YaraScanRequest, YaraScanStatus, YaraScanner};
use app_integration::WindowsClamAvScanner;
use app_integration::WindowsDefenderManagement;
use app_integration::WindowsDefenderScanner;
use app_integration::WindowsDefinitionUpdater;
use app_integration::WindowsSoftwareUpdateProvider;
use app_integration::{WindowsYaraMaintainer, WindowsYaraScanner};
use app_platform_windows::{
    ScheduledCleanupTask, WindowsAuditReportWriter, WindowsCleanupAudit, WindowsCleanupExecutor,
    WindowsDefenderStatus, WindowsHighResourceProcessScanner, WindowsInstalledApplications,
    WindowsPlatform, WindowsPortableMigrationExecutor, WindowsRootkitAudit,
    WindowsScheduledCleanupPresetStore, WindowsScheduledCleanupTaskManager,
    WindowsScheduledStandardUninstaller, WindowsSoftwareDirectoryScanner, WindowsSystemMetrics,
    WindowsUserDataMigration, WindowsVersion, WindowsWin11UpgradeCompatibility,
};
#[path = "features/android/android_cleaner_cli.rs"]
mod android_cleaner_cli;
#[path = "features/android/android_usb_cli.rs"]
mod android_usb_cli;
#[path = "features/updates/auto_update_task_cli.rs"]
mod auto_update_task_cli;
#[path = "features/security/defender_engine_cli.rs"]
mod defender_engine_cli;
#[path = "features/network/hosts_update_cli.rs"]
mod hosts_update_cli;
#[path = "features/cleanup/just_clean_c_drive_cli.rs"]
mod just_clean_c_drive_cli;
#[path = "features/shared/kudu_config_cli.rs"]
mod kudu_config_cli;
#[path = "features/security/kudu_cve_cli.rs"]
mod kudu_cve_cli;
#[path = "features/debloat/kudu_debloat_cli.rs"]
mod kudu_debloat_cli;
#[path = "features/storage/kudu_disk_cli.rs"]
mod kudu_disk_cli;
#[path = "features/system/kudu_drivers_cli.rs"]
mod kudu_drivers_cli;
#[path = "features/shared/kudu_global_cli.rs"]
mod kudu_global_cli;
#[path = "features/monitoring/kudu_gpu_restart_cli.rs"]
mod kudu_gpu_restart_cli;
#[path = "features/monitoring/kudu_history_cli.rs"]
mod kudu_history_cli;
#[path = "features/cleanup/kudu_leftovers_cli.rs"]
mod kudu_leftovers_cli;
#[path = "features/security/kudu_malware_cli.rs"]
mod kudu_malware_cli;
#[path = "features/monitoring/kudu_metrics_cli.rs"]
mod kudu_metrics_cli;
#[path = "features/monitoring/kudu_metrics_server_cli.rs"]
mod kudu_metrics_server_cli;
#[path = "features/network/kudu_network_cli.rs"]
mod kudu_network_cli;
#[path = "features/monitoring/kudu_perf_cli.rs"]
mod kudu_perf_cli;
#[path = "features/security/kudu_privacy_cli.rs"]
mod kudu_privacy_cli;
#[path = "features/applications/kudu_programs_cli.rs"]
mod kudu_programs_cli;
#[path = "features/system/kudu_registry_cli.rs"]
mod kudu_registry_cli;
#[path = "features/system/kudu_restore_point_cli.rs"]
mod kudu_restore_point_cli;
#[path = "features/system/kudu_services_cli.rs"]
mod kudu_services_cli;
#[path = "features/automation/kudu_startup_cli.rs"]
mod kudu_startup_cli;
#[path = "features/updates/kudu_updates_cli.rs"]
mod kudu_updates_cli;
#[path = "features/system/kudu_winre_status_cli.rs"]
mod kudu_winre_status_cli;
#[path = "features/updates/software_update_cancel.rs"]
mod software_update_cancel;
#[path = "features/system/windows_activation_cli.rs"]
mod windows_activation_cli;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const KUDU_CLI_VERSION: &str = "3.8.0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    Audit,
    Scan,
    ClamScan,
    CombinedScan,
    HighResourceProcessCheck,
    RootkitDetect,
    DefenderManage,
    PrepareMigration,
    ApplyMigration,
    SoftwareMove,
    RevertMigration,
    DataMigration,
    Clean,
    ScheduledCleanup,
    ScheduledCleanupTasks,
    RestoreCleanup,
    PrepareWin11Upgrade,
    ApplyWin11UpgradeCompatibility,
    RevertWin11UpgradeCompatibility,
    UpdateDefinitions,
    PrepareReleaseAssets,
    RegisterAutoUpdate,
    UnregisterAutoUpdate,
    UpdateDefenderSignatures,
    UpdateClamAVDatabase,
    UpdateClamAVRuntime,
    YaraXScan,
    UpdateYaraXRuntime,
    UpdateYaraXRules,
    UpdateSoftware,
    ApplyHostsUpdate,
    Win11Debloat,
}

impl Mode {
    fn parse(value: &str) -> Option<Self> {
        Some(match value.to_ascii_lowercase().as_str() {
            "audit" => Self::Audit,
            "scan" => Self::Scan,
            "clamscan" => Self::ClamScan,
            "combinedscan" => Self::CombinedScan,
            "highresourceprocesscheck" => Self::HighResourceProcessCheck,
            "rootkitdetect" => Self::RootkitDetect,
            "defendermanage" => Self::DefenderManage,
            "preparemigration" => Self::PrepareMigration,
            "applymigration" => Self::ApplyMigration,
            "softwaremove" => Self::SoftwareMove,
            "revertmigration" => Self::RevertMigration,
            "datamigration" => Self::DataMigration,
            "clean" => Self::Clean,
            "scheduledcleanup" => Self::ScheduledCleanup,
            "scheduledcleanuptasks" => Self::ScheduledCleanupTasks,
            "restorecleanup" => Self::RestoreCleanup,
            "preparewin11upgrade" => Self::PrepareWin11Upgrade,
            "applywin11upgradecompatibility" => Self::ApplyWin11UpgradeCompatibility,
            "revertwin11upgradecompatibility" => Self::RevertWin11UpgradeCompatibility,
            "updatedefinitions" => Self::UpdateDefinitions,
            "preparereleaseassets" => Self::PrepareReleaseAssets,
            "registerautoupdate" => Self::RegisterAutoUpdate,
            "unregisterautoupdate" => Self::UnregisterAutoUpdate,
            "updatedefendersignatures" => Self::UpdateDefenderSignatures,
            "updateclamavdatabase" => Self::UpdateClamAVDatabase,
            "updateclamavruntime" => Self::UpdateClamAVRuntime,
            "yaraxscan" => Self::YaraXScan,
            "updateyaraxruntime" => Self::UpdateYaraXRuntime,
            "updateyaraxrules" => Self::UpdateYaraXRules,
            "updatesoftware" => Self::UpdateSoftware,
            "applyhostsupdate" => Self::ApplyHostsUpdate,
            "win11debloat" => Self::Win11Debloat,
            _ => return None,
        })
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Audit => "Audit",
            Self::Scan => "Scan",
            Self::ClamScan => "ClamScan",
            Self::CombinedScan => "CombinedScan",
            Self::HighResourceProcessCheck => "HighResourceProcessCheck",
            Self::RootkitDetect => "RootkitDetect",
            Self::DefenderManage => "DefenderManage",
            Self::PrepareMigration => "PrepareMigration",
            Self::ApplyMigration => "ApplyMigration",
            Self::SoftwareMove => "SoftwareMove",
            Self::RevertMigration => "RevertMigration",
            Self::DataMigration => "DataMigration",
            Self::Clean => "Clean",
            Self::ScheduledCleanup => "ScheduledCleanup",
            Self::ScheduledCleanupTasks => "ScheduledCleanupTasks",
            Self::RestoreCleanup => "RestoreCleanup",
            Self::PrepareWin11Upgrade => "PrepareWin11Upgrade",
            Self::ApplyWin11UpgradeCompatibility => "ApplyWin11UpgradeCompatibility",
            Self::RevertWin11UpgradeCompatibility => "RevertWin11UpgradeCompatibility",
            Self::UpdateDefinitions => "UpdateDefinitions",
            Self::PrepareReleaseAssets => "PrepareReleaseAssets",
            Self::RegisterAutoUpdate => "RegisterAutoUpdate",
            Self::UnregisterAutoUpdate => "UnregisterAutoUpdate",
            Self::UpdateDefenderSignatures => "UpdateDefenderSignatures",
            Self::UpdateClamAVDatabase => "UpdateClamAVDatabase",
            Self::UpdateClamAVRuntime => "UpdateClamAVRuntime",
            Self::YaraXScan => "YaraXScan",
            Self::UpdateYaraXRuntime => "UpdateYaraXRuntime",
            Self::UpdateYaraXRules => "UpdateYaraXRules",
            Self::UpdateSoftware => "UpdateSoftware",
            Self::ApplyHostsUpdate => "ApplyHostsUpdate",
            Self::Win11Debloat => "Win11Debloat",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Invocation {
    mode: Mode,
    params: BTreeMap<String, Option<String>>,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Invocation, String> {
    let mut args = args.into_iter().peekable();
    let mut mode = None;
    let mut params = BTreeMap::new();
    while let Some(arg) = args.next() {
        let normalized = arg.trim_start_matches('-');
        if let Some((name, value)) = normalized.split_once('=') {
            if name.eq_ignore_ascii_case("Mode") {
                if mode.is_some() {
                    return Err("-Mode 不能重复指定。".to_owned());
                }
                mode = Mode::parse(value);
                if mode.is_none() {
                    return Err(format!("不支持的 Mode：{value}"));
                }
            } else {
                insert_mode_parameter(&mut params, name.to_owned(), Some(value.to_owned()))?;
            }
            continue;
        }
        if normalized.eq_ignore_ascii_case("Mode") {
            if mode.is_some() {
                return Err("-Mode 不能重复指定。".to_owned());
            }
            let value = args.next().ok_or_else(|| "Mode 缺少参数值".to_owned())?;
            mode = Mode::parse(&value);
            if mode.is_none() {
                return Err(format!("不支持的 Mode：{value}"));
            }
            continue;
        }
        if normalized.is_empty()
            || !normalized
                .chars()
                .all(|character| character.is_ascii_alphanumeric())
        {
            return Err(format!("无法解析参数：{arg}"));
        }
        let value = if args.peek().is_some_and(|next| !next.starts_with('-')) {
            args.next()
        } else {
            None
        };
        insert_mode_parameter(&mut params, normalized.to_owned(), value)?;
    }
    let mode = mode.ok_or_else(|| "缺少必需参数 -Mode".to_owned())?;
    Ok(Invocation { mode, params })
}

fn insert_mode_parameter(
    params: &mut BTreeMap<String, Option<String>>,
    name: String,
    value: Option<String>,
) -> Result<(), String> {
    if params
        .keys()
        .any(|existing| existing.eq_ignore_ascii_case(&name))
    {
        return Err(format!("-{name} 不能重复指定。"));
    }
    params.insert(name, value);
    Ok(())
}

fn validate_legacy_switch_values(params: &BTreeMap<String, Option<String>>) -> Result<(), String> {
    const SWITCHES: &[&str] = &[
        "BootSectorScan",
        "DisableRemediation",
        "ReturnHR",
        "SkipSignatureUpdate",
        "CancelScan",
        "RestoreAll",
        "DlpTrace",
        "Apply",
        "EmptyRecycleBin",
    ];
    if let Some((name, _)) = params.iter().find(|(name, value)| {
        value.is_some()
            && SWITCHES
                .iter()
                .any(|switch| name.eq_ignore_ascii_case(switch))
    }) {
        return Err(format!("-{name} 是开关参数，不能带值。"));
    }
    Ok(())
}

fn validate_legacy_validate_set_values(
    mode: Mode,
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), String> {
    if !matches!(
        mode,
        Mode::Audit
            | Mode::Scan
            | Mode::ClamScan
            | Mode::CombinedScan
            | Mode::HighResourceProcessCheck
            | Mode::RootkitDetect
            | Mode::DefenderManage
            | Mode::PrepareMigration
            | Mode::ApplyMigration
            | Mode::SoftwareMove
            | Mode::DataMigration
            | Mode::Clean
            | Mode::PrepareWin11Upgrade
            | Mode::ApplyWin11UpgradeCompatibility
            | Mode::RevertWin11UpgradeCompatibility
            | Mode::UpdateDefinitions
            | Mode::PrepareReleaseAssets
            | Mode::RegisterAutoUpdate
            | Mode::UnregisterAutoUpdate
    ) {
        return Ok(());
    }

    const VALUE_SETS: &[(&str, &[&str])] = &[
        ("ScanLevel", &["Default", "Quick", "Full", "Custom"]),
        ("CombinedScanUpdatePolicy", &["UpdateThenScan", "LocalScan"]),
        ("SignatureUpdateSource", &["Default", "UNC", "MMPC"]),
        (
            "DefenderCommand",
            &[
                "CheckExclusion",
                "ValidateMapsConnection",
                "TrustCheck",
                "ListDynamicSignatures",
                "ListCustomAsr",
                "DisplayEcsConnection",
                "ListQuarantine",
                "Osca",
                "CollectDiagnostics",
                "RestoreQuarantine",
                "RemoveDefinitions",
                "EnableAntivirus",
            ],
        ),
        ("DefinitionAction", &["All", "DynamicSignatures", "Engine"]),
    ];

    for (name, allowed_values) in VALUE_SETS {
        let Some((_, value)) = params
            .iter()
            .find(|(parameter, _)| parameter.eq_ignore_ascii_case(name))
        else {
            continue;
        };
        let Some(value) = value.as_deref() else {
            return Err(format!("-{name} 需要参数值。"));
        };
        if !allowed_values
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(value))
        {
            return Err(format!("{name} 必须是 {}。", allowed_values.join("、")));
        }
    }
    Ok(())
}

fn parse_mode_config_directory(
    params: &BTreeMap<String, Option<String>>,
    allowed_parameters: &[&str],
    mode: &str,
) -> Result<Option<PathBuf>, String> {
    if let Some(name) = params.keys().find(|name| {
        !allowed_parameters
            .iter()
            .any(|allowed| name.eq_ignore_ascii_case(allowed))
    }) {
        return Err(format!("{mode} 不支持参数 -{name}。"));
    }

    let matching = params
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("ConfigDirectory"))
        .collect::<Vec<_>>();
    if matching.len() > 1 {
        return Err("-ConfigDirectory 不能重复指定。".to_owned());
    }
    let Some((_, value)) = matching.first().copied() else {
        return Ok(None);
    };
    let Some(value) = value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Err("-ConfigDirectory 需要非空目录路径。".to_owned());
    };

    let expanded = expand_config_environment_variables(value);
    let supplied_path = PathBuf::from(expanded);
    let absolute_path = if supplied_path.is_absolute() {
        supplied_path
    } else {
        std::env::current_dir()
            .map_err(|error| format!("读取当前目录失败：{error}"))?
            .join(supplied_path)
    };
    let resolved_path = std::fs::canonicalize(&absolute_path).map_err(|error| {
        format!(
            "-ConfigDirectory 路径不存在或无法访问：{}；{error}",
            absolute_path.display()
        )
    })?;
    let metadata = std::fs::metadata(&resolved_path).map_err(|error| {
        format!(
            "读取 -ConfigDirectory 属性失败：{}；{error}",
            resolved_path.display()
        )
    })?;
    if !metadata.is_dir() {
        return Err(format!(
            "-ConfigDirectory 必须指向目录：{}",
            resolved_path.display()
        ));
    }
    Ok(Some(resolved_path))
}

fn expand_config_environment_variables(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find('%') {
        result.push_str(&remaining[..start]);
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find('%') else {
            result.push_str(&remaining[start..]);
            return result;
        };
        let variable = &after_start[..end];
        if variable.is_empty() {
            result.push_str("%%");
        } else if let Some(expanded) = std::env::var_os(variable) {
            result.push_str(&expanded.to_string_lossy());
        } else {
            result.push('%');
            result.push_str(variable);
            result.push('%');
        }
        remaining = &after_start[end + 1..];
    }
    result.push_str(remaining);
    result
}

fn run() -> Result<(), (u8, String)> {
    let raw_args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if raw_args
        .first()
        .is_some_and(|arg| arg == std::ffi::OsStr::new("--internal-yara-worker"))
    {
        return app_integration::run_yara_worker(&raw_args[1..]);
    }
    let args = raw_args
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if let Some(result) = android_usb_cli::handle(&args) {
        return result;
    }
    if let Some(result) = android_cleaner_cli::handle(&args) {
        return result;
    }
    if let Some(result) = windows_activation_cli::handle(&args) {
        return result;
    }
    if let Some(result) = defender_engine_cli::handle(&args) {
        return result;
    }
    if let Some(profile_args) = just_clean_c_drive_cli::extract_args(&args) {
        return just_clean_c_drive_cli::run(&profile_args);
    }
    if let Some(result) = kudu_global_cli::handle(&args) {
        return result;
    }
    if let Some(config_args) = extract_kudu_config_cli_args(&args) {
        return kudu_config_cli::run(&config_args);
    }
    if let Some(cve_args) = extract_kudu_cve_cli_args(&args) {
        return kudu_cve_cli::run(&cve_args);
    }
    if let Some(malware_args) = extract_kudu_malware_cli_args(&args) {
        return kudu_malware_cli::run(&malware_args);
    }
    if let Some(privacy_args) = extract_kudu_privacy_cli_args(&args) {
        return kudu_privacy_cli::run(&privacy_args);
    }
    if let Some(debloat_args) = extract_kudu_debloat_cli_args(&args) {
        return kudu_debloat_cli::run(&debloat_args);
    }
    if let Some(leftovers_args) = extract_kudu_leftovers_cli_args(&args) {
        return kudu_leftovers_cli::run(&leftovers_args);
    }
    if let Some(updates_args) = extract_kudu_updates_cli_args(&args) {
        return kudu_updates_cli::run(&updates_args);
    }
    if let Some(startup_args) = extract_kudu_startup_cli_args(&args) {
        return kudu_startup_cli::run(&startup_args);
    }
    if let Some(disk_args) = extract_kudu_disk_cli_args(&args) {
        return kudu_disk_cli::run(&disk_args);
    }
    if let Some(drivers_args) = extract_kudu_drivers_cli_args(&args) {
        return kudu_drivers_cli::run(&drivers_args);
    }
    if let Some(registry_args) = extract_kudu_registry_cli_args(&args) {
        return kudu_registry_cli::run(&registry_args);
    }
    if let Some(network_args) = extract_kudu_network_cli_args(&args) {
        return kudu_network_cli::run(&network_args);
    }
    if let Some(perf_args) = extract_kudu_perf_cli_args(&args) {
        return kudu_perf_cli::run(&perf_args);
    }
    if let Some(history_args) = extract_kudu_history_cli_args(&args) {
        return kudu_history_cli::run(&history_args);
    }
    if let Some(metrics_args) = extract_kudu_metrics_cli_args(&args) {
        return kudu_metrics_cli::run(&metrics_args);
    }
    if let Some(metrics_server_args) = extract_kudu_metrics_server_cli_args(&args) {
        return kudu_metrics_server_cli::run(&metrics_server_args);
    }
    if let Some(services_args) = extract_kudu_services_cli_args(&args) {
        return kudu_services_cli::run(&services_args);
    }
    if let Some(programs_args) = extract_kudu_programs_cli_args(&args) {
        return kudu_programs_cli::run(&programs_args);
    }
    if let Some(restore_point_args) = extract_kudu_restore_point_cli_args(&args) {
        return kudu_restore_point_cli::run(&restore_point_args);
    }
    if let Some(gpu_restart_args) = extract_kudu_gpu_restart_cli_args(&args) {
        return kudu_gpu_restart_cli::run(&gpu_restart_args);
    }
    if let Some(winre_status_args) = extract_kudu_winre_status_cli_args(&args) {
        return kudu_winre_status_cli::run(&winre_status_args);
    }
    let invocation = parse_args(args).map_err(|error| (2, error))?;
    validate_legacy_switch_values(&invocation.params).map_err(|error| (2, error))?;
    validate_legacy_validate_set_values(invocation.mode, &invocation.params)
        .map_err(|error| (2, error))?;
    let target_drive = invocation
        .params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("TargetDrive"))
        .and_then(|(_, value)| value.as_deref())
        .filter(|value| !value.trim().is_empty());
    if target_drive.is_some()
        && !matches!(invocation.mode, Mode::SoftwareMove | Mode::DataMigration)
    {
        return Err((
            2,
            "-TargetDrive 仅适用于 SoftwareMove 或 DataMigration 模式。".to_owned(),
        ));
    }
    if invocation.mode == Mode::SoftwareMove {
        let config_directory = parse_mode_config_directory(
            &invocation.params,
            &["TargetDrive", "ConfigDirectory"],
            "SoftwareMove",
        )
        .map_err(|error| (2, error))?;
        let target_drive =
            target_drive.ok_or_else(|| (2, "SoftwareMove 模式需要 -TargetDrive。".to_owned()))?;
        return run_software_move(target_drive, config_directory.as_deref());
    }
    if invocation.mode == Mode::PrepareMigration {
        return run_prepare_migration(&invocation.params);
    }
    if invocation.mode == Mode::Scan {
        return run_defender_scan(&invocation.params);
    }
    if invocation.mode == Mode::DefenderManage {
        return run_defender_management(&invocation.params);
    }
    if invocation.mode == Mode::ClamScan {
        return run_clamav_scan(&invocation.params);
    }
    if invocation.mode == Mode::CombinedScan {
        return run_combined_scan(&invocation.params);
    }
    if invocation.mode == Mode::RootkitDetect {
        return run_rootkit_detection_mode(&invocation.params);
    }
    if invocation.mode == Mode::HighResourceProcessCheck {
        return run_high_resource_process_check_mode(&invocation.params);
    }
    if invocation.mode == Mode::UpdateClamAVDatabase {
        return run_clamav_update(&invocation.params);
    }
    if invocation.mode == Mode::UpdateClamAVRuntime {
        return run_clamav_runtime_update(&invocation.params);
    }
    if invocation.mode == Mode::UpdateDefinitions {
        return run_definitions_update(&invocation.params);
    }
    if invocation.mode == Mode::PrepareReleaseAssets {
        return run_prepare_release_assets(&invocation.params);
    }
    if matches!(
        invocation.mode,
        Mode::RegisterAutoUpdate | Mode::UnregisterAutoUpdate
    ) {
        return auto_update_task_cli::run(invocation.mode, &invocation.params);
    }
    if invocation.mode == Mode::YaraXScan {
        return run_yarax_scan(&invocation.params);
    }
    if invocation.mode == Mode::UpdateYaraXRuntime {
        return run_yarax_maintenance(&invocation.params, true);
    }
    if invocation.mode == Mode::UpdateYaraXRules {
        return run_yarax_maintenance(&invocation.params, false);
    }
    if invocation.mode == Mode::UpdateDefenderSignatures {
        return run_defender_update(&invocation.params);
    }
    if invocation.mode == Mode::UpdateSoftware {
        return run_software_update(&invocation.params);
    }
    if invocation.mode == Mode::ApplyHostsUpdate {
        return hosts_update_cli::run(&invocation.params);
    }
    if invocation.mode == Mode::Win11Debloat {
        return run_win11_debloat(&invocation.params);
    }
    if invocation.mode == Mode::PrepareWin11Upgrade {
        return run_win11_compatibility_preflight(&invocation.params);
    }
    if invocation.mode == Mode::ApplyWin11UpgradeCompatibility {
        validate_win11_apply_authorization(&invocation.params).map_err(|error| (2, error))?;
        return run_win11_compatibility_apply();
    }
    if invocation.mode == Mode::RevertWin11UpgradeCompatibility {
        let run_id =
            validate_win11_revert_authorization(&invocation.params).map_err(|error| (2, error))?;
        return run_win11_compatibility_revert(&run_id);
    }
    if invocation.mode == Mode::ApplyMigration {
        let config_directory = parse_mode_config_directory(
            &invocation.params,
            &["Apply", "ConfirmationPhrase", "ConfigDirectory"],
            "ApplyMigration",
        )
        .map_err(|error| (2, error))?;
        validate_portable_migration_authorization(&invocation.params)
            .map_err(|error| (2, error))?;
        return run_portable_migration(config_directory.as_deref());
    }
    if invocation.mode == Mode::RevertMigration {
        let config_directory = parse_mode_config_directory(
            &invocation.params,
            &[
                "Apply",
                "ConfirmationPhrase",
                "ManifestPath",
                "ConfigDirectory",
            ],
            "RevertMigration",
        )
        .map_err(|error| (2, error))?;
        validate_portable_migration_restore_authorization(&invocation.params)
            .map_err(|error| (2, error))?;
        let manifest_path = invocation
            .params
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("ManifestPath"))
            .and_then(|(_, value)| value.as_deref())
            .ok_or_else(|| (2, "RevertMigration 模式需要 -ManifestPath。".to_owned()))?;
        let result = WindowsPortableMigrationExecutor
            .restore_with_config_directory(manifest_path, config_directory.as_deref());
        println!(
            "{}：{}；{}",
            if result.succeeded {
                "还原成功"
            } else {
                "还原失败"
            },
            result.name,
            result.message
        );
        return if result.succeeded {
            Ok(())
        } else {
            Err((2, result.message))
        };
    }
    if invocation.mode == Mode::DataMigration {
        const ALLOWED_PARAMETERS: &[&str] = &[
            "TargetDrive",
            "Apply",
            "ConfirmationPhrase",
            // The legacy script accepted this for every mode, but did not use it here.
            "ConfigDirectory",
        ];
        if invocation.params.keys().any(|name| {
            !ALLOWED_PARAMETERS
                .iter()
                .any(|allowed| name.eq_ignore_ascii_case(allowed))
        }) {
            return Err((2, "DataMigration 包含不支持的参数。".to_owned()));
        }
        let target_drive = target_drive.ok_or_else(|| {
            (
                2,
                "DataMigration 模式需要 -TargetDrive（例如 D:\\）。".to_owned(),
            )
        })?;
        let apply_requested = validate_data_migration_authorization(&invocation.params)
            .map_err(|error| (2, error))?;
        let audit = app_core::user_data_migration::UserDataMigrationProvider::run(
            &WindowsUserDataMigration,
            target_drive,
            apply_requested,
        )
        .map_err(|error| (2, error.to_string()))?;
        println!(
            "用户目录迁移{}：目标 {}；{} 个已知目录。{}",
            if apply_requested {
                "执行结果"
            } else {
                "预览"
            },
            audit.target_drive,
            audit.items.len(),
            if apply_requested {
                ""
            } else {
                "未执行文件或注册表写入。"
            }
        );
        let has_failure = audit.items.iter().any(|item| {
            item.status == app_core::user_data_migration::UserDataMigrationStatus::Failure
        });
        let has_partial = audit.items.iter().any(|item| {
            item.status == app_core::user_data_migration::UserDataMigrationStatus::Partial
        });
        for item in audit.items {
            println!(
                "{}：{}；{} 字节；源：{}；目标：{}。",
                item.label,
                item.status.as_str(),
                item.byte_count,
                redact_cli_path(&item.source_path),
                redact_cli_path(&item.target_path)
            );
            println!("  {}", item.message);
        }
        if has_failure {
            return Err((2, "一个或多个用户目录迁移步骤失败。".to_owned()));
        }
        if has_partial {
            return Err((
                1,
                "用户目录迁移部分完成；请检查各目录的执行结果。".to_owned(),
            ));
        }
        return Ok(());
    }
    if invocation.mode == Mode::Clean {
        let config_directory = parse_mode_config_directory(
            &invocation.params,
            &[
                "Apply",
                "ConfirmationPhrase",
                "EmptyRecycleBin",
                "ConfigDirectory",
            ],
            "Clean",
        )
        .map_err(|error| (2, error))?;
        let (apply_requested, empty_recycle_bin) =
            validate_clean_authorization(&invocation.params).map_err(|error| (2, error))?;
        return run_clean(
            apply_requested,
            empty_recycle_bin,
            config_directory.as_deref(),
        );
    }
    if invocation.mode == Mode::ScheduledCleanup {
        let (task_name, features, deletion_mode) =
            validate_scheduled_cleanup(&invocation.params).map_err(|error| (2, error))?;
        return run_scheduled_cleanup(&task_name, &features, deletion_mode);
    }
    if invocation.mode == Mode::ScheduledCleanupTasks {
        return run_scheduled_cleanup_tasks(&invocation.params);
    }
    if invocation.mode == Mode::RestoreCleanup {
        let authorized =
            validate_restore_authorization(&invocation.params).map_err(|error| (2, error))?;
        let _ = authorized;
        let manifest_path = invocation
            .params
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("ManifestPath"))
            .and_then(|(_, value)| value.as_deref())
            .ok_or_else(|| (2, "RestoreCleanup 模式需要 -ManifestPath。".to_owned()))?;
        return run_restore_cleanup(manifest_path);
    }
    if invocation.mode == Mode::Audit {
        let config_directory =
            parse_mode_config_directory(&invocation.params, &["ConfigDirectory"], "Audit")
                .map_err(|error| (2, error))?;
        let result = run_system_audit_with_config_directory(
            &WindowsPlatform,
            &WindowsSystemMetrics,
            &WindowsDefenderStatus,
            &WindowsVersion,
            &WindowsInstalledApplications,
            &WindowsCleanupAudit,
            config_directory.as_deref(),
        )
        .map_err(|error| (1, error.to_string()))?;
        if config_directory.is_some() {
            if let Some(error) = result.installed_applications.configuration_error.as_ref() {
                return Err((2, format!("MigrationAllowlist 配置无效：{error}")));
            }
            if let Some(error) = result.cleanup_audit.configuration_error.as_ref() {
                return Err((2, format!("CleanupPolicy 配置无效：{error}")));
            }
        }
        let report_paths = WindowsAuditReportWriter
            .write(&result)
            .map_err(|error| (1, error.to_string()))?;
        println!("{}", result.summary);
        println!("平台：{}", result.platform.name);
        for detail in result.details {
            println!("{detail}");
        }
        println!("JSON 报告：{}", report_paths.json_path);
        println!("Markdown 报告：{}", report_paths.markdown_path);
        println!("应用清单 CSV：{}", report_paths.applications_csv_path);
        return Ok(());
    }
    Err((
        2,
        format!(
            "Mode {} 尚未迁移；未执行任何旧版脚本或系统操作。",
            invocation.mode.as_str()
        ),
    ))
}

fn extract_kudu_startup_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "startup")
}

fn extract_kudu_config_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "config")
}

fn extract_kudu_cve_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "cve")
}

fn extract_kudu_malware_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "malware")
}

fn extract_kudu_disk_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "disk")
}

fn extract_kudu_drivers_cli_args(args: &[String]) -> Option<Vec<String>> {
    let command_args = extract_kudu_cli_command_args(args, "drivers")?;
    let subcommand = command_args.iter().find(|argument| {
        !matches!(
            argument.as_str(),
            "--all"
                | "--json"
                | "--verbose"
                | "--quiet"
                | "-q"
                | "--help"
                | "-h"
                | "--version"
                | "-v"
        )
    });
    matches!(
        subcommand.map(String::as_str),
        Some("scan" | "clean" | "check-updates" | "update" | "ignore" | "unignore")
    )
    .then_some(command_args)
}

fn extract_kudu_registry_cli_args(args: &[String]) -> Option<Vec<String>> {
    let command_args = extract_kudu_cli_command_args(args, "registry")?;
    let subcommand = command_args.iter().find(|argument| {
        !matches!(
            argument.as_str(),
            "--all"
                | "--include-cache-resets"
                | "--include-maintenance"
                | "--json"
                | "--verbose"
                | "--quiet"
                | "-q"
                | "--help"
                | "-h"
                | "--version"
                | "-v"
        )
    });
    matches!(subcommand.map(String::as_str), Some("scan" | "fix")).then_some(command_args)
}

fn extract_kudu_privacy_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "privacy")
}

fn extract_kudu_debloat_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "debloat")
}

fn extract_kudu_leftovers_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "leftovers")
}

fn extract_kudu_updates_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "updates")
}

fn extract_kudu_network_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "network")
}

fn extract_kudu_perf_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "perf")
}

fn extract_kudu_history_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "history")
}

fn extract_kudu_metrics_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "metrics")
}

fn extract_kudu_metrics_server_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "metrics-server")
}

fn extract_kudu_services_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "services")
}

fn extract_kudu_programs_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "programs")
}

fn extract_kudu_restore_point_cli_args(args: &[String]) -> Option<Vec<String>> {
    extract_kudu_cli_command_args(args, "restore-point")
}

fn extract_kudu_winre_status_cli_args(args: &[String]) -> Option<Vec<String>> {
    let command_args = extract_kudu_cli_command_args(args, "repair")?;
    (first_repair_subcommand(&command_args) == Some("winre-status")).then_some(command_args)
}

fn extract_kudu_gpu_restart_cli_args(args: &[String]) -> Option<Vec<String>> {
    let command_args = extract_kudu_cli_command_args(args, "repair")?;
    (first_repair_subcommand(&command_args) == Some("gpu-restart")).then_some(command_args)
}

fn first_repair_subcommand(args: &[String]) -> Option<&str> {
    args.iter()
        .find(|argument| {
            !matches!(
                argument.as_str(),
                "--json" | "--verbose" | "--quiet" | "-q" | "--help" | "-h" | "--version" | "-v"
            )
        })
        .map(String::as_str)
}

fn extract_kudu_cli_command_args(args: &[String], command: &str) -> Option<Vec<String>> {
    let cli_index = args.iter().position(|argument| argument == "--cli")?;
    let mut command_index = cli_index + 1;
    while args.get(command_index).is_some_and(|argument| {
        matches!(
            argument.as_str(),
            "--json"
                | "--verbose"
                | "--quiet"
                | "-q"
                | "--help"
                | "-h"
                | "--version"
                | "-v"
                | "--include-cache-resets"
                | "--include-maintenance"
        )
    }) {
        command_index += 1;
    }
    if args
        .get(command_index)
        .map_or(true, |argument| argument != command)
    {
        return None;
    }
    let mut startup_args = args[cli_index + 1..command_index].to_vec();
    startup_args.extend_from_slice(&args[command_index + 1..]);
    Some(startup_args)
}

fn run_win11_debloat(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let action = validate_win11_debloat_cli_params(params).map_err(|error| (2, error))?;
    if action.eq_ignore_ascii_case("RunDefaults") || action.eq_ignore_ascii_case("RunDefaultsLite")
    {
        let preset = if action.eq_ignore_ascii_case("RunDefaults") {
            "Default"
        } else {
            "DefaultLite"
        };
        let resources = app_platform_windows::WindowsWin11DebloatCatalog
            .load()
            .map_err(|error| (2, error.to_string()))?;
        let mut profile = app_core::win11_debloat::default_win11_debloat_profile(
            &resources.catalog,
            &resources.apps,
            &resources.defaults,
        );
        let include_default_apps = preset == "Default";
        if !include_default_apps {
            profile.selected_app_ids.clear();
        }
        let settings_json = app_core::win11_debloat::serialize_win11_debloat_default_settings(
            &profile,
            include_default_apps,
        )
        .map_err(|error| (2, error.to_string()))?;
        match app_platform_windows::WindowsWin11DebloatCatalog
            .save_last_used_settings(&settings_json, &resources)
        {
            Ok(path) => println!("最近设置已保存：{}", path.display()),
            Err(error) => println!("无法保存最近设置，仍可继续预览或操作：{error}"),
        }
        let mut menu_params = params.clone();
        menu_params.insert("Action".to_owned(), Some("Menu".to_owned()));
        menu_params.insert("ProfilePreset".to_owned(), Some(preset.to_owned()));
        println!("已载入 Win11Debloat {preset} 预设；请选择预览或单独确认后执行操作。\n");
        return run_win11_debloat_cli_menu(&menu_params);
    }
    if action.eq_ignore_ascii_case("RunSavedSettings") {
        let saved_settings = existing_win11_debloat_saved_settings_path()?;
        let mut menu_params = params.clone();
        menu_params.retain(|name, _| {
            !name.eq_ignore_ascii_case("ProfilePath") && !name.eq_ignore_ascii_case("Config")
        });
        menu_params.insert("Action".to_owned(), Some("Menu".to_owned()));
        menu_params.insert(
            "Config".to_owned(),
            Some(saved_settings.to_string_lossy().into_owned()),
        );
        println!("已载入最近保存的设置；请选择预览或单独确认后执行操作。\n");
        return run_win11_debloat_cli_menu(&menu_params);
    }
    if action.eq_ignore_ascii_case("Menu") {
        return run_win11_debloat_cli_menu(params);
    }
    let resources = app_platform_windows::WindowsWin11DebloatCatalog
        .load()
        .map_err(|error| (2, error.to_string()))?;
    if action.eq_ignore_ascii_case("ListBackups") {
        for entry in app_platform_windows::list_registry_backups(&resources)
            .map_err(|error| (2, error.to_string()))?
        {
            println!(
                "{}：{} 字节；目标：{}；功能：{}{}",
                entry.path.display(),
                entry.byte_count,
                entry.target.as_deref().unwrap_or("未知"),
                entry
                    .feature_count
                    .map(|count| count.to_string())
                    .unwrap_or_else(|| "未知".to_owned()),
                entry
                    .error
                    .map(|error| format!("；不可用：{error}"))
                    .unwrap_or_default()
            );
        }
        return Ok(());
    }
    if action.eq_ignore_ascii_case("PreviewRestore") || action.eq_ignore_ascii_case("Restore") {
        let backup_path = required_win11_debloat_param(params, "BackupPath")?;
        let backup = app_platform_windows::inspect_registry_backup(
            std::path::Path::new(backup_path),
            &resources,
        )
        .map_err(|error| (2, error.to_string()))?;
        let diff =
            app_platform_windows::preview_win11_debloat_registry_restore(&backup, &resources)
                .map_err(|error| (2, error.to_string()))?;
        let telemetry_tasks_applicable = backup
            .selected_features
            .iter()
            .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry"));
        if action.eq_ignore_ascii_case("PreviewRestore") {
            print_win11_debloat_restore_diff(&diff, telemetry_tasks_applicable);
            println!(
                "RestorePreviewHash：{}",
                win11_debloat_restore_preview_hash(&backup, &diff)
                    .map_err(|error| (2, error.to_string()))?
            );
            println!("只读检查结束：未还原注册表。");
            return Ok(());
        }
        let expected_hash = required_win11_debloat_param(params, "PreviewHash")?;
        let actual_hash = win11_debloat_restore_preview_hash(&backup, &diff)
            .map_err(|error| (2, error.to_string()))?;
        if !expected_hash.eq_ignore_ascii_case(&actual_hash) {
            return Err((
                2,
                "还原差异与 PreviewRestore 输出不一致；未写入注册表，请重新预览。".to_owned(),
            ));
        }
        print_win11_debloat_restore_diff(&diff, telemetry_tasks_applicable);
        let outcome =
            app_platform_windows::restore_win11_debloat_registry_backup(&backup, &resources)
                .map_err(|error| (2, error.to_string()))?;
        if !outcome.telemetry_tasks_applicable {
            println!("Win11Debloat 注册表备份还原完成。请检查上方差异和系统状态。");
        } else if outcome.telemetry_task_snapshot_available {
            println!(
                "Win11Debloat 注册表备份已还原；重新启用了原先启用且当前已禁用的遥测计划任务 {} 项。",
                outcome.telemetry_tasks_restored
            );
        } else {
            println!(
                "Win11Debloat 旧备份仅还原注册表；备份不含遥测计划任务原始状态，任务状态未恢复。"
            );
        }
        return Ok(());
    }
    if action.eq_ignore_ascii_case("DeleteBackup") {
        let backup_path = required_win11_debloat_param(params, "BackupPath")?;
        let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
        app_platform_windows::delete_registry_backup(
            std::path::Path::new(backup_path),
            confirmation,
        )
        .map_err(|error| (2, error.to_string()))?;
        println!("已删除 Win11Debloat 备份：{backup_path}");
        return Ok(());
    }

    if ["StartMenuClear", "StartMenuReplace", "StartMenuRestore"]
        .iter()
        .any(|supported| action.eq_ignore_ascii_case(supported))
    {
        let scope = match required_win11_debloat_param(params, "Scope")? {
            value if value.eq_ignore_ascii_case("CurrentUser") => {
                app_platform_windows::Win11DebloatStartMenuScope::CurrentUser
            }
            value if value.eq_ignore_ascii_case("AllUsers") => {
                app_platform_windows::Win11DebloatStartMenuScope::AllUsers
            }
            _ => {
                return Err((
                    2,
                    "开始菜单 Scope 仅支持 CurrentUser 或 AllUsers。".to_owned(),
                ))
            }
        };
        let operation = if action.eq_ignore_ascii_case("StartMenuRestore") {
            app_platform_windows::Win11DebloatStartMenuAction::RestoreLatest
        } else if action.eq_ignore_ascii_case("StartMenuReplace") {
            app_platform_windows::Win11DebloatStartMenuAction::Replace
        } else {
            app_platform_windows::Win11DebloatStartMenuAction::Clear
        };
        let profile = load_win11_debloat_cli_profile(params, &resources)?;
        let required_feature = match (scope, operation) {
            (
                app_platform_windows::Win11DebloatStartMenuScope::CurrentUser,
                app_platform_windows::Win11DebloatStartMenuAction::Clear,
            ) => "ClearStart",
            (
                app_platform_windows::Win11DebloatStartMenuScope::CurrentUser,
                app_platform_windows::Win11DebloatStartMenuAction::Replace,
            ) => "ReplaceStart",
            (
                app_platform_windows::Win11DebloatStartMenuScope::AllUsers,
                app_platform_windows::Win11DebloatStartMenuAction::Clear,
            ) => "ClearStartAllUsers",
            (
                app_platform_windows::Win11DebloatStartMenuScope::AllUsers,
                app_platform_windows::Win11DebloatStartMenuAction::Replace,
            ) => "ReplaceStartAllUsers",
            (_, app_platform_windows::Win11DebloatStartMenuAction::RestoreLatest) => "",
        };
        if !required_feature.is_empty()
            && !profile
                .feature_states
                .iter()
                .any(|(id, selected)| id.eq_ignore_ascii_case(required_feature) && *selected)
        {
            return Err((2, format!("配置没有启用 {required_feature} 功能。")));
        }
        let template = win11_debloat_param(params, "TemplatePath").map(std::path::Path::new);
        let results = app_platform_windows::apply_win11_debloat_start_menu(
            scope,
            operation,
            template,
            true,
            required_win11_debloat_param(params, "ConfirmationPhrase")?,
        )
        .map_err(|error| (2, error.to_string()))?;
        for result in &results {
            println!(
                "{}：{}；备份 {:?}；{}",
                result.profile,
                if result.succeeded { "成功" } else { "失败" },
                result.backup,
                result.message
            );
        }
        if results.iter().any(|result| !result.succeeded) {
            return Err((
                1,
                "开始菜单仅部分成功或全部失败；请检查逐用户结果。".to_owned(),
            ));
        }
        return Ok(());
    }

    let mut profile = load_win11_debloat_cli_profile(params, &resources)?;
    if action.eq_ignore_ascii_case("RemoveApps") {
        if let Some(selected_ids) = win11_debloat_param(params, "Apps") {
            let selected_ids = selected_ids
                .split(',')
                .map(str::trim)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            profile = app_core::win11_debloat::profile_with_win11_debloat_app_selection(
                &profile,
                &selected_ids,
                &resources.catalog,
                &resources.apps,
            )
            .map_err(|error| (2, error.to_string()))?;
        }
    }
    let operations = app_core::win11_debloat::build_win11_debloat_registry_preview(
        &profile,
        &resources.catalog,
        &resources.apps,
        &resources.registry_files,
    )
    .map_err(|error| (2, error.to_string()))?;
    if action.eq_ignore_ascii_case("Preview") {
        print_win11_debloat_profile_preview(&resources, &profile, &operations);
        return Ok(());
    }
    if action.eq_ignore_ascii_case("Backup") {
        let path = app_platform_windows::capture_and_save_registry_backup(&resources, &profile)
            .map_err(|error| (2, error.to_string()))?;
        println!(
            "Win11Debloat 注册表备份已创建：{}。该文件不包含应用安装包。",
            path.display()
        );
        return Ok(());
    }
    if action.eq_ignore_ascii_case("Apply") {
        let removal_app_ids = app_core::win11_debloat::selected_win11_debloat_app_ids_for_removal(
            &profile,
            &resources.apps,
        )
        .map_err(|error| (2, error.to_string()))?;
        if !removal_app_ids.is_empty()
            || profile
                .feature_states
                .get("RemoveApps")
                .copied()
                .unwrap_or(false)
            || profile.feature_states.get("Apps").copied().unwrap_or(false)
            || profile
                .feature_states
                .get("ForceRemoveEdge")
                .copied()
                .unwrap_or(false)
        {
            return Err((
                2,
                "配置还包含应用/Edge 移除选择；注册表 Apply 不会执行卸载，请分别使用 Action RemoveApps 或 ForceRemoveEdge。"
                    .to_owned(),
            ));
        }
        print_win11_debloat_profile_preview(&resources, &profile, &operations);
        let create_restore_point = profile
            .feature_states
            .get("CreateRestorePoint")
            .copied()
            .unwrap_or(false);
        if operations.is_empty() && !create_restore_point {
            return Err((2, "配置没有可应用的注册表操作或系统还原点动作。".to_owned()));
        }
        let telemetry_task_snapshot = if !operations.is_empty() {
            validate_win11_debloat_apply_backup(params, &resources, &profile, &operations)?
        } else {
            None
        };
        let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
        let registry_operations = operations
            .iter()
            .map(|planned| planned.operation.clone())
            .collect::<Vec<_>>();
        let selected_feature_ids = operations
            .iter()
            .map(|planned| planned.feature_id.clone())
            .collect::<Vec<_>>();
        app_platform_windows::apply_win11_debloat_registry_operations_with_telemetry(
            &registry_operations,
            &selected_feature_ids,
            telemetry_task_snapshot.as_deref(),
            create_restore_point,
            true,
            confirmation,
        )
        .map_err(|error| (2, error.to_string()))?;
        if profile.restart_explorer {
            app_platform_windows::restart_windows_explorer().map_err(|error| {
                (
                    2,
                    format!("注册表方案已应用，但 Explorer 重启失败：{error}"),
                )
            })?;
        }
        if registry_operations.is_empty() {
            println!(
                "Win11Debloat 系统还原点请求已完成。Windows 可能按系统频率规则复用当天现存还原点。"
            );
        } else {
            println!("Win11Debloat 注册表方案已应用；自动回滚快照在本次进程中已使用。请保留指定备份文件以便后续恢复。");
            if selected_feature_ids
                .iter()
                .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry"))
            {
                println!(
                    "DisableTelemetry 计划任务已按备份快照处理；原本禁用或缺失的任务保持原状。"
                );
            }
        }
        return Ok(());
    }
    if action.eq_ignore_ascii_case("RemoveApps") {
        if app_core::win11_debloat::selected_win11_debloat_app_ids_for_removal(
            &profile,
            &resources.apps,
        )
        .map_err(|error| (2, error.to_string()))?
        .is_empty()
        {
            return Err((2, "配置没有选择任何 Win11Debloat 应用。".to_owned()));
        }
        return run_win11_debloat_app_removal(&resources, &profile, params);
    }
    if action.eq_ignore_ascii_case("ForceRemoveEdge") {
        if !profile
            .feature_states
            .get("ForceRemoveEdge")
            .copied()
            .unwrap_or(false)
        {
            return Err((2, "配置没有启用 ForceRemoveEdge 功能。".to_owned()));
        }
        let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
        let result = app_platform_windows::force_remove_microsoft_edge(true, confirmation)
            .map_err(|error| (2, error.to_string()))?;
        println!("{result}");
        return Ok(());
    }
    if action.eq_ignore_ascii_case("RemoveWidgets") {
        if !profile
            .feature_states
            .get("DisableWidgets")
            .copied()
            .unwrap_or(false)
        {
            return Err((2, "配置没有启用 DisableWidgets 功能。".to_owned()));
        }
        let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
        let cancellation = app_core::cancellation::CancellationToken::default();
        software_update_cancel::install_console_cancellation_handler(cancellation.clone())
            .map_err(|error| (2, error))?;
        let results = app_platform_windows::remove_selected_win11_debloat_widgets(
            true,
            confirmation,
            &cancellation,
        )
        .map_err(|error| (2, error))?;
        for result in &results {
            println!(
                "{}：{}；{} 个包；{}",
                result.app_id,
                result.status.as_str(),
                result.removed_packages,
                result.message
            );
        }
        if results.iter().any(|result| {
            result.status == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Failed
        }) {
            return Err((
                1,
                "Widgets 组件移除部分或全部失败；请检查逐项结果。".to_owned(),
            ));
        }
        println!("已按当前用户范围处理 Widgets AppX。需要重新安装时请通过 Microsoft Store 或 Windows 修复功能处理。");
        return Ok(());
    }
    if action.eq_ignore_ascii_case("ApplyStoreSuggestions") {
        if !profile
            .feature_states
            .get("DisableStoreSearchSuggestions")
            .copied()
            .unwrap_or(false)
        {
            return Err((
                2,
                "配置没有启用 DisableStoreSearchSuggestions 功能。".to_owned(),
            ));
        }
        let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
        let state_path =
            app_platform_windows::apply_win11_debloat_store_suggestions(true, confirmation)
                .map_err(|error| (2, error.to_string()))?;
        println!(
            "已禁用当前用户 Store 搜索建议；ACL 恢复状态保存在：{}",
            state_path.display()
        );
        return Ok(());
    }
    if action.eq_ignore_ascii_case("RestoreStoreSuggestions") {
        let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
        app_platform_windows::restore_win11_debloat_store_suggestions(true, confirmation)
            .map_err(|error| (2, error.to_string()))?;
        println!("已还原当前用户 Store 数据库 ACL；Rust 创建的空占位文件已清理。");
        return Ok(());
    }
    if action.eq_ignore_ascii_case("EnableOptionalFeature")
        || action.eq_ignore_ascii_case("UndoOptionalFeature")
    {
        let feature_id = required_win11_debloat_param(params, "FeatureId")?;
        let enabling = action.eq_ignore_ascii_case("EnableOptionalFeature");
        if enabling
            && !profile
                .feature_states
                .iter()
                .any(|(id, selected)| id.eq_ignore_ascii_case(feature_id) && *selected)
        {
            return Err((2, format!("配置没有启用 {feature_id} 功能。")));
        }
        let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
        let cancellation = app_core::cancellation::CancellationToken::default();
        software_update_cancel::install_console_cancellation_handler(cancellation.clone())
            .map_err(|error| (2, error))?;
        let result = app_integration::run_win11_debloat_optional_feature(
            feature_id,
            enabling,
            true,
            confirmation,
            &cancellation,
        )
        .map_err(|error| (2, error.to_string()))?;
        for step in &result.steps {
            println!(
                "{} {}：{}；退出码 {:?}；需重启 {}",
                if step.enabling { "启用" } else { "禁用" },
                step.feature_name,
                if step.succeeded { "成功" } else { "失败" },
                step.exit_code,
                step.reboot_required
            );
            if !step.stdout.trim().is_empty() {
                println!("{}", step.stdout.trim());
            }
            if !step.stderr.trim().is_empty() {
                eprintln!("{}", step.stderr.trim());
            }
        }
        if result.cancelled {
            return Err((
                130,
                "Windows 可选功能操作已取消；已完成步骤不会自动回滚。请检查逐项 DISM 结果。"
                    .to_owned(),
            ));
        }
        if !result.succeeded() {
            return Err((
                1,
                "Windows 可选功能操作未全部成功；已完成步骤不会自动回滚，请检查逐项 DISM 结果。"
                    .to_owned(),
            ));
        }
        if result.steps.iter().any(|step| step.reboot_required) {
            println!("Windows 可选功能变更成功，但需要重新启动后生效。当前未自动重启。");
        }
        return Ok(());
    }
    Err((2, format!("不支持的 Win11Debloat Action：{action}。")))
}

fn existing_win11_debloat_saved_settings_path() -> Result<std::path::PathBuf, (u8, String)> {
    let path = app_platform_windows::WindowsWin11DebloatCatalog
        .last_used_settings_path()
        .map_err(|error| (2, error.to_string()))?;
    let metadata = std::fs::symlink_metadata(&path).map_err(|error| {
        (
            2,
            format!(
                "无法读取最近保存的 Win11Debloat 设置 {}：{error}",
                path.display()
            ),
        )
    })?;
    if !metadata.file_type().is_file()
        || metadata.len() > app_core::win11_debloat::MAX_WIN11_DEBLOAT_CONFIG_BYTES as u64
    {
        return Err((
            2,
            "最近保存的 Win11Debloat 设置必须是 4 MiB 内的普通文件。".to_owned(),
        ));
    }
    Ok(path)
}

fn run_win11_debloat_cli_menu(
    original_params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    use std::io::{self, Write};

    let mut selected_params = original_params.clone();
    loop {
        println!("\nWin11Debloat Rust CLI");
        println!("1) 预览配置（只读）");
        println!("2) 列出注册表备份（只读）");
        println!("3) 创建注册表备份");
        println!("4) 应用注册表配置");
        println!("5) 移除所选应用");
        println!("6) 预览注册表还原（只读）");
        println!("7) 还原注册表备份");
        println!("8) 删除注册表备份");
        println!("9) ForceRemoveEdge 强制卸载");
        println!("10) 移除 Widgets 应用");
        println!("11) 应用 Store 搜索建议 ACL");
        println!("12) 还原 Store 搜索建议 ACL");
        println!("13) 启用 Windows Sandbox / WSL");
        println!("14) 撤销 Windows Sandbox / WSL");
        println!("15) 清除开始菜单固定项");
        println!("16) 替换开始菜单布局");
        println!("17) 还原开始菜单布局");
        println!("18) 载入最近保存的设置");
        println!("0) 退出");
        print!("请选择：");
        io::stdout()
            .flush()
            .map_err(|error| (2, format!("无法显示 Win11Debloat 菜单：{error}")))?;
        let Some(selection) = read_win11_debloat_menu_input()? else {
            println!("输入已结束，退出菜单；未执行操作。");
            return Ok(());
        };
        if selection.trim() == "18" {
            let saved_settings = existing_win11_debloat_saved_settings_path()?;
            selected_params.retain(|name, _| {
                !name.eq_ignore_ascii_case("ProfilePath") && !name.eq_ignore_ascii_case("Config")
            });
            selected_params.insert(
                "Config".to_owned(),
                Some(saved_settings.to_string_lossy().into_owned()),
            );
            println!("已载入最近保存的设置；后续操作将使用此配置。\n");
            continue;
        }
        let selected_action = match selection.trim() {
            "1" => "Preview",
            "2" => "ListBackups",
            "3" => "Backup",
            "4" => "Apply",
            "5" => "RemoveApps",
            "6" => "PreviewRestore",
            "7" => "Restore",
            "8" => "DeleteBackup",
            "9" => "ForceRemoveEdge",
            "10" => "RemoveWidgets",
            "11" => "ApplyStoreSuggestions",
            "12" => "RestoreStoreSuggestions",
            "13" => "EnableOptionalFeature",
            "14" => "UndoOptionalFeature",
            "15" => "StartMenuClear",
            "16" => "StartMenuReplace",
            "17" => "StartMenuRestore",
            "0" => {
                println!("已退出 Win11Debloat 菜单。");
                return Ok(());
            }
            _ => {
                println!("选项无效，请输入 0 至 18。");
                continue;
            }
        };
        let mut action_params = BTreeMap::new();
        action_params.insert("Action".to_owned(), Some(selected_action.to_owned()));
        if [
            "Preview",
            "Backup",
            "Apply",
            "RemoveApps",
            "ForceRemoveEdge",
            "RemoveWidgets",
            "ApplyStoreSuggestions",
            "EnableOptionalFeature",
            "UndoOptionalFeature",
            "StartMenuClear",
            "StartMenuReplace",
        ]
        .iter()
        .any(|candidate| selected_action.eq_ignore_ascii_case(candidate))
        {
            for name in ["Config", "ProfilePath", "ProfilePreset"] {
                if let Some((key, value)) = selected_params
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                {
                    action_params.insert(key.clone(), value.clone());
                }
            }
        }
        let profile_action = [
            "Backup",
            "Apply",
            "ForceRemoveEdge",
            "RemoveWidgets",
            "ApplyStoreSuggestions",
            "EnableOptionalFeature",
            "UndoOptionalFeature",
            "StartMenuClear",
            "StartMenuReplace",
        ]
        .iter()
        .any(|candidate| selected_action.eq_ignore_ascii_case(candidate));
        if profile_action
            && win11_debloat_profile_path(&action_params)
                .map_err(|(_, error)| (2, error))?
                .is_none()
            && win11_debloat_param(&action_params, "ProfilePreset").is_none()
        {
            let Some(profile_path) = prompt_win11_debloat_menu_value(
                "输入 Rust profile JSON 路径（留空取消；旧版 Config 请用 -Config 参数启动菜单）：",
            )?
            else {
                println!("已取消；未执行操作。");
                continue;
            };
            action_params.insert("ProfilePath".to_owned(), Some(profile_path));
        }
        if selected_action.eq_ignore_ascii_case("Apply") {
            let Some(backup_path) =
                prompt_win11_debloat_menu_value("输入同一配置的注册表备份路径（留空取消）：")?
            else {
                println!("已取消；未应用注册表配置。");
                continue;
            };
            action_params.insert("BackupPath".to_owned(), Some(backup_path));
        }
        if selected_action.eq_ignore_ascii_case("RemoveApps") {
            if win11_debloat_param(&action_params, "AppRemovalTarget").is_none() {
                let Some(scope) = prompt_win11_debloat_menu_value(
                    "AppX 移除范围：输入 AllUsers 或 CurrentUser（留空取消；默认语义为 AllUsers）：",
                )?
                else {
                    println!("已取消应用范围选择；未启动卸载。");
                    continue;
                };
                if !["AllUsers", "CurrentUser"]
                    .iter()
                    .any(|supported| scope.eq_ignore_ascii_case(supported))
                {
                    println!("范围无效；请输入 AllUsers 或 CurrentUser。未启动卸载。");
                    continue;
                }
                action_params.insert("AppRemovalTarget".to_owned(), Some(scope));
            }
            let resources = app_platform_windows::WindowsWin11DebloatCatalog
                .load()
                .map_err(|error| (2, error.to_string()))?;
            let profile = load_win11_debloat_cli_profile(&action_params, &resources)?;
            let Some(selected_ids) = prompt_win11_debloat_app_selection(&resources.apps, &profile)?
            else {
                println!("已取消应用选择；未启动卸载。");
                continue;
            };
            let target =
                win11_debloat_param(&action_params, "AppRemovalTarget").unwrap_or("AllUsers");
            println!("将提交到 {target} AppX 范围的应用（WinGet 仍按当前用户 scope 卸载）：");
            for app in &resources.apps.apps {
                if app
                    .app_ids
                    .iter()
                    .any(|app_id| selected_ids.contains(app_id))
                {
                    println!(
                        "  {}（{}；建议：{}）",
                        app.friendly_name,
                        app.removal_method,
                        win11_debloat_recommendation_label(&app.recommendation)
                    );
                    if app.recommendation == "unsafe" {
                        println!("    高风险应用：请确认移除不会影响命令行或系统功能。");
                    }
                }
            }
            action_params.insert("Apps".to_owned(), Some(selected_ids.join(",")));
        }
        if selected_action.eq_ignore_ascii_case("EnableOptionalFeature")
            || selected_action.eq_ignore_ascii_case("UndoOptionalFeature")
        {
            let Some(feature_id) = prompt_win11_debloat_menu_value(
                "输入 EnableWindowsSandbox 或 EnableWindowsSubsystemForLinux：",
            )?
            else {
                println!("已取消；未执行 Windows 可选功能操作。");
                continue;
            };
            action_params.insert("FeatureId".to_owned(), Some(feature_id));
        }
        if ["StartMenuClear", "StartMenuReplace", "StartMenuRestore"]
            .iter()
            .any(|candidate| selected_action.eq_ignore_ascii_case(candidate))
        {
            let Some(scope) =
                prompt_win11_debloat_menu_value("范围 CurrentUser 或 AllUsers（留空取消）：")?
            else {
                println!("已取消；未执行开始菜单操作。");
                continue;
            };
            action_params.insert("Scope".to_owned(), Some(scope));
            if selected_action.eq_ignore_ascii_case("StartMenuReplace") {
                let Some(template) =
                    prompt_win11_debloat_menu_value("输入 .bin 模板路径（留空取消）：")?
                else {
                    println!("已取消；未替换开始菜单布局。");
                    continue;
                };
                action_params.insert("TemplatePath".to_owned(), Some(template));
            }
        }
        if ["PreviewRestore", "Restore", "DeleteBackup"]
            .iter()
            .any(|candidate| selected_action.eq_ignore_ascii_case(candidate))
        {
            let Some(backup_path) =
                prompt_win11_debloat_menu_value("输入备份文件路径（留空取消）：")?
            else {
                println!("已取消；未执行操作。");
                continue;
            };
            action_params.insert("BackupPath".to_owned(), Some(backup_path));
        }
        if selected_action.eq_ignore_ascii_case("Restore") {
            println!("即将先显示只读还原预览；请核对差异和哈希后再继续。");
            let mut preview_params = action_params.clone();
            preview_params.insert("Action".to_owned(), Some("PreviewRestore".to_owned()));
            run_win11_debloat(&preview_params)?;
            println!("请从上方复制 RestorePreviewHash，再输入该 64 位值继续：");
            let Some(preview_hash) = prompt_win11_debloat_menu_value("预览哈希（留空取消）：")?
            else {
                println!("已取消还原；未写入注册表。");
                continue;
            };
            action_params.insert("PreviewHash".to_owned(), Some(preview_hash));
        }
        let is_mutating = !["Preview", "ListBackups", "PreviewRestore"]
            .iter()
            .any(|candidate| selected_action.eq_ignore_ascii_case(candidate));
        if is_mutating {
            print_win11_debloat_menu_warning(selected_action, &action_params);
            let expected = win11_debloat_confirmation_for_action(selected_action, &action_params)
                .ok_or_else(|| (2, "无法确定该动作的确认短语。".to_owned()))?;
            println!("此操作会更改系统状态。要继续，必须准确输入确认短语：{expected}");
            let Some(confirmation) = prompt_win11_debloat_menu_value("确认短语（留空取消）：")?
            else {
                println!("已取消；未执行操作。");
                continue;
            };
            action_params.insert("Apply".to_owned(), None);
            action_params.insert("ConfirmationPhrase".to_owned(), Some(confirmation));
        }
        return run_win11_debloat(&action_params);
    }
}

fn print_win11_debloat_menu_warning(action: &str, params: &BTreeMap<String, Option<String>>) {
    if action.eq_ignore_ascii_case("ForceRemoveEdge") {
        println!("危险操作：Edge 本体卸载不可由注册表备份还原，可能影响 Windows 功能和依赖 WebView 的应用；执行器必须先成功创建系统还原点。" );
    } else if action.eq_ignore_ascii_case("RemoveWidgets") {
        println!("此操作会移除当前用户 Widgets AppX 包，不能由注册表备份恢复；重新安装需使用 Microsoft Store 或 Windows 修复功能。" );
    } else if action.eq_ignore_ascii_case("ApplyStoreSuggestions") {
        println!("此操作会限制当前用户 Store 数据库 ACL，可能影响 Microsoft Store 访问；Rust 会保存恢复状态，外部改动后拒绝覆盖。" );
    } else if action.eq_ignore_ascii_case("RestoreStoreSuggestions") {
        println!("仅当数据库 ACL 与 Rust 上次应用状态匹配时才会恢复，避免覆盖外部权限更改。");
    } else if action.eq_ignore_ascii_case("EnableOptionalFeature")
        || action.eq_ignore_ascii_case("UndoOptionalFeature")
    {
        println!("Windows 可选功能变更不会自动重启；如果 DISM 结果要求重启，需由你另行安排。");
    } else if ["StartMenuClear", "StartMenuReplace", "StartMenuRestore"]
        .iter()
        .any(|candidate| action.eq_ignore_ascii_case(candidate))
    {
        let scope = win11_debloat_param(params, "Scope").unwrap_or("未知范围");
        println!(
            "此操作会更改 {scope} 用户的开始菜单布局；执行器会先保留安全备份，逐用户报告失败。"
        );
    } else if action.eq_ignore_ascii_case("Restore") {
        println!("还原会按预览哈希重新核对注册表差异；执行前请确认上方的差异清单。");
    } else if action.eq_ignore_ascii_case("DeleteBackup") {
        println!("此操作会永久删除所选本机注册表备份文件。");
    } else if action.eq_ignore_ascii_case("RemoveApps") {
        let target = win11_debloat_param(params, "AppRemovalTarget").unwrap_or("AllUsers");
        println!("AppX 处置目标为 {target}；WinGet 使用当前用户 scope，传统 Win32 应用不会由注册表备份恢复。");
    }
}

fn prompt_win11_debloat_app_selection(
    apps: &app_core::win11_debloat::Win11DebloatAppCatalog,
    profile: &app_core::win11_debloat::Win11DebloatProfile,
) -> Result<Option<Vec<String>>, (u8, String)> {
    let selected =
        app_core::win11_debloat::selected_win11_debloat_app_ids_for_removal(profile, apps)
            .map_err(|error| (2, error.to_string()))?;
    let filter_input =
        prompt_win11_debloat_menu_value("仅显示已安装应用？输入 y 启用，n 显示全部（默认 n）：")?;
    let mut visible_indices = (0..apps.apps.len()).collect::<Vec<_>>();
    if filter_input
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("y"))
    {
        let appx_names = app_platform_windows::list_current_user_win11_debloat_appx_names()
            .map_err(|error| (2, error))?;
        let winget_ids = app_integration::list_installed_win11_debloat_winget_ids(
            &app_core::cancellation::CancellationToken::default(),
        )
        .map_err(|error| (2, error))?;
        if winget_ids.is_none() {
            println!("未检测到 WinGet；筛选结果仅依据当前用户 AppX 清单。");
        }
        let installed = app_core::win11_debloat::installed_win11_debloat_app_indices(
            apps,
            &appx_names,
            &winget_ids.unwrap_or_default(),
        );
        visible_indices = installed.into_iter().collect();
    } else if filter_input
        .as_deref()
        .is_some_and(|value| !value.eq_ignore_ascii_case("n"))
    {
        return Err((2, "请输入 y 或 n。".to_owned()));
    }
    let search_input =
        prompt_win11_debloat_menu_value("搜索应用名称、AppId 或说明（留空显示全部可见应用）：")?;
    if let Some(query) = search_input
        .as_deref()
        .filter(|query| !query.trim().is_empty())
    {
        visible_indices.retain(|index| {
            app_core::win11_debloat::win11_debloat_app_matches_search(&apps.apps[*index], query)
        });
    }
    println!("搜索后可见 {} 个应用。", visible_indices.len());
    println!("应用选择器：输入可见编号（逗号分隔）以替换当前选择；留空取消。");
    for (display_index, app_index) in visible_indices.iter().enumerate() {
        let app = &apps.apps[*app_index];
        let checked = app.app_ids.iter().all(|app_id| selected.contains(app_id));
        println!(
            "{:>3}) [{}] {}（{}；建议：{}）{}",
            display_index + 1,
            if checked { "x" } else { " " },
            app.friendly_name,
            app.removal_method,
            win11_debloat_recommendation_label(&app.recommendation),
            if app.description.trim().is_empty() {
                String::new()
            } else {
                format!("；{}", app.description)
            }
        );
    }
    let Some(input) = prompt_win11_debloat_menu_value("所选编号：")? else {
        return Ok(None);
    };
    parse_win11_debloat_app_selection_for_indices(&input, apps, &visible_indices)
        .map(Some)
        .map_err(|error| (2, error))
}

fn win11_debloat_recommendation_label(recommendation: &str) -> &'static str {
    match recommendation {
        "safe" => "安全",
        "optional" => "可选",
        "unsafe" => "高风险",
        _ => "未知",
    }
}

#[cfg(test)]
fn parse_win11_debloat_app_selection(
    input: &str,
    apps: &app_core::win11_debloat::Win11DebloatAppCatalog,
) -> Result<Vec<String>, String> {
    parse_win11_debloat_app_selection_for_indices(
        input,
        apps,
        &(0..apps.apps.len()).collect::<Vec<_>>(),
    )
}

fn parse_win11_debloat_app_selection_for_indices(
    input: &str,
    apps: &app_core::win11_debloat::Win11DebloatAppCatalog,
    visible_indices: &[usize],
) -> Result<Vec<String>, String> {
    if input.trim().is_empty() {
        return Err("应用选择不能为空。".to_owned());
    }
    let mut indices = std::collections::BTreeSet::new();
    for value in input.split(',') {
        let index = value
            .trim()
            .parse::<usize>()
            .map_err(|_| format!("应用编号无效：{value}。"))?;
        if index == 0 || index > visible_indices.len() {
            return Err(format!("应用编号超出范围：{index}。"));
        }
        if !indices.insert(index - 1) {
            return Err(format!("应用编号重复：{index}。"));
        }
    }
    Ok(indices
        .into_iter()
        .flat_map(|index| apps.apps[visible_indices[index]].app_ids.iter().cloned())
        .collect())
}

fn prompt_win11_debloat_menu_value(prompt: &str) -> Result<Option<String>, (u8, String)> {
    use std::io::{self, Write};

    print!("{prompt}");
    io::stdout()
        .flush()
        .map_err(|error| (2, format!("无法显示 Win11Debloat 输入提示：{error}")))?;
    let Some(value) = read_win11_debloat_menu_input()? else {
        return Ok(None);
    };
    if value.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(value.trim().to_owned()))
    }
}

fn read_win11_debloat_menu_input() -> Result<Option<String>, (u8, String)> {
    let mut input = String::new();
    match std::io::stdin().read_line(&mut input) {
        Ok(0) => Ok(None),
        Ok(_) => Ok(Some(input)),
        Err(error) => Err((2, format!("读取 Win11Debloat 菜单输入失败：{error}"))),
    }
}

fn load_win11_debloat_cli_profile(
    params: &BTreeMap<String, Option<String>>,
    resources: &app_platform_windows::Win11DebloatResources,
) -> Result<app_core::win11_debloat::Win11DebloatProfile, (u8, String)> {
    let profile_path = win11_debloat_profile_path(params)?;
    if profile_path.is_none() {
        let mut profile = app_core::win11_debloat::default_win11_debloat_profile(
            &resources.catalog,
            &resources.apps,
            &resources.defaults,
        );
        if win11_debloat_param(params, "ProfilePreset")
            .is_some_and(|preset| preset.eq_ignore_ascii_case("DefaultLite"))
        {
            profile.selected_app_ids.clear();
        }
        return Ok(profile);
    }
    let path = profile_path.ok_or_else(|| {
        (
            2,
            "Win11Debloat profile 路径状态无效；未加载配置。".to_owned(),
        )
    })?;
    let path = std::path::Path::new(path);
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| (2, format!("读取 Win11Debloat 配置文件失败：{error}")))?;
    if !metadata.file_type().is_file()
        || metadata.len() > app_core::win11_debloat::MAX_WIN11_DEBLOAT_CONFIG_BYTES as u64
    {
        return Err((2, "Win11Debloat 配置必须是 4 MiB 内的普通文件。".to_owned()));
    }
    let json = std::fs::read_to_string(path)
        .map_err(|error| (2, format!("读取 Win11Debloat 配置失败：{error}")))?;
    app_core::win11_debloat::parse_win11_debloat_config_profile(
        &json,
        &resources.catalog,
        &resources.apps,
    )
    .map_err(|error| (2, error.to_string()))
}

fn win11_debloat_profile_path(
    params: &BTreeMap<String, Option<String>>,
) -> Result<Option<&str>, (u8, String)> {
    let paths = params
        .iter()
        .filter(|(name, _)| {
            name.eq_ignore_ascii_case("ProfilePath") || name.eq_ignore_ascii_case("Config")
        })
        .collect::<Vec<_>>();
    if paths.len() > 1 {
        return Err((2, "-Config 与 -ProfilePath 不能同时指定。".to_owned()));
    }
    Ok(paths.first().and_then(|(_, value)| value.as_deref()))
}

fn required_win11_debloat_param<'a>(
    params: &'a BTreeMap<String, Option<String>>,
    key: &str,
) -> Result<&'a str, (u8, String)> {
    params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .and_then(|(_, value)| value.as_deref())
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| (2, format!("Win11Debloat 需要有效的 -{key}。")))
}

fn validate_win11_debloat_apply_backup(
    params: &BTreeMap<String, Option<String>>,
    resources: &app_platform_windows::Win11DebloatResources,
    profile: &app_core::win11_debloat::Win11DebloatProfile,
    operations: &[app_core::win11_debloat::Win11DebloatPlannedRegistryOperation],
) -> Result<
    Option<Vec<app_core::win11_debloat_telemetry_tasks::Win11DebloatTelemetryTaskSnapshot>>,
    (u8, String),
> {
    let backup_path = required_win11_debloat_param(params, "BackupPath")?;
    let backup =
        app_platform_windows::inspect_registry_backup(std::path::Path::new(backup_path), resources)
            .map_err(|error| (2, error.to_string()))?;
    let username = std::env::var("USERNAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| {
            (
                2,
                "无法确认当前 Windows 用户，拒绝应用注册表方案。".to_owned(),
            )
        })?;
    let computer_name = std::env::var("COMPUTERNAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| (2, "无法确认计算机名，拒绝应用注册表方案。".to_owned()))?;
    if !backup
        .target
        .eq_ignore_ascii_case(&format!("CurrentUser:{username}"))
        || !backup.computer_name.eq_ignore_ascii_case(&computer_name)
        || !validate_win11_debloat_backup_feature_set(&backup, operations)
    {
        return Err((
            2,
            "指定备份的设备、用户或功能集合与当前方案不一致，拒绝应用。".to_owned(),
        ));
    }
    let selected_by_profile = profile
        .feature_states
        .get("DisableTelemetry")
        .copied()
        .unwrap_or(false);
    let selected_by_operations = operations.iter().any(|operation| {
        operation
            .feature_id
            .eq_ignore_ascii_case("DisableTelemetry")
    });
    if selected_by_profile != selected_by_operations {
        return Err((
            2,
            "DisableTelemetry 配置与注册表操作计划不一致，拒绝应用。".to_owned(),
        ));
    }
    let telemetry_task_snapshot = if selected_by_profile {
        let snapshot = backup.telemetry_task_states.ok_or_else(|| {
            (
                2,
                "DisableTelemetry 备份没有计划任务原始状态；请创建新备份后再应用。".to_owned(),
            )
        })?;
        app_core::win11_debloat_telemetry_tasks::validate_win11_debloat_telemetry_task_snapshot(
            &snapshot,
        )
        .map_err(|error| (2, error.to_string()))?;
        Some(snapshot)
    } else {
        None
    };
    let features_without_operations = resources
        .catalog
        .features
        .iter()
        .filter(|feature| {
            profile
                .feature_states
                .get(&feature.id)
                .copied()
                .unwrap_or(false)
                && feature.id != "CreateRestorePoint"
                && feature.id != "DisableWidgets"
                && feature.id != "DisableStoreSearchSuggestions"
                && feature.id != "EnableWindowsSandbox"
                && feature.id != "EnableWindowsSubsystemForLinux"
                && feature.id != "RemoveApps"
                && feature.id != "Apps"
                && feature.id != "RemoveGamingApps"
                && feature.id != "RemoveHPApps"
                && feature.id != "ForceRemoveEdge"
                && feature.id != "ClearStart"
                && feature.id != "ClearStartAllUsers"
                && feature.id != "ReplaceStart"
                && feature.id != "ReplaceStartAllUsers"
                && !operations
                    .iter()
                    .any(|operation| operation.feature_id == feature.id)
        })
        .map(|feature| feature.label.as_str())
        .collect::<Vec<_>>();
    if !features_without_operations.is_empty() {
        return Err((
            2,
            format!(
                "配置包含尚无 Rust 注册表执行器的功能：{}。",
                features_without_operations.join("、")
            ),
        ));
    }
    Ok(telemetry_task_snapshot)
}

fn run_win11_debloat_app_removal(
    resources: &app_platform_windows::Win11DebloatResources,
    profile: &app_core::win11_debloat::Win11DebloatProfile,
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    let selected_app_ids = app_core::win11_debloat::selected_win11_debloat_app_ids_for_removal(
        profile,
        &resources.apps,
    )
    .map_err(|error| (2, error.to_string()))?;
    let appx_ids = resources
        .apps
        .apps
        .iter()
        .filter(|app| app.removal_method == "Appx")
        .flat_map(|app| {
            app.app_ids
                .iter()
                .filter(|app_id| selected_app_ids.contains(*app_id))
                .cloned()
        })
        .collect::<Vec<_>>();
    let winget_ids = resources
        .apps
        .apps
        .iter()
        .filter(|app| app.removal_method == "WinGet")
        .flat_map(|app| {
            app.app_ids
                .iter()
                .filter(|app_id| selected_app_ids.contains(*app_id))
                .cloned()
        })
        .collect::<Vec<_>>();
    let confirmation = required_win11_debloat_param(params, "ConfirmationPhrase")?;
    let default_target = match profile.app_removal_scope {
        app_core::win11_debloat::Win11DebloatAppRemovalScope::AllUsers => "AllUsers",
        app_core::win11_debloat::Win11DebloatAppRemovalScope::CurrentUser => "CurrentUser",
    };
    let appx_scope = match win11_debloat_param(params, "AppRemovalTarget").unwrap_or(default_target)
    {
        value if value.eq_ignore_ascii_case("CurrentUser") => {
            app_platform_windows::Win11DebloatAppRemovalScope::CurrentUser
        }
        value if value.eq_ignore_ascii_case("AllUsers") => {
            app_platform_windows::Win11DebloatAppRemovalScope::AllUsers
        }
        _ => {
            return Err((
                2,
                "AppRemovalTarget 仅支持 CurrentUser 或 AllUsers。".to_owned(),
            ))
        }
    };
    let cancellation = app_core::cancellation::CancellationToken::default();
    software_update_cancel::install_console_cancellation_handler(cancellation.clone())
        .map_err(|error| (2, error))?;
    let mut results = Vec::new();
    if !appx_ids.is_empty() {
        results.extend(
            app_platform_windows::remove_selected_win11_debloat_appx_apps_for_scope(
                &appx_ids,
                appx_scope,
                true,
                confirmation,
                &cancellation,
            )
            .map_err(|error| (2, error.to_string()))?,
        );
    }
    if !winget_ids.is_empty() {
        results.extend(
            app_integration::remove_selected_win11_debloat_winget_apps(
                &winget_ids,
                true,
                confirmation,
                &cancellation,
            )
            .map_err(|error| (2, error))?,
        );
    }
    let mut edge_force_remove_result = None;
    if app_core::win11_debloat::win11_debloat_edge_force_remove_pending(&results) {
        use std::io::{self, Write};
        print!("WinGet 无法卸载 Microsoft Edge。是否继续强制卸载？这不可通过注册表备份还原，且可能影响 Windows 功能。(y/n): ");
        io::stdout()
            .flush()
            .map_err(|error| (2, format!("无法显示 Edge 卸载确认提示：{error}")))?;
        let mut answer = String::new();
        io::stdin()
            .read_line(&mut answer)
            .map_err(|error| (2, format!("无法读取 Edge 卸载确认：{error}")))?;
        if answer.trim().eq_ignore_ascii_case("y") {
            match app_platform_windows::force_remove_microsoft_edge(
                true,
                app_platform_windows::WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION,
            ) {
                Ok(message) => {
                    for result in &mut results {
                        if app_core::win11_debloat::win11_debloat_edge_force_remove_pending(
                            std::slice::from_ref(result),
                        ) {
                            result.status =
                                app_core::win11_debloat::Win11DebloatAppRemovalStatus::Removed;
                            result.removed_packages = 1;
                            result.message = format!(
                                "WinGet 卸载未完成；经交互确认通过 Edge 强制卸载器移除。{message}"
                            );
                        }
                    }
                    edge_force_remove_result = Some(message);
                }
                Err(error) => {
                    edge_force_remove_result = Some(format!("强制卸载失败：{error}"));
                }
            }
        } else {
            edge_force_remove_result = Some("用户未确认强制卸载；保留 Edge。".to_owned());
        }
    }
    let has_failure = results.iter().any(|result| {
        result.status == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Failed
    });
    let has_cancelled = results.iter().any(|result| {
        result.status == app_core::win11_debloat::Win11DebloatAppRemovalStatus::Cancelled
    });
    for result in results {
        println!(
            "{}：{}；{} 个包；{}",
            result.app_id,
            result.status.as_str(),
            result.removed_packages,
            result.message
        );
    }
    if let Some(message) = edge_force_remove_result {
        println!("Edge 后续处置：{message}");
    }
    if has_failure {
        return Err((
            1,
            "Win11Debloat 应用移除部分或全部失败；请检查逐项结果。".to_owned(),
        ));
    }
    if has_cancelled {
        return Err((
            1,
            "Win11Debloat 应用移除已停止；已启动的第三方卸载器可能仍在运行。".to_owned(),
        ));
    }
    Ok(())
}

fn print_win11_debloat_profile_preview(
    resources: &app_platform_windows::Win11DebloatResources,
    profile: &app_core::win11_debloat::Win11DebloatProfile,
    operations: &[app_core::win11_debloat::Win11DebloatPlannedRegistryOperation],
) {
    let removal_app_count = app_core::win11_debloat::selected_win11_debloat_app_ids_for_removal(
        profile,
        &resources.apps,
    )
    .map(|ids| ids.len())
    .unwrap_or(profile.selected_app_ids.len());
    let feature_names = resources
        .catalog
        .features
        .iter()
        .filter(|feature| {
            profile
                .feature_states
                .get(&feature.id)
                .copied()
                .unwrap_or(false)
        })
        .map(|feature| feature.label.as_str())
        .collect::<Vec<_>>();
    let features_without_registry_operations = resources
        .catalog
        .features
        .iter()
        .filter(|feature| {
            profile
                .feature_states
                .get(&feature.id)
                .copied()
                .unwrap_or(false)
        })
        .filter(|feature| {
            feature.id != "CreateRestorePoint"
                && feature.id != "DisableWidgets"
                && feature.id != "DisableStoreSearchSuggestions"
                && feature.id != "EnableWindowsSandbox"
                && feature.id != "EnableWindowsSubsystemForLinux"
                && feature.id != "RemoveApps"
                && feature.id != "Apps"
                && feature.id != "RemoveGamingApps"
                && feature.id != "RemoveHPApps"
                && feature.id != "ForceRemoveEdge"
                && !operations
                    .iter()
                    .any(|planned| planned.feature_id == feature.id)
        })
        .map(|feature| feature.label.as_str())
        .collect::<Vec<_>>();
    println!("Win11Debloat 只读预览：未写入注册表或移除应用。");
    println!(
        "已启用功能：{}；注册表操作：{}；所选应用：{}。",
        feature_names.len(),
        operations.len(),
        removal_app_count
    );
    if profile.restart_explorer {
        println!(
            "  Explorer：注册表 Apply 成功后会重启当前 Windows 会话的 Explorer。Preview 不会重启。"
        );
    }
    for feature in feature_names {
        println!("  功能：{feature}");
    }
    if profile
        .feature_states
        .get("CreateRestorePoint")
        .copied()
        .unwrap_or(false)
    {
        println!("  系统还原点：已列入 Apply 执行计划；Preview 不会创建还原点。");
    }
    if profile
        .feature_states
        .get("DisableWidgets")
        .copied()
        .unwrap_or(false)
    {
        println!("  Widgets：需通过 RemoveWidgets 单独处置；Apply 不会移除应用包。");
    }
    if profile
        .feature_states
        .get("DisableStoreSearchSuggestions")
        .copied()
        .unwrap_or(false)
    {
        println!("  Store 搜索建议：需通过 ApplyStoreSuggestions 单独处置；恢复使用 RestoreStoreSuggestions。");
    }
    if profile
        .feature_states
        .get("EnableWindowsSandbox")
        .copied()
        .unwrap_or(false)
    {
        println!("  Windows Sandbox：需通过 EnableOptionalFeature -FeatureId EnableWindowsSandbox 单独启用；撤销使用 UndoOptionalFeature。");
    }
    if profile
        .feature_states
        .get("EnableWindowsSubsystemForLinux")
        .copied()
        .unwrap_or(false)
    {
        println!("  WSL：需通过 EnableOptionalFeature -FeatureId EnableWindowsSubsystemForLinux 单独启用；撤销使用 UndoOptionalFeature。");
    }
    let profile_appx_target = match profile.app_removal_scope {
        app_core::win11_debloat::Win11DebloatAppRemovalScope::AllUsers => "AllUsers",
        app_core::win11_debloat::Win11DebloatAppRemovalScope::CurrentUser => "CurrentUser",
    };
    for feature in ["RemoveApps", "Apps", "RemoveGamingApps", "RemoveHPApps"] {
        if profile
            .feature_states
            .get(feature)
            .copied()
            .unwrap_or(false)
        {
            println!("  应用处置 {feature}：需通过 RemoveApps 单独处置；AppX 目标为 {profile_appx_target}，WinGet 使用当前用户 scope；注册表 Apply 不会移除应用。");
        }
    }
    if profile
        .feature_states
        .get("ForceRemoveEdge")
        .copied()
        .unwrap_or(false)
    {
        println!("  Edge 强制卸载：须单独运行 ForceRemoveEdge，并明确确认不可回滚的卸载。Preview 不会卸载。" );
    }
    for (feature, scope) in [
        ("ClearStart", "CurrentUser"),
        ("ClearStartAllUsers", "AllUsers"),
        ("ReplaceStart", "CurrentUser"),
        ("ReplaceStartAllUsers", "AllUsers"),
    ] {
        if profile
            .feature_states
            .get(feature)
            .copied()
            .unwrap_or(false)
        {
            println!("  开始菜单 {feature}：需通过 StartMenuClear/StartMenuReplace -Scope {scope} 单独操作；替换前备份，恢复使用 StartMenuRestore。");
        }
    }
    for feature in features_without_registry_operations {
        println!("  功能尚无 Rust 执行器：{feature}（本次未执行）");
    }
    for planned in operations.iter().take(500) {
        println!(
            "  注册表：{}；{}；{}；{:?}",
            planned.feature_id,
            planned.operation.key_path,
            planned
                .operation
                .value_name
                .as_deref()
                .unwrap_or("(默认值)"),
            planned.operation.kind
        );
    }
    if operations.len() > 500 {
        println!("  其余 {} 项注册表操作已省略显示。", operations.len() - 500);
    }
    for app in &resources.apps.apps {
        if app
            .app_ids
            .iter()
            .any(|id| profile.selected_app_ids.contains(id))
        {
            println!("  应用：{}；{}", app.friendly_name, app.removal_method);
        }
    }
}

fn print_win11_debloat_restore_diff(
    diff: &app_platform_windows::Win11DebloatRegistryRestoreDiff,
    telemetry_tasks_applicable: bool,
) {
    for line in win11_debloat_restore_diff_lines(diff, telemetry_tasks_applicable) {
        println!("{line}");
    }
}

fn win11_debloat_restore_diff_lines(
    diff: &app_platform_windows::Win11DebloatRegistryRestoreDiff,
    telemetry_tasks_applicable: bool,
) -> Vec<String> {
    let mut lines = vec![format!(
        "Win11Debloat 还原差异：创建键 {}；删除键 {}；写入值 {}；删除值 {}；已一致值 {}。",
        diff.registry_keys_to_create,
        diff.registry_keys_to_delete,
        diff.values_to_set,
        diff.values_to_delete,
        diff.values_already_matching
    )];
    if telemetry_tasks_applicable {
        if diff.telemetry_task_snapshot_available {
            lines.push(format!(
                "计划任务差异：将重新启用 {} 项原先启用且当前已禁用的遥测计划任务。",
                diff.telemetry_tasks_to_enable
            ));
        } else {
            lines.push("此备份没有计划任务快照；还原不会修改遥测计划任务。".to_owned());
        }
    }
    lines.extend(
        diff.changes
            .iter()
            .take(500)
            .map(|change| format!("  {}：{}；{}", change.action, change.path, change.item)),
    );
    if diff.changes.len() > 500 {
        lines.push(format!(
            "  其余 {} 项差异已省略显示。",
            diff.changes.len() - 500
        ));
    }
    lines
}

fn win11_debloat_restore_preview_hash(
    backup: &app_core::win11_debloat_backup::Win11DebloatRegistryBackup,
    diff: &app_platform_windows::Win11DebloatRegistryRestoreDiff,
) -> Result<String, app_core::error::AppError> {
    let payload = format!("{backup:?}\n{diff:?}");
    app_platform_windows::sha256_bytes(payload.as_bytes())
}

fn validate_win11_debloat_cli_params(
    params: &BTreeMap<String, Option<String>>,
) -> Result<String, String> {
    let allowed = [
        "Action",
        "ProfilePath",
        "ProfilePreset",
        "Config",
        "BackupPath",
        "Apply",
        "ConfirmationPhrase",
        "PreviewHash",
        "FeatureId",
        "Scope",
        "TemplatePath",
        "Apps",
        "AppRemovalTarget",
    ];
    if let Some(unknown) = params.keys().find(|name| {
        !allowed
            .iter()
            .any(|allowed| name.eq_ignore_ascii_case(allowed))
    }) {
        return Err(format!("Win11Debloat 不支持参数 -{unknown}。"));
    }
    let action = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("Action"))
        .and_then(|(_, value)| value.as_deref())
        .ok_or_else(|| "Win11Debloat 模式需要 -Action。".to_owned())?;
    let profile_preset = win11_debloat_param(params, "ProfilePreset");
    if profile_preset.is_some_and(|preset| {
        !["Default", "DefaultLite"]
            .iter()
            .any(|supported| preset.eq_ignore_ascii_case(supported))
    }) {
        return Err("Win11Debloat -ProfilePreset 仅支持 Default 或 DefaultLite。".to_owned());
    }
    let profile_required = [
        "Backup",
        "Apply",
        "RemoveApps",
        "ForceRemoveEdge",
        "RemoveWidgets",
        "ApplyStoreSuggestions",
        "EnableOptionalFeature",
        "UndoOptionalFeature",
        "StartMenuClear",
        "StartMenuReplace",
    ]
    .iter()
    .any(|supported| action.eq_ignore_ascii_case(supported));
    let backup_required = ["PreviewRestore", "Restore", "DeleteBackup"]
        .iter()
        .any(|supported| action.eq_ignore_ascii_case(supported));
    if ![
        "Preview",
        "Menu",
        "RunDefaults",
        "RunDefaultsLite",
        "RunSavedSettings",
        "Backup",
        "Apply",
        "RemoveApps",
        "ForceRemoveEdge",
        "RemoveWidgets",
        "ApplyStoreSuggestions",
        "RestoreStoreSuggestions",
        "EnableOptionalFeature",
        "UndoOptionalFeature",
        "StartMenuClear",
        "StartMenuReplace",
        "StartMenuRestore",
        "PreviewRestore",
        "Restore",
        "ListBackups",
        "DeleteBackup",
    ]
    .iter()
    .any(|supported| action.eq_ignore_ascii_case(supported))
    {
        return Err(format!("不支持的 Win11Debloat Action：{action}。"));
    }
    let has_profile = params.keys().any(|name| {
        name.eq_ignore_ascii_case("ProfilePath") || name.eq_ignore_ascii_case("Config")
    });
    if profile_preset.is_some() {
        let preset_supported = action.eq_ignore_ascii_case("Menu")
            || action.eq_ignore_ascii_case("Preview")
            || profile_required;
        if !preset_supported {
            return Err(format!(
                "Win11Debloat Action {action} 不接受 -ProfilePreset。"
            ));
        }
        if has_profile {
            return Err("-ProfilePreset 不能与 -Config 或 -ProfilePath 同时指定。".to_owned());
        }
    }
    let has_app_selection = win11_debloat_param(params, "Apps").is_some();
    if profile_required
        && !has_profile
        && profile_preset.is_none()
        && !(action.eq_ignore_ascii_case("RemoveApps") && has_app_selection)
    {
        return Err(format!(
            "Win11Debloat Action {action} 需要 -Config 或 -ProfilePath。"
        ));
    }
    if has_app_selection && !action.eq_ignore_ascii_case("RemoveApps") {
        return Err("只有 RemoveApps 可以使用 -Apps 选择器。".to_owned());
    }
    if backup_required && win11_debloat_param(params, "BackupPath").is_none() {
        return Err(format!("Win11Debloat Action {action} 需要 -BackupPath。"));
    }
    let is_mutating = [
        "Backup",
        "Apply",
        "RemoveApps",
        "ForceRemoveEdge",
        "RemoveWidgets",
        "ApplyStoreSuggestions",
        "RestoreStoreSuggestions",
        "EnableOptionalFeature",
        "UndoOptionalFeature",
        "StartMenuClear",
        "StartMenuReplace",
        "StartMenuRestore",
        "Restore",
        "DeleteBackup",
    ]
    .iter()
    .any(|mutating| action.eq_ignore_ascii_case(mutating));
    let apply_switch = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("Apply"));
    let confirmation = win11_debloat_param(params, "ConfirmationPhrase");
    if is_mutating {
        if !matches!(apply_switch, Some((_, None))) {
            return Err("此 Win11Debloat 操作需要单独提供无值开关 -Apply。".to_owned());
        }
        let expected = win11_debloat_confirmation_for_action(action, params)
            .ok_or_else(|| "Win11Debloat 写入动作缺少确认短语映射。".to_owned())?;
        if confirmation != Some(expected) {
            return Err(format!(
                "此 Win11Debloat 操作需要 -ConfirmationPhrase {expected}。"
            ));
        }
    } else if apply_switch.is_some() || confirmation.is_some() {
        return Err("只读 Win11Debloat 操作不接受 -Apply 或 -ConfirmationPhrase。".to_owned());
    }
    if params.iter().any(|(name, value)| {
        (name.eq_ignore_ascii_case("Config")
            || name.eq_ignore_ascii_case("ProfilePath")
            || name.eq_ignore_ascii_case("ProfilePreset")
            || name.eq_ignore_ascii_case("BackupPath")
            || name.eq_ignore_ascii_case("ConfirmationPhrase")
            || name.eq_ignore_ascii_case("PreviewHash")
            || name.eq_ignore_ascii_case("FeatureId")
            || name.eq_ignore_ascii_case("Scope")
            || name.eq_ignore_ascii_case("TemplatePath")
            || name.eq_ignore_ascii_case("Apps")
            || name.eq_ignore_ascii_case("AppRemovalTarget"))
            && value.as_deref().unwrap_or_default().trim().is_empty()
    }) {
        return Err("Win11Debloat 路径和确认短语参数都必须带值。".to_owned());
    }
    if ["EnableOptionalFeature", "UndoOptionalFeature"]
        .iter()
        .any(|supported| action.eq_ignore_ascii_case(supported))
    {
        let feature_id = win11_debloat_param(params, "FeatureId")
            .ok_or_else(|| format!("Win11Debloat Action {action} 需要 -FeatureId。"))?;
        if !["EnableWindowsSandbox", "EnableWindowsSubsystemForLinux"]
            .iter()
            .any(|supported| feature_id.eq_ignore_ascii_case(supported))
        {
            return Err(format!(
                "Win11Debloat 不支持 Windows 可选功能 {feature_id}。"
            ));
        }
    } else if win11_debloat_param(params, "FeatureId").is_some() {
        return Err("只有 Windows 可选功能动作可以使用 -FeatureId。".to_owned());
    }
    if ["StartMenuClear", "StartMenuReplace", "StartMenuRestore"]
        .iter()
        .any(|supported| action.eq_ignore_ascii_case(supported))
    {
        if !["CurrentUser", "AllUsers"].iter().any(|scope| {
            win11_debloat_param(params, "Scope")
                .is_some_and(|value| value.eq_ignore_ascii_case(scope))
        }) {
            return Err("开始菜单操作需要 -Scope CurrentUser 或 -Scope AllUsers。".to_owned());
        }
        if action.eq_ignore_ascii_case("StartMenuReplace")
            && win11_debloat_param(params, "TemplatePath").is_none()
        {
            return Err("StartMenuReplace 需要 -TemplatePath 指向 .bin 模板。".to_owned());
        }
        if !action.eq_ignore_ascii_case("StartMenuReplace")
            && win11_debloat_param(params, "TemplatePath").is_some()
        {
            return Err("只有 StartMenuReplace 可以使用 -TemplatePath。".to_owned());
        }
    } else if win11_debloat_param(params, "Scope").is_some()
        || win11_debloat_param(params, "TemplatePath").is_some()
    {
        return Err(format!("Win11Debloat Action {action} 不接受开始菜单参数。"));
    }
    if let Some(target) = win11_debloat_param(params, "AppRemovalTarget") {
        if !action.eq_ignore_ascii_case("RemoveApps") && !action.eq_ignore_ascii_case("Menu") {
            return Err("只有 RemoveApps 或交互 Menu 可以使用 -AppRemovalTarget。".to_owned());
        }
        if !["CurrentUser", "AllUsers"]
            .iter()
            .any(|supported| target.eq_ignore_ascii_case(supported))
        {
            return Err("AppRemovalTarget 仅支持 CurrentUser 或 AllUsers。".to_owned());
        }
    }
    if ["Config", "ProfilePath"]
        .iter()
        .filter(|parameter| {
            params
                .keys()
                .any(|name| name.eq_ignore_ascii_case(parameter))
        })
        .count()
        > 1
    {
        return Err("-Config 与 -ProfilePath 不能同时指定。".to_owned());
    }
    if has_profile
        && !profile_required
        && !action.eq_ignore_ascii_case("Preview")
        && !action.eq_ignore_ascii_case("Menu")
    {
        return Err(format!("Win11Debloat Action {action} 不接受配置文件参数。"));
    }
    if params
        .keys()
        .any(|name| name.eq_ignore_ascii_case("BackupPath"))
        && !backup_required
        && !action.eq_ignore_ascii_case("Apply")
    {
        return Err(format!("Win11Debloat Action {action} 不接受 -BackupPath。"));
    }
    if action.eq_ignore_ascii_case("Restore") {
        let preview_hash = win11_debloat_param(params, "PreviewHash")
            .ok_or_else(|| "Restore 需要先运行 PreviewRestore，并提供 -PreviewHash。".to_owned())?;
        if preview_hash.len() != 64
            || !preview_hash
                .chars()
                .all(|character| character.is_ascii_hexdigit())
        {
            return Err("-PreviewHash 必须是 PreviewRestore 输出的 64 位 SHA-256 值。".to_owned());
        }
    } else if params
        .keys()
        .any(|name| name.eq_ignore_ascii_case("PreviewHash"))
    {
        return Err(format!(
            "Win11Debloat Action {action} 不接受 -PreviewHash。"
        ));
    }
    Ok(action.to_owned())
}

fn win11_debloat_param<'a>(
    params: &'a BTreeMap<String, Option<String>>,
    key: &str,
) -> Option<&'a str> {
    params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .and_then(|(_, value)| value.as_deref())
}

fn win11_debloat_confirmation_for_action(
    action: &str,
    params: &BTreeMap<String, Option<String>>,
) -> Option<&'static str> {
    if action.eq_ignore_ascii_case("Backup") {
        Some(app_core::win11_debloat::WIN11_DEBLOAT_BACKUP_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("Apply") {
        Some(app_platform_windows::WIN11_DEBLOAT_APPLY_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("RemoveApps") {
        Some(app_core::win11_debloat::WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("ForceRemoveEdge") {
        Some(app_platform_windows::WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("RemoveWidgets") {
        Some(app_core::win11_debloat::WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("ApplyStoreSuggestions") {
        Some(app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("RestoreStoreSuggestions") {
        Some(app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("EnableOptionalFeature") {
        Some(app_integration::WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("UndoOptionalFeature") {
        Some(app_integration::WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("StartMenuRestore") {
        match win11_debloat_param(params, "Scope")? {
            scope if scope.eq_ignore_ascii_case("AllUsers") => {
                Some(app_platform_windows::WIN11_DEBLOAT_START_MENU_RESTORE_ALL_CONFIRMATION)
            }
            scope if scope.eq_ignore_ascii_case("CurrentUser") => {
                Some(app_platform_windows::WIN11_DEBLOAT_START_MENU_RESTORE_CURRENT_CONFIRMATION)
            }
            _ => None,
        }
    } else if action.eq_ignore_ascii_case("StartMenuClear")
        || action.eq_ignore_ascii_case("StartMenuReplace")
    {
        match win11_debloat_param(params, "Scope")? {
            scope if scope.eq_ignore_ascii_case("AllUsers") => {
                Some(app_platform_windows::WIN11_DEBLOAT_START_MENU_ALL_CONFIRMATION)
            }
            scope if scope.eq_ignore_ascii_case("CurrentUser") => {
                Some(app_platform_windows::WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION)
            }
            _ => None,
        }
    } else if action.eq_ignore_ascii_case("Restore") {
        Some(app_core::win11_debloat::WIN11_DEBLOAT_RESTORE_CONFIRMATION)
    } else if action.eq_ignore_ascii_case("DeleteBackup") {
        Some(app_platform_windows::DELETE_BACKUP_CONFIRMATION)
    } else {
        None
    }
}

fn validate_win11_debloat_backup_feature_set(
    backup: &app_core::win11_debloat_backup::Win11DebloatRegistryBackup,
    operations: &[app_core::win11_debloat::Win11DebloatPlannedRegistryOperation],
) -> bool {
    let selected_features = operations
        .iter()
        .map(|operation| operation.feature_id.to_ascii_lowercase())
        .collect::<std::collections::BTreeSet<_>>();
    let backup_features = backup
        .selected_features
        .iter()
        .map(|feature| feature.to_ascii_lowercase())
        .collect::<std::collections::BTreeSet<_>>();
    backup_features == selected_features && backup.selected_undo_features.is_empty()
}

fn run_rootkit_detection_mode(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    validate_rootkit_params(params).map_err(|error| (2, error))?;
    let result = run_rootkit_detection(&WindowsRootkitAudit);
    for check in &result.checks {
        println!(
            "{}：扫描 {} 项；发现 {} 项{}",
            check.check,
            check.scanned_count,
            check.findings.len(),
            check
                .error
                .as_ref()
                .map(|error| format!("；不可用：{error}"))
                .unwrap_or_default()
        );
        for finding in &check.findings {
            println!(
                "[风险级别 {}] {}：{}；{}",
                finding.risk_level, finding.kind, finding.name, finding.description
            );
        }
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
    match result.status {
        RootkitStatus::Success => {
            println!("{}：{}", result.status.as_str(), result.message);
            Ok(())
        }
        RootkitStatus::Partial => Err((1, result.message)),
        RootkitStatus::Failure => Err((2, result.message)),
    }
}

fn validate_rootkit_params(params: &BTreeMap<String, Option<String>>) -> Result<(), String> {
    if params.is_empty() {
        Ok(())
    } else {
        Err("RootkitDetect 不接受附加参数。".to_owned())
    }
}

fn run_high_resource_process_check_mode(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    let request = parse_high_resource_process_request(params).map_err(|error| (2, error))?;
    let scanner = WindowsHighResourceProcessScanner::default();
    let result = scanner
        .scan(&request)
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "高资源进程检查：{}；采样 {} 毫秒；候选 {} 项。",
        result.status.as_str(),
        result.sample_milliseconds,
        result.candidates.len()
    );
    for candidate in &result.candidates {
        println!(
            "PID {} {}：CPU {:.2}%；私有内存 {}；签名 {}（{}）；可处置候选={}。",
            candidate.process_id,
            candidate.name,
            candidate.cpu_percent,
            candidate
                .private_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "未知".to_owned()),
            candidate.signature.status.as_str(),
            candidate.signature.message,
            candidate.candidate_eligible
        );
        println!("  映像：{}", redact_cli_path(&candidate.image_path));
    }
    match result.status {
        HighResourceScanStatus::Success => {
            println!("{}", result.message);
            Ok(())
        }
        HighResourceScanStatus::Partial => Err((1, result.message)),
        HighResourceScanStatus::Cancelled => Err((2, result.message)),
    }
}

fn parse_high_resource_process_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<HighResourceScanRequest, String> {
    if params
        .keys()
        .any(|name| !name.eq_ignore_ascii_case("CancelFile"))
    {
        return Err("HighResourceProcessCheck 仅接受 CancelFile。".to_owned());
    }
    let cancel_file = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("CancelFile"))
        .and_then(|(_, value)| value.clone())
        .filter(|path| !path.trim().is_empty());
    if params
        .keys()
        .any(|name| name.eq_ignore_ascii_case("CancelFile"))
        && cancel_file.is_none()
    {
        return Err("-CancelFile 需要文件路径参数。".to_owned());
    }
    Ok(HighResourceScanRequest {
        cancel_file,
        ..HighResourceScanRequest::default()
    })
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}", UNITS[unit])
}

fn run_defender_management(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let request = parse_defender_management_request(params).map_err(|error| (2, error))?;
    let result = WindowsDefenderManagement
        .execute(
            &request,
            &app_core::cancellation::CancellationToken::default(),
        )
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "Defender 管理 {}：exit={:?}；耗时 {} 毫秒。",
        result.command.as_str(),
        result.exit_code,
        result.elapsed.as_millis()
    );
    if result.timed_out {
        return Err((2, "Defender 管理命令超时，已结束进程。".to_owned()));
    }
    if result.cancelled {
        return Err((1, "Defender 管理命令已取消。".to_owned()));
    }
    if !result.output.trim().is_empty() {
        println!("{}", result.output.trim());
    }
    if result.exit_code == Some(0) {
        Ok(())
    } else {
        Err((
            2,
            format!(
                "Defender 管理命令 {} 失败，退出码 {:?}。",
                result.command.as_str(),
                result.exit_code
            ),
        ))
    }
}

fn parse_defender_management_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<DefenderManagementRequest, String> {
    let allowed = [
        "DefenderCommand",
        "TargetPath",
        "ThreatName",
        "RestoreAll",
        "RestoreLocation",
        "DefinitionAction",
        "DlpTrace",
        "SupportLogLocation",
        "Apply",
        "ConfirmationPhrase",
    ];
    if params
        .keys()
        .any(|key| !allowed.iter().any(|name| key.eq_ignore_ascii_case(name)))
    {
        return Err("DefenderManage 包含不支持的参数。".to_owned());
    }
    let has = |name: &str| params.keys().any(|key| key.eq_ignore_ascii_case(name));
    let value = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| value.as_deref())
    };
    for name in [
        "DefenderCommand",
        "TargetPath",
        "ThreatName",
        "RestoreLocation",
        "DefinitionAction",
        "SupportLogLocation",
        "ConfirmationPhrase",
    ] {
        if has(name) && value(name).is_none() {
            return Err(format!("-{name} 需要参数值。"));
        }
    }
    for name in ["RestoreAll", "DlpTrace", "Apply"] {
        if has(name)
            && params
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .is_some_and(|(_, value)| value.is_some())
        {
            return Err(format!("-{name} 是开关参数，不能带值。"));
        }
    }
    let command = value("DefenderCommand")
        .and_then(DefenderManagementCommand::parse)
        .ok_or_else(|| "DefenderCommand 缺失或不受支持。".to_owned())?;
    let request = DefenderManagementRequest {
        command: Some(command),
        target_path: value("TargetPath").map(str::to_owned),
        threat_name: value("ThreatName").map(str::to_owned),
        restore_all: has("RestoreAll"),
        restore_location: value("RestoreLocation").map(str::to_owned),
        definition_action: value("DefinitionAction").map(str::to_owned),
        dlp_trace: has("DlpTrace"),
        support_log_location: value("SupportLogLocation").map(str::to_owned),
        apply: has("Apply"),
        confirmation_phrase: value("ConfirmationPhrase").map(str::to_owned),
    };
    request
        .validate_and_build_arguments()
        .map_err(|error| error.to_string())?;
    Ok(request)
}

fn run_defender_scan(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let (request, cancel) = parse_defender_scan_request(params).map_err(|error| (2, error))?;
    let scanner = WindowsDefenderScanner::default();
    let result = if cancel {
        scanner.cancel()
    } else {
        scanner.scan(&request)
    }
    .map_err(|error| (2, error.to_string()))?;
    println!(
        "Defender {} 扫描：{}；{} 毫秒。",
        result.level.as_str(),
        result.status.as_str(),
        result.elapsed_milliseconds
    );
    println!("{}", result.message);
    if let Some(code) = result.signature_update_exit_code {
        println!("签名更新退出代码：{code}");
    }
    if let Some(code) = result.scan_exit_code {
        println!("扫描退出代码：{code}");
    }
    if !result.output.trim().is_empty() {
        println!("{}", result.output.trim());
    }
    match result.status {
        DefenderScanStatus::Success => Ok(()),
        DefenderScanStatus::Partial => {
            Err((1, "Defender 扫描部分完成，请检查工具输出。".to_owned()))
        }
        DefenderScanStatus::Failure | DefenderScanStatus::Cancelled => Err((2, result.message)),
    }
}

fn run_clamav_scan(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let request = parse_clamav_scan_request(params).map_err(|error| (2, error))?;
    let scanner = WindowsClamAvScanner::default();
    let result = scanner
        .scan(&request)
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "ClamAV {} 扫描：{}；扫描 {} 个文件，发现 {} 个感染文件；耗时 {} 毫秒。",
        result.scan_level,
        result.status.as_str(),
        result.summary.scanned_files,
        result.summary.infected_files,
        result.elapsed_milliseconds
    );
    println!("{}", result.message);
    if let Some(update) = &result.update {
        println!("病毒库更新：{}；{}", update.status.as_str(), update.message);
    }
    if let Some(version) = &result.summary.engine_version {
        println!(
            "引擎版本：{version}；病毒签名数：{}",
            result.summary.known_viruses
        );
    }
    for threat in result.summary.threats.iter().take(500) {
        println!("感染项：{}；{}", threat.path, threat.virus);
    }
    if !result.output.trim().is_empty() {
        println!("{}", result.output.trim());
    }
    match result.status {
        ClamAvStatus::Success => Ok(()),
        ClamAvStatus::Partial => Err((1, result.message)),
        ClamAvStatus::Failure | ClamAvStatus::Cancelled => Err((2, result.message)),
    }
}

fn parse_clamav_scan_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<ClamAvScanRequest, String> {
    if params.keys().any(|key| {
        !key.eq_ignore_ascii_case("CustomPath") && !key.eq_ignore_ascii_case("ScanLevel")
    }) {
        return Err("ClamScan 仅接受 ScanLevel 和 CustomPath 参数。".to_owned());
    }
    let value = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| value.as_deref())
    };
    if params
        .keys()
        .any(|key| key.eq_ignore_ascii_case("ScanLevel"))
        && value("ScanLevel").is_none()
    {
        return Err("-ScanLevel 需要参数值。".to_owned());
    }
    let level = value("ScanLevel").unwrap_or("Quick");
    if !["Default", "Quick", "Full", "Custom"]
        .iter()
        .any(|valid| valid.eq_ignore_ascii_case(level))
    {
        return Err("ScanLevel 必须是 Default、Quick、Full 或 Custom。".to_owned());
    }
    let custom_path = value("CustomPath")
        .filter(|path| !path.trim().is_empty())
        .map(str::to_owned);
    if level.eq_ignore_ascii_case("Custom") && custom_path.is_none() {
        return Err("Custom 扫描必须提供 -CustomPath。".to_owned());
    }
    if level.eq_ignore_ascii_case("Full") && custom_path.is_some() {
        return Err("-ScanLevel Full 不能与 -CustomPath 同时使用。".to_owned());
    }
    Ok(ClamAvScanRequest {
        custom_path,
        skip_database_update: false,
    })
}

fn run_clamav_update(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    if !params.is_empty() {
        return Err((2, "UpdateClamAVDatabase 不接受附加参数。".to_owned()));
    }
    let result = WindowsClamAvScanner::default()
        .update_database()
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "ClamAV 病毒库更新：{}；耗时 {} 毫秒。",
        result.status.as_str(),
        result.elapsed_milliseconds
    );
    println!("{}", result.message);
    if let Some(code) = result.exit_code {
        println!("freshclam 退出代码：{code}");
    }
    if !result.output.trim().is_empty() {
        println!("{}", result.output.trim());
    }
    match result.status {
        ClamAvStatus::Success => Ok(()),
        ClamAvStatus::Partial => Err((1, result.message)),
        ClamAvStatus::Failure | ClamAvStatus::Cancelled => Err((2, result.message)),
    }
}

fn run_clamav_runtime_update(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    if !params.is_empty() {
        return Err((2, "UpdateClamAVRuntime 不接受附加参数。".to_owned()));
    }
    let scanner = WindowsClamAvScanner::default();
    let result = scanner
        .update_runtime()
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "ClamAV 运行时更新：{}；当前版本：{}；最新版本：{}；耗时 {} 毫秒。",
        result.status.as_str(),
        result.current_version.as_deref().unwrap_or("未知"),
        result.latest_version.as_deref().unwrap_or("未知"),
        result.elapsed_milliseconds
    );
    println!("{}", result.message);
    println!("运行时目录：{}", result.runtime_path);
    if let Some(uri) = result.release_url {
        println!("发布页面：{uri}");
    }
    if !result.output.trim().is_empty() {
        println!("{}", result.output.trim());
    }
    match result.status {
        ClamAvStatus::Success => Ok(()),
        ClamAvStatus::Partial => Err((1, result.message)),
        ClamAvStatus::Failure | ClamAvStatus::Cancelled => Err((2, result.message)),
    }
}

fn run_definitions_update(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let defender_options = parse_definitions_update_options(params).map_err(|error| (2, error))?;
    let updater = WindowsDefinitionUpdater::default();
    let result = updater
        .update_definitions(&defender_options)
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "安全定义更新：{}；耗时 {} 毫秒。{}",
        result.status.as_str(),
        result.elapsed_milliseconds,
        result.message
    );
    for step in &result.steps {
        println!(
            "{}：{}；{}",
            step.component,
            step.status.as_str(),
            step.message
        );
        if let Some(version) = &step.latest_version {
            println!("最新版本：{version}");
        }
        if let Some(detail) = &step.detail {
            println!("{detail}");
        }
        if !step.output.trim().is_empty() {
            println!("{}", step.output.trim());
        }
    }
    match result.status {
        UpdateStepStatus::Success => Ok(()),
        UpdateStepStatus::Partial => Err((1, result.message)),
        UpdateStepStatus::Failure | UpdateStepStatus::Cancelled => Err((2, result.message)),
    }
}

fn run_prepare_release_assets(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    if !params.is_empty() {
        return Err((2, "PrepareReleaseAssets 不接受附加参数。".to_owned()));
    }
    let empty_params = BTreeMap::new();
    println!("开始更新并验证随包扫描运行时、规则和病毒库；本命令不创建发行包。");
    as_release_preparation_step(run_clamav_runtime_update(&empty_params))?;
    as_release_preparation_step(run_yarax_maintenance(&empty_params, true))?;
    as_release_preparation_step(run_yarax_maintenance(&empty_params, false))?;
    as_release_preparation_step(run_clamav_update(&empty_params))?;
    WindowsClamAvScanner::default()
        .ensure_local_scan_ready()
        .map_err(|error| (2, format!("ClamAV 运行时或病毒库校验失败：{error}")))?;
    WindowsYaraScanner::default()
        .ensure_local_scan_ready()
        .map_err(|error| (2, format!("YARA-X 运行时或活动规则库校验失败：{error}")))?;
    println!("随包扫描运行时、规则和病毒库均已就绪。");
    Ok(())
}

fn as_release_preparation_step(result: Result<(), (u8, String)>) -> Result<(), (u8, String)> {
    result.map_err(|(_, message)| (2, message))
}

fn run_software_update(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let request = parse_software_update_request(params).map_err(|error| (2, error))?;
    let platform = WindowsPlatform
        .snapshot()
        .map_err(|error| (2, error.to_string()))?;
    if !platform.elevated {
        return Err((
            2,
            "软件更新需要管理员权限；请在提升权限的终端中重试。".to_owned(),
        ));
    }
    let cancellation = app_core::cancellation::CancellationToken::default();
    software_update_cancel::install_console_cancellation_handler(cancellation.clone())
        .map_err(|error| (2, error))?;
    let provider =
        WindowsSoftwareUpdateProvider::with_paths(request.chocolatey_path, request.log_path);
    let result = provider
        .update(request.engine, &cancellation)
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "软件更新：{}；状态：{}；{}",
        result.engine.as_str(),
        result.status.as_str(),
        result.message
    );
    println!("日志：{}", result.log_path);
    for stage in &result.stages {
        println!(
            "{}：{:?}；退出码 {:?}；{} 毫秒；{}",
            stage.name, stage.status, stage.exit_code, stage.elapsed_milliseconds, stage.message
        );
        if !stage.output.trim().is_empty() {
            println!("{}", stage.output.trim());
        }
    }
    let exit_code = software_update_exit_code(result.status);
    if exit_code == 0 {
        Ok(())
    } else {
        Err((
            exit_code,
            if result.status == SoftwareUpdateStatus::Partial {
                "软件更新部分完成；请检查报告。".to_owned()
            } else {
                result.message
            },
        ))
    }
}

fn software_update_exit_code(status: SoftwareUpdateStatus) -> u8 {
    match status {
        SoftwareUpdateStatus::Success => 0,
        // Preserve the legacy software-update CLI's 0/2/1 contract:
        // success=0, partial success=2, and no successful sources=1.
        SoftwareUpdateStatus::Partial => 2,
        SoftwareUpdateStatus::Failure | SoftwareUpdateStatus::Skipped => 1,
        // The legacy script has no cancellation state; keep the CLI's existing
        // failure code for cancelled operations while reporting cancellation in the log.
        SoftwareUpdateStatus::Cancelled => 2,
    }
}

#[derive(Debug, Eq, PartialEq)]
struct SoftwareUpdateRequest {
    engine: SoftwareUpdateEngine,
    chocolatey_path: Option<PathBuf>,
    log_path: Option<PathBuf>,
}

fn parse_software_update_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<SoftwareUpdateRequest, String> {
    if params.keys().any(|key| {
        ![
            "Engine",
            "Apply",
            "ConfirmationPhrase",
            "ChocolateyPath",
            "LogPath",
        ]
        .iter()
        .any(|valid| key.eq_ignore_ascii_case(valid))
    }) {
        return Err("UpdateSoftware 仅接受 Engine、Apply、ConfirmationPhrase、ChocolateyPath 和 LogPath 参数。".to_owned());
    }
    let value = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| value.as_deref())
    };
    let engine = match value("Engine") {
        Some(engine) if engine.eq_ignore_ascii_case("WinGet") => SoftwareUpdateEngine::WinGet,
        Some(engine) if engine.eq_ignore_ascii_case("Chocolatey") => {
            SoftwareUpdateEngine::Chocolatey
        }
        Some(engine) if engine.eq_ignore_ascii_case("StoreOnly") => SoftwareUpdateEngine::StoreOnly,
        _ => {
            return Err(
                "UpdateSoftware 需要 -Engine WinGet、-Engine Chocolatey 或 -Engine StoreOnly。"
                    .to_owned(),
            )
        }
    };
    let apply = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("Apply"))
        .is_some_and(|(_, value)| value.is_none());
    if !apply || value("ConfirmationPhrase") != Some("UPDATE-SOFTWARE") {
        return Err("软件更新会下载并安装程序；必须同时提供 -Apply 和 -ConfirmationPhrase UPDATE-SOFTWARE。".to_owned());
    }
    let optional_path = |name: &str| -> Result<Option<PathBuf>, String> {
        match params
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            None => Ok(None),
            Some((_, Some(path))) if !path.trim().is_empty() => {
                Ok(Some(PathBuf::from(path.as_str())))
            }
            Some((_, Some(_))) => Err(format!("{name} 不能为空。")),
            Some((_, None)) => Err(format!("{name} 缺少路径参数。")),
        }
    };
    let chocolatey_path = optional_path("ChocolateyPath")?;
    if chocolatey_path.is_some() && engine != SoftwareUpdateEngine::Chocolatey {
        return Err("ChocolateyPath 仅适用于 -Engine Chocolatey。".to_owned());
    }
    let log_path = optional_path("LogPath")?;
    Ok(SoftwareUpdateRequest {
        engine,
        chocolatey_path,
        log_path,
    })
}

fn run_win11_compatibility_preflight(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    if params
        .keys()
        .any(|key| !key.eq_ignore_ascii_case("ConfigDirectory"))
    {
        return Err((2, "PrepareWin11Upgrade 仅接受 ConfigDirectory。".to_owned()));
    }
    let result = WindowsWin11UpgradeCompatibility
        .preflight()
        .map_err(|error| (2, error.to_string()))?;
    println!("Windows 11 兼容项预检：只读；未修改注册表。 ");
    println!("管理员权限：{}", result.is_administrator);
    println!("注册表：{}\\{}", result.registry_path, result.value_name);
    println!(
        "键存在：{}；值存在：{}",
        result.key_exists, result.value_exists
    );
    println!("值类型：{:?}；值：{:?}", result.value_kind, result.value);
    Ok(())
}

fn run_win11_compatibility_apply() -> Result<(), (u8, String)> {
    let result = WindowsWin11UpgradeCompatibility
        .apply()
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "Windows 11 兼容项：{}；{}",
        result.status.as_str(),
        result.message
    );
    if let Some(run_id) = result.run_id {
        println!("回退编号：{run_id}");
    }
    if let Some(path) = result.journal_path {
        println!("回退记录：{path}");
    }
    match result.status {
        app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Success => Ok(()),
        app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Partial => {
            Err((1, result.message))
        }
        app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Preview
        | app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Failure => {
            Err((2, result.message))
        }
    }
}

fn run_win11_compatibility_revert(run_id: &str) -> Result<(), (u8, String)> {
    let result = WindowsWin11UpgradeCompatibility
        .revert(run_id)
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "Windows 11 兼容项回退：{}；{}",
        result.status.as_str(),
        result.message
    );
    if let Some(path) = result.journal_path {
        println!("回退记录：{path}");
    }
    match result.status {
        app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Success => Ok(()),
        app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Partial => {
            Err((1, result.message))
        }
        app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Preview
        | app_core::win11_upgrade_compatibility::Win11CompatibilityStatus::Failure => {
            Err((2, result.message))
        }
    }
}

fn validate_win11_apply_authorization(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), String> {
    if params.keys().any(|key| {
        !["Apply", "ConfirmationPhrase", "WaitTimeoutSeconds"]
            .iter()
            .any(|allowed| key.eq_ignore_ascii_case(allowed))
    }) {
        return Err("ApplyWin11UpgradeCompatibility 仅接受 Apply、ConfirmationPhrase 和 WaitTimeoutSeconds。".to_owned());
    }
    let apply = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("Apply"))
        .is_some_and(|(_, value)| value.is_none());
    let confirmation = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("ConfirmationPhrase"))
        .and_then(|(_, value)| value.as_deref());
    let wait_timeout = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("WaitTimeoutSeconds"))
        .map(|(_, value)| {
            value
                .as_deref()
                .ok_or_else(|| "WaitTimeoutSeconds 需要非负整数值。".to_owned())
        })
        .transpose()?
        .map(str::parse::<u32>)
        .transpose()
        .map_err(|_| "WaitTimeoutSeconds 必须是非负整数。".to_owned())?
        .unwrap_or(0);
    if wait_timeout != 0 {
        return Err("当前 Rust 流程不会等待升级文件出现；WaitTimeoutSeconds 必须为 0。".to_owned());
    }
    if !apply || confirmation != Some("ALLOW-WIN11-COMPAT-BYPASS") {
        return Err(
            "设置 Windows 11 兼容项必须同时提供 -Apply 和确认短语 ALLOW-WIN11-COMPAT-BYPASS。"
                .to_owned(),
        );
    }
    Ok(())
}

fn validate_win11_revert_authorization(
    params: &BTreeMap<String, Option<String>>,
) -> Result<String, String> {
    if params.keys().any(|key| {
        !["Apply", "ConfirmationPhrase", "Win11UpgradeRunId"]
            .iter()
            .any(|allowed| key.eq_ignore_ascii_case(allowed))
    }) {
        return Err("RevertWin11UpgradeCompatibility 仅接受 Apply、ConfirmationPhrase 和 Win11UpgradeRunId。".to_owned());
    }
    let apply = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("Apply"))
        .is_some_and(|(_, value)| value.is_none());
    let confirmation = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("ConfirmationPhrase"))
        .and_then(|(_, value)| value.as_deref());
    let run_id = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("Win11UpgradeRunId"))
        .and_then(|(_, value)| value.as_deref())
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "RevertWin11UpgradeCompatibility 需要 -Win11UpgradeRunId。".to_owned())?;
    if !apply || confirmation != Some("RESTORE-WIN11-COMPATIBILITY") {
        return Err(
            "回退 Windows 11 兼容项必须同时提供 -Apply 和确认短语 RESTORE-WIN11-COMPATIBILITY。"
                .to_owned(),
        );
    }
    Ok(run_id.to_owned())
}

fn run_combined_scan(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let request = parse_combined_scan_request(params).map_err(|error| (2, error))?;
    let scanner = WindowsDefinitionUpdater::default();
    let result = scanner
        .scan_combined(&request)
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "联合查杀：{}；策略：{}；耗时 {} 毫秒。{}",
        result.status.as_str(),
        result.update_policy.as_str(),
        result.elapsed_milliseconds,
        result.message
    );
    if let Some(updates) = &result.update_result {
        for step in &updates.steps {
            println!(
                "{}：{}；{}",
                step.component,
                step.status.as_str(),
                step.message
            );
        }
    }
    if let Some(message) = &result.defender_skipped {
        println!("{message}");
    }
    if let Some(scan) = &result.defender_result {
        println!("Defender：{}；{}", scan.status.as_str(), scan.message);
        if !scan.output.trim().is_empty() {
            println!("{}", scan.output.trim());
        }
    }
    if let Some(scan) = &result.clamav_result {
        println!(
            "ClamAV：{}；扫描 {} 个文件，感染 {} 个；{}",
            scan.status.as_str(),
            scan.summary.scanned_files,
            scan.summary.infected_files,
            scan.message
        );
        if !scan.output.trim().is_empty() {
            println!("{}", scan.output.trim());
        }
    }
    if let Some(message) = &result.yara_skipped {
        println!("{message}");
    }
    if let Some(scan) = &result.yara_result {
        println!(
            "YARA-X：{}；命中 {}；{}",
            scan.status.as_str(),
            scan.match_count,
            scan.message
        );
        for finding in scan.findings.iter().take(500) {
            println!("{}：{}", finding.path, finding.rule);
        }
    }
    match result.status {
        CombinedScanStatus::Success => Ok(()),
        CombinedScanStatus::Partial => Err((1, result.message)),
        CombinedScanStatus::Failure | CombinedScanStatus::Cancelled => Err((2, result.message)),
    }
}

fn parse_combined_scan_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<CombinedScanRequest, String> {
    const ALLOWED: &[&str] = &[
        "ScanLevel",
        "CustomPath",
        "CombinedScanUpdatePolicy",
        "BootSectorScan",
        "DisableRemediation",
        "CpuThrottling",
        "TimeoutDays",
        "ReturnHR",
        "SkipSignatureUpdate",
        "SignatureUpdateSource",
        "UncPath",
    ];
    if params.keys().any(|key| {
        !ALLOWED
            .iter()
            .any(|allowed| key.eq_ignore_ascii_case(allowed))
    }) {
        return Err("CombinedScan 包含不支持的参数。".to_owned());
    }
    let get = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| value.as_deref())
    };
    let has = |name: &str| params.keys().any(|key| key.eq_ignore_ascii_case(name));
    if has("ScanLevel") && get("ScanLevel").is_none() {
        return Err("ScanLevel 需要参数值。".to_owned());
    }
    let level_text = get("ScanLevel").unwrap_or("Quick");
    let level = ["Default", "Quick", "Full", "Custom"]
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(level_text))
        .and_then(|candidate| DefenderScanLevel::parse(candidate))
        .ok_or_else(|| "ScanLevel 必须是 Default、Quick、Full 或 Custom。".to_owned())?;
    let custom_path = get("CustomPath")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if level == DefenderScanLevel::Custom && custom_path.is_none() {
        return Err("ScanLevel=Custom 时必须指定 CustomPath。".to_owned());
    }
    if level != DefenderScanLevel::Custom && custom_path.is_some() {
        return Err("CustomPath 仅适用于 ScanLevel=Custom。".to_owned());
    }
    let update_policy = get("CombinedScanUpdatePolicy")
        .map(CombinedScanUpdatePolicy::parse)
        .unwrap_or(Some(CombinedScanUpdatePolicy::UpdateThenScan))
        .ok_or_else(|| {
            "CombinedScanUpdatePolicy 必须是 UpdateThenScan 或 LocalScan。".to_owned()
        })?;
    let boot_sector_scan = has("BootSectorScan");
    let disable_remediation = has("DisableRemediation");
    if level != DefenderScanLevel::Custom && (boot_sector_scan || disable_remediation) {
        return Err("BootSectorScan 与 DisableRemediation 仅适用于 Custom 扫描。".to_owned());
    }
    for name in [
        "CpuThrottling",
        "TimeoutDays",
        "SignatureUpdateSource",
        "UncPath",
    ] {
        if has(name) && get(name).is_none() {
            return Err(format!("{name} 需要参数值。"));
        }
    }
    let cpu_throttling = parse_scan_number(get("CpuThrottling"), "CpuThrottling", 100)?;
    let timeout_days = parse_scan_number(get("TimeoutDays"), "TimeoutDays", 30)?;
    let signature_source = get("SignatureUpdateSource").unwrap_or("Default");
    let signature_source = ["Default", "UNC", "MMPC"]
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(signature_source))
        .ok_or_else(|| "SignatureUpdateSource 必须是 Default、UNC 或 MMPC。".to_owned())?
        .to_string();
    let unc_path = get("UncPath")
        .filter(|path| !path.trim().is_empty())
        .map(str::to_owned);
    if unc_path.is_some() && signature_source != "UNC" {
        return Err("UncPath 需要 SignatureUpdateSource=UNC。".to_owned());
    }
    if update_policy == CombinedScanUpdatePolicy::LocalScan
        && ["SkipSignatureUpdate", "SignatureUpdateSource", "UncPath"]
            .iter()
            .any(|name| has(name))
    {
        return Err("LocalScan 不接受 Defender 签名更新选项；该模式不会执行更新。".to_owned());
    }
    Ok(CombinedScanRequest {
        level,
        custom_path,
        update_policy,
        defender_options: DefenderScanOptions {
            boot_sector_scan,
            cpu_throttling,
            disable_remediation,
            return_hresult: has("ReturnHR"),
            timeout_days,
            skip_signature_update: has("SkipSignatureUpdate"),
            signature_source,
            unc_path,
        },
        engines: vec![
            app_core::combined_scan::ScanEngine::Defender,
            app_core::combined_scan::ScanEngine::ClamAv,
            app_core::combined_scan::ScanEngine::YaraX,
        ],
    })
}

fn run_yarax_scan(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let request = parse_yarax_scan_request(params).map_err(|error| (2, error))?;
    let result = WindowsYaraScanner::default()
        .scan(&request)
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "YARA-X 扫描：{}；引擎 {}；规则提交 {}；匹配 {} 项；耗时 {} 毫秒。",
        result.status.as_str(),
        result.engine_version,
        result.rule_commit,
        result.match_count,
        result.elapsed_milliseconds
    );
    println!("{}", result.message);
    for finding in &result.findings {
        println!(
            "匹配项：{}；规则：{}；说明：{}",
            finding.path,
            finding.rule,
            finding.description.as_deref().unwrap_or("无")
        );
    }
    match result.status {
        YaraScanStatus::Success => Ok(()),
        YaraScanStatus::Partial => Err((1, result.message)),
        YaraScanStatus::Failure | YaraScanStatus::Cancelled => Err((2, result.message)),
    }
}

fn parse_yarax_scan_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<YaraScanRequest, String> {
    if params
        .keys()
        .any(|key| !key.eq_ignore_ascii_case("CustomPath"))
    {
        return Err("YaraXScan 仅接受 CustomPath 参数。".to_owned());
    }
    let custom_path = params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("CustomPath"))
        .and_then(|(_, value)| value.as_deref())
        .filter(|path| !path.trim().is_empty())
        .map(str::to_owned);
    if params
        .keys()
        .any(|key| key.eq_ignore_ascii_case("CustomPath"))
        && custom_path.is_none()
    {
        return Err("-CustomPath 需要非空路径。".to_owned());
    }
    Ok(YaraScanRequest { custom_path })
}

fn run_yarax_maintenance(
    params: &BTreeMap<String, Option<String>>,
    update_runtime: bool,
) -> Result<(), (u8, String)> {
    if !params.is_empty() {
        return Err((2, "YARA-X 更新模式不接受附加参数。".to_owned()));
    }
    let maintainer = WindowsYaraMaintainer::default();
    let result = if update_runtime {
        maintainer.update_runtime()
    } else {
        maintainer.update_rules()
    }
    .map_err(|error| (2, error.to_string()))?;
    println!(
        "{}：{}；当前版本：{}；最新版本：{}；耗时 {} 毫秒。",
        result.component,
        result.status.as_str(),
        result.current_version.as_deref().unwrap_or("未知"),
        result.latest_version.as_deref().unwrap_or("未知"),
        result.elapsed_milliseconds
    );
    println!("{}", result.message);
    if let Some(detail) = result.detail {
        println!("{detail}");
    }
    if !result.output.trim().is_empty() {
        println!("{}", result.output.trim());
    }
    match result.status {
        YaraMaintenanceStatus::Success => Ok(()),
        YaraMaintenanceStatus::Partial => Err((1, result.message)),
        YaraMaintenanceStatus::Failure | YaraMaintenanceStatus::Cancelled => {
            Err((2, result.message))
        }
    }
}

fn parse_defender_scan_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(DefenderScanRequest, bool), String> {
    const ALLOWED_PARAMETERS: &[&str] = &[
        "ScanLevel",
        "CustomPath",
        "BootSectorScan",
        "DisableRemediation",
        "CpuThrottling",
        "TimeoutDays",
        "ReturnHR",
        "SkipSignatureUpdate",
        "SignatureUpdateSource",
        "UncPath",
        "CancelScan",
        "CombinedScanUpdatePolicy",
        // The legacy script accepts ConfigDirectory here but does not consume it.
        "ConfigDirectory",
    ];
    if params.keys().any(|key| {
        !ALLOWED_PARAMETERS
            .iter()
            .any(|allowed| key.eq_ignore_ascii_case(allowed))
    }) {
        return Err("Scan 包含不支持的参数。".to_owned());
    }
    let value = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| value.as_deref())
    };
    let has = |name: &str| params.keys().any(|key| key.eq_ignore_ascii_case(name));
    let level_text = if has("ScanLevel") && value("ScanLevel").is_none() {
        return Err("-ScanLevel 需要参数值。".to_owned());
    } else {
        value("ScanLevel").unwrap_or("Quick")
    };
    let level = ["Default", "Quick", "Full", "Custom"]
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(level_text))
        .and_then(|candidate| DefenderScanLevel::parse(candidate))
        .ok_or_else(|| "ScanLevel 必须是 Default、Quick、Full 或 Custom。".to_owned())?;
    let custom_path = value("CustomPath")
        .filter(|path| !path.trim().is_empty())
        .map(str::to_owned);
    if level == DefenderScanLevel::Custom && custom_path.as_deref().map_or(true, str::is_empty) {
        return Err("Custom 扫描必须提供 -CustomPath。".to_owned());
    }
    if level != DefenderScanLevel::Custom && custom_path.is_some() {
        return Err("-CustomPath 仅适用于 Custom 扫描。".to_owned());
    }
    let boot_sector_scan = has("BootSectorScan");
    let disable_remediation = has("DisableRemediation");
    if level != DefenderScanLevel::Custom && (boot_sector_scan || disable_remediation) {
        return Err("-BootSectorScan 与 -DisableRemediation 仅适用于 Custom 扫描。".to_owned());
    }
    if has("CombinedScanUpdatePolicy")
        && value("CombinedScanUpdatePolicy")
            .is_none_or(|policy| !policy.eq_ignore_ascii_case("UpdateThenScan"))
    {
        return Err("CombinedScanUpdatePolicy 仅适用于 CombinedScan 模式。".to_owned());
    }
    if has("CpuThrottling") && value("CpuThrottling").is_none() {
        return Err("-CpuThrottling 需要参数值。".to_owned());
    }
    if has("TimeoutDays") && value("TimeoutDays").is_none() {
        return Err("-TimeoutDays 需要参数值。".to_owned());
    }
    let cpu_throttling = parse_scan_number(value("CpuThrottling"), "CpuThrottling", 100)?;
    let timeout_days = parse_scan_number(value("TimeoutDays"), "TimeoutDays", 30)?;
    let signature_source = value("SignatureUpdateSource").unwrap_or("Default");
    let signature_source = ["Default", "UNC", "MMPC"]
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(signature_source))
        .ok_or_else(|| "SignatureUpdateSource 必须是 Default、UNC 或 MMPC。".to_owned())?;
    let unc_path = value("UncPath").map(str::to_owned);
    if unc_path.is_some() && *signature_source != "UNC" {
        return Err("-UncPath 需要 -SignatureUpdateSource UNC。".to_owned());
    }
    let cancel = has("CancelScan");
    if cancel
        && (level != DefenderScanLevel::Quick
            || custom_path.is_some()
            || boot_sector_scan
            || disable_remediation
            || has("ReturnHR")
            || cpu_throttling != 0
            || timeout_days != 0)
    {
        return Err("-CancelScan 不能与其他扫描选项组合。".to_owned());
    }
    let request = DefenderScanRequest {
        level,
        custom_path,
        boot_sector_scan,
        cpu_throttling,
        disable_remediation,
        return_hresult: has("ReturnHR"),
        timeout_days,
        skip_signature_update: has("SkipSignatureUpdate"),
        signature_source: (*signature_source).to_owned(),
        unc_path,
    };
    Ok((request, cancel))
}

fn parse_scan_number(value: Option<&str>, name: &str, maximum: u8) -> Result<u8, String> {
    let Some(value) = value else { return Ok(0) };
    let parsed = value
        .parse::<u8>()
        .map_err(|_| format!("-{name} 必须是 0 到 {maximum} 的整数。"))?;
    if parsed > maximum {
        return Err(format!("-{name} 必须是 0 到 {maximum} 的整数。"));
    }
    Ok(parsed)
}

fn run_defender_update(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    let (source, unc_path) = parse_defender_update_request(params).map_err(|error| (2, error))?;
    let scanner = WindowsDefenderScanner::default();
    let result = scanner
        .update_signatures(&source, unc_path.as_deref())
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "Defender 安全智能更新：{}；{} 毫秒。",
        result.status.as_str(),
        result.elapsed_milliseconds
    );
    println!("{}", result.message);
    if let Some(code) = result.signature_update_exit_code {
        println!("更新退出代码：{code}");
    }
    if !result.output.trim().is_empty() {
        println!("{}", result.output.trim());
    }
    match result.status {
        DefenderScanStatus::Success => Ok(()),
        DefenderScanStatus::Partial => Err((1, result.message)),
        DefenderScanStatus::Failure | DefenderScanStatus::Cancelled => Err((2, result.message)),
    }
}

fn parse_defender_update_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(String, Option<String>), String> {
    if params.keys().any(|key| {
        !key.eq_ignore_ascii_case("SignatureUpdateSource") && !key.eq_ignore_ascii_case("UncPath")
    }) {
        return Err("UpdateDefinitions 仅接受 SignatureUpdateSource 和 UncPath 参数。".to_owned());
    }
    let value = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| value.as_deref())
    };
    if params
        .keys()
        .any(|key| key.eq_ignore_ascii_case("SignatureUpdateSource"))
        && value("SignatureUpdateSource").is_none()
    {
        return Err("-SignatureUpdateSource 需要参数值。".to_owned());
    }
    let source = value("SignatureUpdateSource").unwrap_or("Default");
    let source = ["Default", "UNC", "MMPC"]
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(source))
        .ok_or_else(|| "SignatureUpdateSource 必须是 Default、UNC 或 MMPC。".to_owned())?
        .to_string();
    let unc_path = value("UncPath")
        .filter(|path| !path.trim().is_empty())
        .map(str::to_owned);
    if unc_path.is_some() && source != "UNC" {
        return Err("-UncPath 需要 -SignatureUpdateSource UNC。".to_owned());
    }
    Ok((source, unc_path))
}

fn parse_definitions_update_options(
    params: &BTreeMap<String, Option<String>>,
) -> Result<DefenderUpdateOptions, String> {
    if params.keys().any(|key| {
        !key.eq_ignore_ascii_case("SkipSignatureUpdate")
            && !key.eq_ignore_ascii_case("SignatureUpdateSource")
            && !key.eq_ignore_ascii_case("UncPath")
    }) {
        return Err(
            "UpdateDefinitions 仅接受 SkipSignatureUpdate、SignatureUpdateSource 和 UncPath 参数。"
                .to_owned(),
        );
    }
    if params
        .iter()
        .any(|(key, value)| key.eq_ignore_ascii_case("SkipSignatureUpdate") && value.is_some())
    {
        return Err("-SkipSignatureUpdate 不接受参数值。".to_owned());
    }
    let signature_params = params
        .iter()
        .filter(|(key, _)| {
            key.eq_ignore_ascii_case("SignatureUpdateSource") || key.eq_ignore_ascii_case("UncPath")
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<BTreeMap<_, _>>();
    let (signature_source, unc_path) = parse_defender_update_request(&signature_params)?;
    Ok(DefenderUpdateOptions {
        skip_signature_update: params
            .keys()
            .any(|key| key.eq_ignore_ascii_case("SkipSignatureUpdate")),
        signature_source,
        unc_path,
    })
}

fn run_software_move(
    target_drive: &str,
    config_directory: Option<&Path>,
) -> Result<(), (u8, String)> {
    use app_core::installed_applications::InstalledApplicationsProvider;
    use app_core::software_move::SoftwareDirectoryScanner;
    use app_core::system_audit::{SystemMetrics, SystemMetricsProvider};
    let metrics: SystemMetrics = WindowsSystemMetrics
        .collect()
        .map_err(|error| (1, error.to_string()))?;
    let applications = WindowsInstalledApplications.collect_with_config_directory(
        &metrics.system_drive.root,
        Some(target_drive),
        config_directory,
    );
    if config_directory.is_some() {
        if let Some(error) = applications.configuration_error.as_ref() {
            return Err((2, format!("MigrationAllowlist 配置无效：{error}")));
        }
    }
    let audit = WindowsSoftwareDirectoryScanner
        .scan(
            &metrics.system_drive.root,
            target_drive,
            &applications.applications,
            50,
        )
        .map_err(|error| (2, error.to_string()))?;
    println!(
        "SoftwareMove 扫描完成；未移动软件目录。目录：{}；总大小：{:.1} MB。",
        audit.entries.len(),
        audit.total_megabytes
    );
    for root in &audit.scanned_roots {
        println!("扫描根目录：{}", redact_cli_path(root));
    }
    for entry in &audit.entries {
        println!(
            "软件：{}；路径：{}；大小：{} 字节；建议：{}；目标：{}。",
            entry.name,
            redact_cli_path(&entry.path),
            entry.byte_count,
            entry.suggestion,
            entry
                .recommended_destination
                .as_deref()
                .map(redact_cli_path)
                .unwrap_or_else(|| "未提供".to_owned())
        );
    }
    for error in audit.scan_errors {
        println!("扫描受限：{}", redact_cli_path(&error));
    }
    Ok(())
}

fn validate_portable_migration_authorization(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), String> {
    if !params.keys().any(|name| name.eq_ignore_ascii_case("Apply")) {
        return Err("ApplyMigration 需要明确提供 -Apply。".to_owned());
    }
    let phrase = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("ConfirmationPhrase"))
        .and_then(|(_, value)| value.as_deref());
    if phrase != Some("MIGRATE-TO-D") {
        return Err("执行便携应用迁移前必须提供 -ConfirmationPhrase MIGRATE-TO-D。".to_owned());
    }
    Ok(())
}

fn validate_portable_migration_restore_authorization(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), String> {
    if !params.keys().any(|name| name.eq_ignore_ascii_case("Apply")) {
        return Err("RevertMigration 需要明确提供 -Apply。".to_owned());
    }
    let phrase = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("ConfirmationPhrase"))
        .and_then(|(_, value)| value.as_deref());
    if phrase != Some("RESTORE-MIGRATION") {
        return Err("还原便携应用前必须提供 -ConfirmationPhrase RESTORE-MIGRATION。".to_owned());
    }
    Ok(())
}

fn run_portable_migration(config_directory: Option<&Path>) -> Result<(), (u8, String)> {
    use app_core::installed_applications::InstalledApplicationsProvider;
    use app_core::system_audit::{SystemMetrics, SystemMetricsProvider};
    let metrics: SystemMetrics = WindowsSystemMetrics
        .collect()
        .map_err(|error| (1, error.to_string()))?;
    let audit = WindowsInstalledApplications.collect_with_config_directory(
        &metrics.system_drive.root,
        Some("D:\\"),
        config_directory,
    );
    if let Some(error) = audit.configuration_error.as_ref() {
        return Err((2, format!("MigrationAllowlist 配置无效：{error}")));
    }
    let candidates = audit
        .portable_candidates
        .iter()
        .filter(|candidate| candidate.eligible)
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        println!(
            "没有通过安全审计的便携应用迁移候选；未修改文件。搜索候选：{}。",
            audit.portable_candidates.len()
        );
        return Ok(());
    }
    let run_id = OperationId::new().to_string();
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    for candidate in candidates {
        let result = WindowsPortableMigrationExecutor.apply(candidate, &run_id);
        if result.succeeded {
            succeeded += 1;
        } else {
            failed += 1;
        }
        println!(
            "{}：{}；{} 个文件；{} 字节；源：{}；目标：{}。",
            if result.succeeded { "成功" } else { "失败" },
            result.name,
            result.file_count,
            result.byte_count,
            redact_cli_path(&result.source_path),
            redact_cli_path(&result.target_path)
        );
        println!("  {}", result.message);
        if let Some(path) = result.quarantine_path {
            println!("  原目录隔离位置：{}", redact_cli_path(&path));
        }
    }
    if failed > 0 {
        return Err(if succeeded > 0 {
            (
                1,
                format!("便携应用迁移部分完成：成功 {succeeded} 项，失败 {failed} 项。"),
            )
        } else {
            (2, format!("便携应用迁移失败：{failed} 项。"))
        });
    }
    Ok(())
}

fn run_prepare_migration(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    use app_core::installed_applications::{build_migration_preflight, InstalledApplicationsProvider};
    use app_core::system_audit::SystemMetricsProvider;

    let config_directory =
        parse_mode_config_directory(params, &["ConfigDirectory"], "PrepareMigration")
            .map_err(|error| (2, error))?;
    let metrics = WindowsSystemMetrics
        .collect()
        .map_err(|error| (1, error.to_string()))?;
    let audit = WindowsInstalledApplications.collect_with_config_directory(
        &metrics.system_drive.root,
        Some("D:\\"),
        config_directory.as_deref(),
    );
    if let Some(error) = audit.configuration_error.as_ref() {
        return Err((2, format!("MigrationAllowlist 配置无效：{error}")));
    }
    let destination_available = metrics
        .destination_drive
        .as_ref()
        .map(|drive| drive.available_bytes);
    let candidates = build_migration_preflight(&audit.portable_candidates, destination_available);

    println!(
        "迁移预检完成；未复制或移动文件。已安装应用 {} 项，其中系统盘手动重装 {} 项、尚未确认 {} 项；迁移候选 {} 项，其中可迁移 {} 项。",
        audit.applications.len(),
        audit.manual_reinstall_required_count,
        audit.unacknowledged_installed_count,
        candidates.len(),
        audit.pending_portable_candidates_count
    );
    for application in &audit.applications {
        println!(
            "已安装应用：{}；发布者：{}；版本：{}；分类：{}；已确认：{}；安装位置：{}。",
            application.name,
            application.publisher,
            application.version,
            application.classification.as_str(),
            application.acknowledged,
            redact_cli_path(&application.install_location)
        );
    }
    if destination_available.is_none() {
        println!("未检测到 D: 目标盘；所有候选的目标空间状态均为 NotChecked。");
    }
    for candidate in candidates {
        println!(
            "候选：{}；{}；{} 字节；目标可用 {} 字节；所需 {} 字节；状态 {}；原因：{}；源：{}；目标：{}。",
            candidate.name,
            candidate.candidate_status,
            candidate.byte_count,
            candidate
                .available_bytes
                .map(|bytes| bytes.to_string())
                .unwrap_or_else(|| "未知".to_owned()),
            candidate
                .required_bytes
                .map(|bytes| bytes.to_string())
                .unwrap_or_else(|| "未计算".to_owned()),
            candidate.space_status.as_str(),
            candidate.reason,
            redact_cli_path(&candidate.source_path),
            redact_cli_path(&candidate.target_path)
        );
    }
    Ok(())
}

fn redact_cli_path(path: &str) -> String {
    let Some(profile) = std::env::var("USERPROFILE").ok() else {
        return path.to_owned();
    };
    let Some(prefix) = path.get(..profile.len()) else {
        return path.to_owned();
    };
    if prefix.eq_ignore_ascii_case(&profile) {
        format!("<USERPROFILE>{}", &path[profile.len()..])
    } else {
        path.to_owned()
    }
}

fn validate_data_migration_authorization(
    params: &BTreeMap<String, Option<String>>,
) -> Result<bool, String> {
    let apply_requested = params.keys().any(|name| name.eq_ignore_ascii_case("Apply"));
    if !apply_requested {
        return Ok(false);
    }
    let phrase = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("ConfirmationPhrase"))
        .and_then(|(_, value)| value.as_deref());
    if phrase != Some("MOVE-USER-DATA") {
        return Err("执行前必须提供 -ConfirmationPhrase MOVE-USER-DATA。".to_owned());
    }
    Ok(true)
}

fn validate_clean_authorization(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(bool, bool), String> {
    let apply_requested = params.keys().any(|name| name.eq_ignore_ascii_case("Apply"));
    let empty_recycle_bin = params
        .keys()
        .any(|name| name.eq_ignore_ascii_case("EmptyRecycleBin"));
    if empty_recycle_bin && !apply_requested {
        return Err("-EmptyRecycleBin 需要同时提供 -Apply。".to_owned());
    }
    if apply_requested {
        let phrase = params
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("ConfirmationPhrase"))
            .and_then(|(_, value)| value.as_deref());
        if phrase != Some("CLEAN-C-DRIVE") {
            return Err("执行清理前必须提供 -ConfirmationPhrase CLEAN-C-DRIVE。".to_owned());
        }
    }
    Ok((apply_requested, empty_recycle_bin))
}

const SCHEDULED_CLEANUP_CONFIRMATION: &str = "SCHEDULED-CLEANUP";
enum ScheduledCleanupTaskRequest {
    List,
    Create(ScheduledCleanupTask),
    Delete(String),
    Run(String),
}

fn validate_scheduled_cleanup_task_request(
    params: &BTreeMap<String, Option<String>>,
) -> Result<ScheduledCleanupTaskRequest, String> {
    let allowed = [
        "Action",
        "TaskName",
        "ScheduleType",
        "ScheduleInterval",
        "ScheduleTime",
        "ScheduleWeekday",
        "Apply",
        "ConfirmationPhrase",
        "FeatureClean",
        "FeatureEmptyDirs",
        "FeatureShortcuts",
        "FeatureRegistryCleanup",
        "FeatureUninstallStd",
        "PermanentDelete",
        "RecycleBin",
    ];
    if let Some(name) = params.keys().find(|name| {
        !allowed
            .iter()
            .any(|allowed| name.eq_ignore_ascii_case(allowed))
    }) {
        return Err(format!("ScheduledCleanupTasks 不支持参数 -{name}。"));
    }
    let value = |parameter: &str| {
        params
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(parameter))
            .and_then(|(_, value)| value.as_deref())
    };
    let has = |parameter: &str| {
        params
            .keys()
            .any(|name| name.eq_ignore_ascii_case(parameter))
    };
    let action = value("Action")
        .ok_or_else(|| "ScheduledCleanupTasks 需要 -Action List|Create|Delete|Run。".to_owned())?
        .trim()
        .to_ascii_lowercase();
    let action_requires_apply = matches!(action.as_str(), "create" | "delete" | "run");
    if action_requires_apply {
        if !has("Apply") || value("Apply").is_some() {
            return Err("修改或立即触发定时任务需要无值开关 -Apply。".to_owned());
        }
        if value("ConfirmationPhrase") != Some(SCHEDULED_CLEANUP_TASK_CONFIRMATION) {
            return Err(format!(
                "修改或立即触发定时任务需要 -ConfirmationPhrase {SCHEDULED_CLEANUP_TASK_CONFIRMATION}。"
            ));
        }
    } else if action != "list" {
        return Err(
            "ScheduledCleanupTasks 的 Action 必须为 List、Create、Delete 或 Run。".to_owned(),
        );
    }
    for switch in [
        "FeatureClean",
        "FeatureEmptyDirs",
        "FeatureShortcuts",
        "FeatureRegistryCleanup",
        "FeatureUninstallStd",
        "PermanentDelete",
        "RecycleBin",
    ] {
        if has(switch) && value(switch).is_some() {
            return Err(format!(
                "ScheduledCleanupTasks 开关 -{switch} 不接受参数值。"
            ));
        }
    }
    match action.as_str() {
        "list" => {
            if params
                .keys()
                .any(|name| !name.eq_ignore_ascii_case("Action"))
            {
                return Err("List 操作不接受任务、计划或授权参数。".to_owned());
            }
            Ok(ScheduledCleanupTaskRequest::List)
        }
        "delete" | "run" => {
            if params.keys().any(|name| {
                [
                    "ScheduleType",
                    "ScheduleInterval",
                    "ScheduleTime",
                    "ScheduleWeekday",
                    "FeatureClean",
                    "FeatureEmptyDirs",
                    "FeatureShortcuts",
                    "FeatureRegistryCleanup",
                    "FeatureUninstallStd",
                    "PermanentDelete",
                    "RecycleBin",
                ]
                .iter()
                .any(|field| name.eq_ignore_ascii_case(field))
            }) {
                return Err("Delete/Run 操作只接受任务名和授权参数。".to_owned());
            }
            let name =
                value("TaskName").ok_or_else(|| "Delete/Run 操作需要 -TaskName。".to_owned())?;
            if name.trim().is_empty() {
                return Err("Delete/Run 操作需要非空的 -TaskName。".to_owned());
            }
            let name =
                normalize_scheduled_cleanup_task_name(name).map_err(|error| error.to_string())?;
            if action == "delete" {
                Ok(ScheduledCleanupTaskRequest::Delete(name))
            } else {
                Ok(ScheduledCleanupTaskRequest::Run(name))
            }
        }
        "create" => {
            if has("PermanentDelete") && has("RecycleBin") {
                return Err("Create 不能同时指定 PermanentDelete 和 RecycleBin。".to_owned());
            }
            let name = normalize_scheduled_cleanup_task_name(value("TaskName").unwrap_or_default())
                .map_err(|error| error.to_string())?;
            let schedule_type = value("ScheduleType")
                .ok_or_else(|| "Create 操作需要 -ScheduleType。".to_owned())?
                .trim()
                .to_ascii_lowercase();
            let interval = value("ScheduleInterval")
                .unwrap_or("1")
                .parse::<u16>()
                .map_err(|_| "ScheduleInterval 必须是正整数。".to_owned())?;
            let time = value("ScheduleTime").unwrap_or_default().trim().to_owned();
            let schedule = match schedule_type.as_str() {
                "daily" => ScheduledCleanupSchedule::Daily { interval, time },
                "weekly" => {
                    let weekday = match value("ScheduleWeekday")
                        .unwrap_or("周一")
                        .trim()
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "周日" | "sun" | "sunday" => ScheduledCleanupWeekday::Sunday,
                        "周一" | "mon" | "monday" => ScheduledCleanupWeekday::Monday,
                        "周二" | "tue" | "tuesday" => ScheduledCleanupWeekday::Tuesday,
                        "周三" | "wed" | "wednesday" => ScheduledCleanupWeekday::Wednesday,
                        "周四" | "thu" | "thursday" => ScheduledCleanupWeekday::Thursday,
                        "周五" | "fri" | "friday" => ScheduledCleanupWeekday::Friday,
                        "周六" | "sat" | "saturday" => ScheduledCleanupWeekday::Saturday,
                        _ => return Err("ScheduleWeekday 不是有效的星期。".to_owned()),
                    };
                    ScheduledCleanupSchedule::Weekly {
                        interval,
                        weekday,
                        time,
                    }
                }
                "hourly" => ScheduledCleanupSchedule::Hourly {
                    interval,
                    start_time: time,
                },
                "minute" => ScheduledCleanupSchedule::Minute {
                    interval,
                    start_time: time,
                },
                "logon" => ScheduledCleanupSchedule::Logon,
                _ => {
                    return Err(
                        "ScheduleType 必须为 Daily、Weekly、Hourly、Minute 或 Logon。".to_owned(),
                    )
                }
            };
            if schedule_type != "weekly" && has("ScheduleWeekday") {
                return Err("ScheduleWeekday 只适用于 Weekly 计划。".to_owned());
            }
            if schedule_type == "logon" && has("ScheduleTime") {
                return Err("Logon 计划不接受 ScheduleTime。".to_owned());
            }
            if schedule_type == "logon" && has("ScheduleInterval") {
                return Err("Logon 计划不接受 ScheduleInterval。".to_owned());
            }
            let mut features = std::collections::BTreeSet::new();
            for (parameter, feature) in [
                ("FeatureClean", "clean"),
                ("FeatureEmptyDirs", "empty_dirs"),
                ("FeatureShortcuts", "shortcuts"),
                ("FeatureRegistryCleanup", "registry_cleanup"),
                ("FeatureUninstallStd", "uninstall_std"),
            ] {
                if has(parameter) {
                    features.insert(feature);
                }
            }
            if features.is_empty() {
                features.insert("clean");
            }
            let deletion_mode = if has("PermanentDelete") {
                ScheduledCleanupDeletionMode::PermanentDelete
            } else if has("RecycleBin") {
                ScheduledCleanupDeletionMode::RecycleBin
            } else {
                ScheduledCleanupDeletionMode::RustQuarantine
            };
            schedule
                .schtasks_arguments()
                .map_err(|error| error.to_string())?;
            Ok(ScheduledCleanupTaskRequest::Create(ScheduledCleanupTask {
                name,
                schedule,
                features,
                deletion_mode,
            }))
        }
        _ => unreachable!("action checked above"),
    }
}

fn run_scheduled_cleanup_tasks(
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    let request = validate_scheduled_cleanup_task_request(params).map_err(|error| (2, error))?;
    let manager = WindowsScheduledCleanupTaskManager;
    match request {
        ScheduledCleanupTaskRequest::List => {
            let tasks = manager.list().map_err(|error| (1, error.to_string()))?;
            if tasks.is_empty() {
                println!("没有找到 C Cleaner Plus 定时任务。");
            } else {
                for task in tasks {
                    println!(
                        "{}；状态：{}；下次运行：{}；上次运行：{}；上次结果：{}；计划：{}",
                        task.name,
                        task.state,
                        empty_to_unknown(&task.next_run),
                        task.last_run_text(),
                        empty_to_unknown(&task.last_result),
                        empty_to_unknown(&task.schedule)
                    );
                }
            }
            Ok(())
        }
        ScheduledCleanupTaskRequest::Create(task) => {
            manager
                .create(&task)
                .map_err(|error| (1, error.to_string()))?;
            println!("定时清理任务已创建：{}。", task.name);
            Ok(())
        }
        ScheduledCleanupTaskRequest::Delete(name) => {
            manager
                .delete(&name)
                .map_err(|error| (1, error.to_string()))?;
            println!("定时清理任务已删除：{name}。这个操作不会删除既有日志文件。");
            Ok(())
        }
        ScheduledCleanupTaskRequest::Run(name) => {
            manager.run(&name).map_err(|error| (1, error.to_string()))?;
            println!("定时清理任务已触发：{name}。可稍后查看任务日志。");
            Ok(())
        }
    }
}

fn empty_to_unknown(value: &str) -> &str {
    let value = value.trim();
    if value.is_empty() {
        "未知"
    } else {
        value
    }
}

fn validate_scheduled_cleanup(
    params: &BTreeMap<String, Option<String>>,
) -> Result<
    (
        String,
        std::collections::BTreeSet<&'static str>,
        ScheduledCleanupDeletionMode,
    ),
    String,
> {
    let allowed = [
        "Apply",
        "ConfirmationPhrase",
        "TaskName",
        "FeatureClean",
        "FeatureEmptyDirs",
        "FeatureShortcuts",
        "FeatureRegistryCleanup",
        "FeatureUninstallStd",
        "PermanentDelete",
        "RecycleBin",
    ];
    if let Some(name) = params.keys().find(|name| {
        !allowed
            .iter()
            .any(|allowed| name.eq_ignore_ascii_case(allowed))
    }) {
        return Err(format!("ScheduledCleanup 不支持参数 -{name}。"));
    }
    if !params.keys().any(|name| name.eq_ignore_ascii_case("Apply")) {
        return Err("ScheduledCleanup 需要明确提供 -Apply。".to_owned());
    }
    for switch in [
        "Apply",
        "FeatureClean",
        "FeatureEmptyDirs",
        "FeatureShortcuts",
        "FeatureRegistryCleanup",
        "FeatureUninstallStd",
        "PermanentDelete",
        "RecycleBin",
    ] {
        if params
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case(switch) && value.is_some())
        {
            return Err(format!("ScheduledCleanup 开关 -{switch} 不接受参数值。"));
        }
    }
    let permanent_delete = params
        .keys()
        .any(|name| name.eq_ignore_ascii_case("PermanentDelete"));
    let recycle_bin = params
        .keys()
        .any(|name| name.eq_ignore_ascii_case("RecycleBin"));
    if permanent_delete && recycle_bin {
        return Err(
            "ScheduledCleanup 的 -PermanentDelete 与 -RecycleBin 不能同时使用。".to_owned(),
        );
    }
    let deletion_mode = if permanent_delete {
        ScheduledCleanupDeletionMode::PermanentDelete
    } else if recycle_bin {
        ScheduledCleanupDeletionMode::RecycleBin
    } else {
        ScheduledCleanupDeletionMode::RustQuarantine
    };
    let confirmation = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("ConfirmationPhrase"))
        .and_then(|(_, value)| value.as_deref());
    if confirmation != Some(SCHEDULED_CLEANUP_CONFIRMATION) {
        return Err(format!(
            "ScheduledCleanup 执行前必须提供 -ConfirmationPhrase {SCHEDULED_CLEANUP_CONFIRMATION}。"
        ));
    }
    let mut features = std::collections::BTreeSet::new();
    for (parameter, feature) in [
        ("FeatureClean", "clean"),
        ("FeatureEmptyDirs", "empty_dirs"),
        ("FeatureShortcuts", "shortcuts"),
        ("FeatureRegistryCleanup", "registry_cleanup"),
        ("FeatureUninstallStd", "uninstall_std"),
    ] {
        if params
            .keys()
            .any(|name| name.eq_ignore_ascii_case(parameter))
        {
            features.insert(feature);
        }
    }
    if features.is_empty() {
        features.insert("clean");
    }
    let task_name = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("TaskName"))
        .and_then(|(_, value)| value.as_deref())
        .unwrap_or_default()
        .trim()
        .to_owned();
    if task_name.chars().count() > 256 || task_name.chars().any(char::is_control) {
        return Err("TaskName 长度或内容无效。".to_owned());
    }
    Ok((task_name, features, deletion_mode))
}

fn run_scheduled_cleanup(
    task_name: &str,
    features: &std::collections::BTreeSet<&'static str>,
    deletion_mode: ScheduledCleanupDeletionMode,
) -> Result<(), (u8, String)> {
    use app_core::drive_roots::DriveRootsProvider;
    use app_core::empty_directory_cleanup::{
        prepare_empty_directory_removal, EmptyDirectoryRemover, EMPTY_DIRECTORY_CLEAN_CONFIRMATION,
    };
    use app_core::invalid_shortcut_scan::{
        prepare_invalid_shortcut_quarantine, INVALID_SHORTCUT_CLEAN_CONFIRMATION,
    };
    use app_core::stale_uninstall_registry::StaleUninstallScanner;
    use app_core::{
        empty_directory_cleanup::EmptyDirectoryScanner,
        invalid_shortcut_scan::InvalidShortcutScanner,
    };
    use app_platform_windows::{
        WindowsDriveRoots, WindowsEmptyDirectoryManager, WindowsInvalidShortcutScanner,
        WindowsStaleUninstallScanner,
    };
    use std::collections::BTreeSet;

    if !WindowsPlatform
        .snapshot()
        .map_err(|error| (1, error.to_string()))?
        .elevated
    {
        return Err((2, "C Cleaner Plus 定时清理需要以最高权限运行。".to_owned()));
    }
    println!(
        "C Cleaner Plus 定时任务开始：{}；功能：{}。",
        if task_name.is_empty() {
            "未命名任务"
        } else {
            task_name
        },
        features.iter().copied().collect::<Vec<_>>().join(", ")
    );
    let started_at = std::time::SystemTime::now();
    let started_epoch = started_at
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut log_lines = vec![format!(
        "[定时任务] 开始执行（Unix 时间戳 {started_epoch}）；任务：{}；功能：{}。",
        if task_name.is_empty() {
            "未命名任务"
        } else {
            task_name
        },
        features.iter().copied().collect::<Vec<_>>().join(", ")
    )];
    let mut failures = Vec::new();
    if features.contains("clean") {
        if let Err((_, error)) = run_clean_for_scheduled_mode(deletion_mode, &mut log_lines) {
            let failure = format!("常规清理：{error}");
            log_lines.push(format!("[失败] {failure}"));
            failures.push(failure);
        } else {
            log_lines.push("[常规清理] 执行完成。".to_owned());
        }
    }
    let cancellation = app_core::cancellation::CancellationToken::default();
    let drive_roots = WindowsDriveRoots.available_roots();
    if features.contains("empty_dirs") {
        let result = (|| -> Result<(), String> {
            let preview = WindowsEmptyDirectoryManager.scan(&drive_roots, &cancellation);
            if preview.cancelled || preview.configuration_error.is_some() {
                return Err("扫描未完整完成，未删除目录。".to_owned());
            }
            let selected = preview
                .candidates
                .iter()
                .map(|candidate| candidate.path.clone())
                .collect::<BTreeSet<_>>();
            if selected.is_empty() {
                println!("定时空目录清理：没有发现候选。");
                log_lines.push("[空目录清理] 没有发现候选。".to_owned());
                return Ok(());
            }
            let current = WindowsEmptyDirectoryManager.scan(&drive_roots, &cancellation);
            let approved = prepare_empty_directory_removal(
                &preview,
                &current,
                &selected,
                EMPTY_DIRECTORY_CLEAN_CONFIRMATION,
            )
            .map_err(|error| error.to_string())?;
            if deletion_mode == ScheduledCleanupDeletionMode::RecycleBin {
                let result = WindowsCleanupExecutor
                    .dispose_for_scheduled_task(&approved, false)
                    .map_err(|error| error.to_string())?;
                let succeeded = result.items.iter().filter(|item| item.succeeded).count();
                let failed = result.items.len().saturating_sub(succeeded);
                let message = format!("移入回收站 {succeeded} 项，失败 {failed} 项。");
                println!("定时空目录清理：{message}");
                log_lines.push(format!("[空目录清理] {message}"));
                for item in result.items {
                    log_lines.push(format!("[空目录处置] {}：{}", item.path, item.message));
                }
                if failed == 0 {
                    Ok(())
                } else {
                    Err(format!("部分完成：{message}"))
                }
            } else {
                let result = WindowsEmptyDirectoryManager.remove_empty_directories(&approved);
                println!(
                    "定时空目录清理：删除 {} 项，跳过 {} 项，失败 {} 项。",
                    result.removed_paths.len(),
                    result.skipped_paths.len(),
                    result.failures.len()
                );
                log_lines.push(format!(
                    "[空目录清理] 删除 {} 项，跳过 {} 项，失败 {} 项。",
                    result.removed_paths.len(),
                    result.skipped_paths.len(),
                    result.failures.len()
                ));
                if result.failures.is_empty() {
                    Ok(())
                } else {
                    Err(format!("部分完成：{}", result.failures.join("；")))
                }
            }
        })();
        if let Err(error) = result {
            let failure = format!("空目录清理：{error}");
            log_lines.push(format!("[失败] {failure}"));
            failures.push(failure);
        }
    }
    if features.contains("shortcuts") {
        let result = (|| -> Result<(), String> {
            let preview = WindowsInvalidShortcutScanner.scan(&drive_roots, &cancellation);
            if preview.cancelled || preview.configuration_error.is_some() {
                return Err("扫描未完整完成，未隔离文件。".to_owned());
            }
            let selected = preview
                .candidates
                .iter()
                .map(|candidate| candidate.file.path.clone())
                .collect::<BTreeSet<_>>();
            if selected.is_empty() {
                println!("定时无效快捷方式清理：没有发现候选。");
                log_lines.push("[无效快捷方式隔离] 没有发现候选。".to_owned());
                return Ok(());
            }
            let current = WindowsInvalidShortcutScanner.scan(&drive_roots, &cancellation);
            let approved = prepare_invalid_shortcut_quarantine(
                &preview,
                &current,
                &selected,
                INVALID_SHORTCUT_CLEAN_CONFIRMATION,
            )
            .map_err(|error| error.to_string())?;
            match deletion_mode {
                ScheduledCleanupDeletionMode::RustQuarantine => {
                    let result = WindowsCleanupExecutor
                        .quarantine(&approved, &OperationId::new().to_string(), false)
                        .map_err(|error| error.to_string())?;
                    println!(
                        "定时无效快捷方式隔离：成功 {} 项，{} 字节；清单：{}。",
                        result.moved_file_count,
                        result.moved_byte_count,
                        redact_cli_path(&result.manifest_path)
                    );
                    log_lines.push(format!(
                        "[无效快捷方式隔离] 成功 {} 项，{} 字节；清单：{}。",
                        result.moved_file_count,
                        result.moved_byte_count,
                        redact_cli_path(&result.manifest_path)
                    ));
                    Ok(())
                }
                ScheduledCleanupDeletionMode::PermanentDelete
                | ScheduledCleanupDeletionMode::RecycleBin => {
                    let permanent_delete =
                        deletion_mode == ScheduledCleanupDeletionMode::PermanentDelete;
                    let result = WindowsCleanupExecutor
                        .dispose_for_scheduled_task(&approved, permanent_delete)
                        .map_err(|error| error.to_string())?;
                    let succeeded = result.items.iter().filter(|item| item.succeeded).count();
                    let failed = result.items.len().saturating_sub(succeeded);
                    let bytes = result
                        .items
                        .iter()
                        .filter(|item| item.succeeded)
                        .fold(0u64, |total, item| total.saturating_add(item.byte_count));
                    let mode = if permanent_delete {
                        "永久删除"
                    } else {
                        "移入回收站"
                    };
                    let message =
                        format!("{mode} {succeeded} 项（{bytes} 字节），失败 {failed} 项。");
                    println!("定时无效快捷方式处置：{message}");
                    log_lines.push(format!("[无效快捷方式处置] {message}"));
                    for item in result.items {
                        log_lines.push(format!("[快捷方式处置] {}：{}", item.path, item.message));
                    }
                    if failed == 0 {
                        Ok(())
                    } else {
                        Err(format!("部分完成：{message}"))
                    }
                }
            }
        })();
        if let Err(error) = result {
            let failure = format!("无效快捷方式：{error}");
            log_lines.push(format!("[失败] {failure}"));
            failures.push(failure);
        }
    }
    if features.contains("registry_cleanup") {
        let audit = WindowsStaleUninstallScanner.scan();
        println!(
            "定时卸载注册表检查（仅报告）：发现 {} 项，扫描错误 {} 项；未修改注册表。",
            audit.entries.len(),
            audit.scan_errors.len()
        );
        log_lines.push(format!(
            "[卸载注册表检查，仅报告] 发现 {} 项，扫描错误 {} 项；未修改注册表。",
            audit.entries.len(),
            audit.scan_errors.len()
        ));
        for entry in audit.entries {
            println!(
                "疑似残留：{}；{}。",
                entry.registry_path, entry.install_location
            );
            log_lines.push(format!(
                "[疑似残留] {}；{}。",
                entry.registry_path, entry.install_location
            ));
        }
    }
    if features.contains("uninstall_std") {
        let result = (|| -> Result<_, String> {
            if task_name.trim().is_empty() {
                return Err("缺少任务名，无法安全读取对应的卸载目标预设。".to_owned());
            }
            let presets = WindowsScheduledCleanupPresetStore
                .load_all()
                .map_err(|error| error.to_string())?;
            let preset = presets
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(task_name.trim()))
                .map(|(_, preset)| preset)
                .ok_or_else(|| "未找到该计划任务的卸载目标预设，已停止卸载。".to_owned())?;
            if preset.uninstall_application_count == 0 {
                return Err("卸载目标列表为空，已停止卸载。".to_owned());
            }
            if preset.uninstall_applications.len() != preset.uninstall_application_count {
                return Err(format!(
                    "卸载目标中有 {} 项无法识别，已停止整个卸载步骤以避免静默遗漏。",
                    preset.uninstall_application_count - preset.uninstall_applications.len()
                ));
            }
            let summary = WindowsScheduledStandardUninstaller
                .run(
                    &preset.uninstall_applications,
                    preset.uninstall_prefer_silent,
                    preset.uninstall_timeout_seconds,
                )
                .map_err(|error| error.to_string())?;
            for detail in &summary.details {
                println!("{detail}");
                log_lines.push(format!("[标准应用卸载] {detail}"));
            }
            println!(
                "标准应用卸载：成功 {} 项，失败 {} 项，跳过 {} 项。",
                summary.succeeded, summary.failed, summary.skipped
            );
            log_lines.push(format!(
                "[标准应用卸载] 成功 {} 项，失败 {} 项，跳过 {} 项。",
                summary.succeeded, summary.failed, summary.skipped
            ));
            if summary.failed > 0 {
                return Err(format!("{} 项应用卸载失败。", summary.failed));
            }
            Ok(())
        })();
        if let Err(error) = result {
            let failure = format!("标准应用卸载：{error}");
            log_lines.push(format!("[失败] {failure}"));
            failures.push(failure);
        }
    }
    println!("C Cleaner Plus 定时任务结束：失败 {} 项。", failures.len());
    let elapsed = started_at.elapsed().unwrap_or_default().as_secs_f64();
    log_lines.push(format!(
        "[定时任务] 执行结束；失败 {} 项；耗时 {:.1} 秒。",
        failures.len(),
        elapsed
    ));
    write_scheduled_cleanup_log(&log_lines).map_err(|error| (1, error))?;
    if failures.is_empty() {
        Ok(())
    } else {
        Err((1, failures.join("\n")))
    }
}

fn write_scheduled_cleanup_log(lines: &[String]) -> Result<(), String> {
    use std::io::Write;

    let log_directory = app_platform_windows::current_ccleaner_data_directory()
        .map_err(|error| format!("无法读取 Cleaner Plus 数据目录：{error}"))?
        .join("scheduled_logs");
    std::fs::create_dir_all(&log_directory)
        .map_err(|error| format!("无法创建定时清理日志目录：{error}"))?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let filename = format!("scheduled_clean_{timestamp}_{}.log", std::process::id());
    let final_path = log_directory.join(filename);
    let temporary_path = log_directory.join(format!(
        ".scheduled_clean_{timestamp}_{}.tmp",
        std::process::id()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)
        .map_err(|error| format!("无法创建定时清理日志临时文件：{error}"))?;
    let contents = format!("{}\n", lines.join("\n"));
    if let Err(error) = file
        .write_all(contents.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(&temporary_path);
        return Err(format!("无法写入定时清理日志：{error}"));
    }
    drop(file);
    if let Err(error) = std::fs::rename(&temporary_path, &final_path) {
        let _ = std::fs::remove_file(&temporary_path);
        return Err(format!("无法完成定时清理日志保存：{error}"));
    }
    println!(
        "定时清理日志：{}。",
        redact_cli_path(&final_path.to_string_lossy())
    );
    Ok(())
}

fn validate_restore_authorization(
    params: &BTreeMap<String, Option<String>>,
) -> Result<bool, String> {
    if !params.keys().any(|name| name.eq_ignore_ascii_case("Apply")) {
        return Err("还原操作需要明确提供 -Apply。".to_owned());
    }
    let phrase = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("ConfirmationPhrase"))
        .and_then(|(_, value)| value.as_deref());
    if phrase != Some("RESTORE-CLEANUP") {
        return Err("还原前必须提供 -ConfirmationPhrase RESTORE-CLEANUP。".to_owned());
    }
    Ok(true)
}

fn run_clean(
    apply: bool,
    empty_recycle_bin: bool,
    config_directory: Option<&Path>,
) -> Result<(), (u8, String)> {
    run_clean_with_scheduled_mode(apply, empty_recycle_bin, None, None, config_directory)
}

fn run_clean_for_scheduled_mode(
    deletion_mode: ScheduledCleanupDeletionMode,
    log_lines: &mut Vec<String>,
) -> Result<(), (u8, String)> {
    run_clean_with_scheduled_mode(true, false, Some(deletion_mode), Some(log_lines), None)
}

fn run_clean_with_scheduled_mode(
    apply: bool,
    empty_recycle_bin: bool,
    scheduled_mode: Option<ScheduledCleanupDeletionMode>,
    mut scheduled_log_lines: Option<&mut Vec<String>>,
    config_directory: Option<&Path>,
) -> Result<(), (u8, String)> {
    use app_core::installed_applications::InstalledApplicationsProvider;
    use app_core::platform::PlatformInfo;
    use app_core::system_audit::SystemMetricsProvider;
    let metrics = WindowsSystemMetrics
        .collect()
        .map_err(|error| (1, error.to_string()))?;
    let applications = WindowsInstalledApplications.collect_with_config_directory(
        &metrics.system_drive.root,
        Some("D:\\"),
        config_directory,
    );
    if config_directory.is_some() {
        if let Some(error) = applications.configuration_error.as_ref() {
            return Err((2, format!("MigrationAllowlist 配置无效：{error}")));
        }
    }
    let cleanup = WindowsCleanupAudit
        .collect_with_config_directory(&metrics.system_drive.root, config_directory);
    if let Some(error) = cleanup.configuration_error.as_ref() {
        return Err((2, format!("清理策略配置无效：{error}")));
    }
    println!(
        "清理{}：{} 个候选文件，约 {} 字节。",
        if apply { "执行" } else { "预览" },
        cleanup.candidates.len(),
        cleanup
            .candidates
            .iter()
            .fold(0u64, |total, candidate| total
                .saturating_add(candidate.byte_count))
    );
    for candidate in &cleanup.candidates {
        println!(
            "候选：{}；{} 字节；类别：{}。",
            redact_cli_path(&candidate.path),
            candidate.byte_count,
            candidate.category
        );
    }
    for error in &cleanup.scan_errors {
        println!("扫描受限：{}", redact_cli_path(error));
    }
    if !apply {
        if !applications.ready_for_cleanup {
            println!("清理暂不可执行：仍有未确认应用或迁移候选。未修改任何文件。");
        }
        return Ok(());
    }
    if !WindowsPlatform
        .snapshot()
        .map_err(|error| (1, error.to_string()))?
        .elevated
    {
        return Err((2, "执行清理需要以管理员身份运行。".to_owned()));
    }
    if !applications.ready_for_cleanup {
        return Err((
            2,
            format!(
                "清理已阻止：未确认安装应用 {} 项，待迁移候选 {} 项。",
                applications.unacknowledged_installed_count,
                applications.pending_portable_candidates_count
            ),
        ));
    }
    let run_id = OperationId::new().to_string();
    match scheduled_mode {
        Some(ScheduledCleanupDeletionMode::PermanentDelete) => {
            let result = WindowsCleanupExecutor
                .dispose_for_scheduled_task(&cleanup.candidates, true)
                .map_err(|error| (2, error.to_string()))?;
            report_scheduled_cleanup_disposition(result, scheduled_log_lines.take())
        }
        Some(ScheduledCleanupDeletionMode::RecycleBin) => {
            let result = WindowsCleanupExecutor
                .dispose_for_scheduled_task(&cleanup.candidates, false)
                .map_err(|error| (2, error.to_string()))?;
            report_scheduled_cleanup_disposition(result, scheduled_log_lines.take())
        }
        Some(ScheduledCleanupDeletionMode::RustQuarantine) | None => {
            let result = WindowsCleanupExecutor
                .quarantine(&cleanup.candidates, &run_id, empty_recycle_bin)
                .map_err(|error| (2, error.to_string()))?;
            let failure_count = result
                .files
                .iter()
                .filter(|file| file.quarantine_path.is_none())
                .count();
            println!(
                "隔离完成：成功 {} 个文件（{} 字节）；失败 {} 个；回收站：{}。清单：{}",
                result.moved_file_count,
                result.moved_byte_count,
                failure_count,
                result.recycle_bin_status,
                redact_cli_path(&result.manifest_path)
            );
            if failure_count > 0 || result.recycle_bin_status.starts_with("Failed:") {
                return Err(if result.moved_file_count > 0 {
                    (1, "清理部分完成，请检查隔离清单和失败项。".to_owned())
                } else {
                    (2, "清理失败，请检查隔离清单和失败项。".to_owned())
                });
            }
            Ok(())
        }
    }
}

fn report_scheduled_cleanup_disposition(
    result: app_core::cleanup_operation::ScheduledCleanupDispositionResult,
    mut log_lines: Option<&mut Vec<String>>,
) -> Result<(), (u8, String)> {
    let succeeded = result.items.iter().filter(|item| item.succeeded).count();
    let failed = result.items.len().saturating_sub(succeeded);
    let bytes = result
        .items
        .iter()
        .filter(|item| item.succeeded)
        .fold(0u64, |total, item| total.saturating_add(item.byte_count));
    let mode = if result.permanent_delete {
        "永久删除"
    } else {
        "移入回收站"
    };
    let summary =
        format!("计划任务{mode}：成功 {succeeded} 项（{bytes} 字节），失败 {failed} 项。");
    println!("{summary}");
    if let Some(log_lines) = log_lines.as_deref_mut() {
        log_lines.push(format!("[常规清理] {summary}"));
    }
    for item in result.items {
        let detail = format!("{}：{}", redact_cli_path(&item.path), item.message);
        println!("{detail}");
        if let Some(log_lines) = log_lines.as_deref_mut() {
            log_lines.push(format!("[清理处置] {detail}"));
        }
    }
    if failed == 0 {
        Ok(())
    } else if succeeded > 0 {
        Err((1, format!("计划任务{mode}部分完成，请检查失败项。")))
    } else {
        Err((2, format!("计划任务{mode}未能处置任何候选。")))
    }
}

fn run_restore_cleanup(manifest_path: &str) -> Result<(), (u8, String)> {
    let result = WindowsCleanupExecutor
        .restore(manifest_path)
        .map_err(|error| (2, error.to_string()))?;
    let failure_count = result.files.iter().filter(|file| !file.restored).count();
    println!(
        "隔离还原：成功 {} 个文件（{} 字节），失败 {} 个；清单：{}",
        result.moved_file_count,
        result.moved_byte_count,
        failure_count,
        redact_cli_path(&result.manifest_path)
    );
    for file in result.files {
        println!("{}：{}", redact_cli_path(&file.source_path), file.message);
    }
    if failure_count > 0 {
        return Err(if result.moved_file_count > 0 {
            (1, "隔离还原部分完成；请检查失败项和清单。".to_owned())
        } else {
            (2, "隔离还原失败；请检查失败项和清单。".to_owned())
        });
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            if !message.is_empty() {
                eprintln!("{message}");
            }
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        as_release_preparation_step, extract_kudu_config_cli_args, extract_kudu_cve_cli_args,
        extract_kudu_debloat_cli_args, extract_kudu_disk_cli_args, extract_kudu_drivers_cli_args,
        extract_kudu_gpu_restart_cli_args, extract_kudu_history_cli_args,
        extract_kudu_leftovers_cli_args, extract_kudu_malware_cli_args,
        extract_kudu_metrics_cli_args, extract_kudu_metrics_server_cli_args,
        extract_kudu_network_cli_args, extract_kudu_perf_cli_args, extract_kudu_privacy_cli_args,
        extract_kudu_programs_cli_args, extract_kudu_registry_cli_args,
        extract_kudu_restore_point_cli_args, extract_kudu_services_cli_args,
        extract_kudu_startup_cli_args, extract_kudu_updates_cli_args,
        extract_kudu_winre_status_cli_args, load_win11_debloat_cli_profile, parse_args,
        parse_clamav_scan_request, parse_combined_scan_request, parse_defender_management_request,
        parse_defender_scan_request, parse_defender_update_request,
        parse_high_resource_process_request, parse_software_update_request,
        parse_win11_debloat_app_selection, parse_win11_debloat_app_selection_for_indices,
        parse_yarax_scan_request, run_prepare_migration, software_update_exit_code,
        validate_clean_authorization, validate_data_migration_authorization,
        validate_portable_migration_authorization,
        validate_portable_migration_restore_authorization, validate_restore_authorization,
        validate_rootkit_params, validate_scheduled_cleanup,
        validate_scheduled_cleanup_task_request, validate_win11_apply_authorization,
        validate_win11_debloat_cli_params, validate_win11_revert_authorization,
        win11_debloat_restore_diff_lines, DefenderScanLevel, Mode, ScheduledCleanupDeletionMode,
        ScheduledCleanupTaskRequest, SoftwareUpdateRequest, SoftwareUpdateStatus,
    };
    use std::path::PathBuf;

    #[test]
    fn extracts_startup_cli_after_global_options() {
        assert_eq!(
            extract_kudu_startup_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "startup".to_owned(),
                "list".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "list".to_owned()])
        );
        assert_eq!(
            extract_kudu_startup_cli_args(&[
                "--cli".to_owned(),
                "--quiet".to_owned(),
                "startup".to_owned(),
                "disable".to_owned(),
                "OneDrive".to_owned(),
            ]),
            Some(vec![
                "--quiet".to_owned(),
                "disable".to_owned(),
                "OneDrive".to_owned(),
            ])
        );
        assert_eq!(
            extract_kudu_startup_cli_args(&[
                "--cli".to_owned(),
                "debloat".to_owned(),
                "scan".to_owned(),
            ]),
            None
        );
        assert_eq!(
            extract_kudu_perf_cli_args(
                &["--cli".to_owned(), "perf".to_owned(), "info".to_owned(),]
            ),
            Some(vec!["info".to_owned()])
        );
        assert_eq!(
            extract_kudu_history_cli_args(&[
                "--cli".to_owned(),
                "history".to_owned(),
                "list".to_owned(),
            ]),
            Some(vec!["list".to_owned()])
        );
        assert_eq!(
            extract_kudu_metrics_cli_args(&[
                "--cli".to_owned(),
                "metrics".to_owned(),
                "--json".to_owned(),
            ]),
            Some(vec!["--json".to_owned()])
        );
        assert_eq!(
            extract_kudu_metrics_server_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "metrics-server".to_owned(),
                "--port".to_owned(),
                "9200".to_owned(),
            ]),
            Some(vec![
                "--json".to_owned(),
                "--port".to_owned(),
                "9200".to_owned(),
            ])
        );
        assert_eq!(
            extract_kudu_config_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "config".to_owned(),
                "get".to_owned(),
                "cloud.apiKey".to_owned(),
            ]),
            Some(vec![
                "--json".to_owned(),
                "get".to_owned(),
                "cloud.apiKey".to_owned(),
            ])
        );
        assert_eq!(
            extract_kudu_services_cli_args(&[
                "--cli".to_owned(),
                "services".to_owned(),
                "scan".to_owned(),
            ]),
            Some(vec!["scan".to_owned()])
        );
        assert_eq!(
            extract_kudu_programs_cli_args(&[
                "--cli".to_owned(),
                "programs".to_owned(),
                "list".to_owned(),
            ]),
            Some(vec!["list".to_owned()])
        );
        assert_eq!(
            extract_kudu_disk_cli_args(&[
                "--cli".to_owned(),
                "disk".to_owned(),
                "drives".to_owned(),
            ]),
            Some(vec!["drives".to_owned()])
        );
        assert_eq!(
            extract_kudu_network_cli_args(&[
                "--cli".to_owned(),
                "network".to_owned(),
                "scan".to_owned(),
            ]),
            Some(vec!["scan".to_owned()])
        );
        assert_eq!(
            extract_kudu_restore_point_cli_args(&[
                "--cli".to_owned(),
                "restore-point".to_owned(),
                "create".to_owned(),
            ]),
            Some(vec!["create".to_owned()])
        );
        assert_eq!(
            extract_kudu_winre_status_cli_args(&[
                "--cli".to_owned(),
                "repair".to_owned(),
                "winre-status".to_owned(),
            ]),
            Some(vec!["winre-status".to_owned()])
        );
        assert_eq!(
            extract_kudu_gpu_restart_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "repair".to_owned(),
                "gpu-restart".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "gpu-restart".to_owned()])
        );
        assert!(extract_kudu_winre_status_cli_args(&[
            "--cli".to_owned(),
            "repair".to_owned(),
            "gpu-restart".to_owned(),
        ])
        .is_none());
    }

    #[test]
    fn routes_supported_driver_cli_actions_to_rust() {
        assert_eq!(
            extract_kudu_drivers_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "drivers".to_owned(),
                "scan".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "scan".to_owned()])
        );
        for action in ["clean", "check-updates", "update", "ignore", "unignore"] {
            assert_eq!(
                extract_kudu_drivers_cli_args(&[
                    "--cli".to_owned(),
                    "drivers".to_owned(),
                    action.to_owned(),
                ]),
                Some(vec![action.to_owned()])
            );
        }
    }

    #[test]
    fn routes_registry_scan_and_fix_to_the_rust_kudu_cli() {
        assert_eq!(
            extract_kudu_registry_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "registry".to_owned(),
                "scan".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "scan".to_owned()])
        );
        assert_eq!(
            extract_kudu_registry_cli_args(&[
                "--cli".to_owned(),
                "registry".to_owned(),
                "scan".to_owned(),
                "--quiet".to_owned(),
            ]),
            Some(vec!["scan".to_owned(), "--quiet".to_owned()])
        );
        assert_eq!(
            extract_kudu_registry_cli_args(&[
                "--cli".to_owned(),
                "registry".to_owned(),
                "fix".to_owned(),
                "--all".to_owned(),
            ]),
            Some(vec!["fix".to_owned(), "--all".to_owned()])
        );
        assert_eq!(
            extract_kudu_registry_cli_args(&[
                "--cli".to_owned(),
                "registry".to_owned(),
                "unknown".to_owned(),
            ]),
            None
        );
    }

    #[test]
    fn routes_privacy_scan_and_apply_to_the_rust_kudu_cli() {
        assert_eq!(
            extract_kudu_privacy_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "privacy".to_owned(),
                "scan".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "scan".to_owned()])
        );
        assert_eq!(
            extract_kudu_privacy_cli_args(&[
                "--cli".to_owned(),
                "privacy".to_owned(),
                "apply".to_owned(),
                "--all".to_owned(),
            ]),
            Some(vec!["apply".to_owned(), "--all".to_owned()])
        );
    }

    #[test]
    fn routes_debloat_commands_to_the_rust_kudu_cli() {
        assert_eq!(
            extract_kudu_debloat_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "debloat".to_owned(),
                "scan".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "scan".to_owned()])
        );
        assert_eq!(
            extract_kudu_debloat_cli_args(&[
                "--cli".to_owned(),
                "debloat".to_owned(),
                "remove".to_owned(),
                "--all".to_owned(),
            ]),
            Some(vec!["remove".to_owned(), "--all".to_owned()])
        );
    }

    #[test]
    fn routes_leftovers_scan_to_the_rust_kudu_cli() {
        assert_eq!(
            extract_kudu_leftovers_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "leftovers".to_owned(),
                "scan".to_owned(),
                "--verbose".to_owned(),
            ]),
            Some(vec![
                "--json".to_owned(),
                "scan".to_owned(),
                "--verbose".to_owned(),
            ])
        );
    }

    #[test]
    fn win11_restore_cli_preview_exposes_telemetry_task_side_effects() {
        let diff = app_platform_windows::Win11DebloatRegistryRestoreDiff {
            telemetry_task_snapshot_available: true,
            telemetry_tasks_to_enable: 3,
            ..Default::default()
        };
        let lines = win11_debloat_restore_diff_lines(&diff, true);
        assert!(lines.iter().any(|line| line.contains("重新启用 3 项")));
        assert!(win11_debloat_restore_diff_lines(&diff, false)
            .iter()
            .all(|line| !line.contains("计划任务差异")));

        let old_backup_diff = app_platform_windows::Win11DebloatRegistryRestoreDiff::default();
        assert!(win11_debloat_restore_diff_lines(&old_backup_diff, true)
            .iter()
            .any(|line| line.contains("没有计划任务快照")));
    }

    #[test]
    fn routes_updates_commands_to_the_rust_kudu_cli() {
        assert_eq!(
            extract_kudu_updates_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "updates".to_owned(),
                "check".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "check".to_owned()])
        );
        assert_eq!(
            extract_kudu_updates_cli_args(&[
                "--cli".to_owned(),
                "updates".to_owned(),
                "run".to_owned(),
                "Example.App".to_owned(),
            ]),
            Some(vec!["run".to_owned(), "Example.App".to_owned()])
        );
    }

    #[test]
    fn routes_cve_list_to_the_rust_kudu_cli() {
        assert_eq!(
            extract_kudu_cve_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "cve".to_owned(),
                "list".to_owned(),
            ]),
            Some(vec!["--json".to_owned(), "list".to_owned()])
        );
    }

    #[test]
    fn routes_malware_quarantine_list_to_the_read_only_rust_cli() {
        assert_eq!(
            extract_kudu_malware_cli_args(&[
                "--cli".to_owned(),
                "--json".to_owned(),
                "malware".to_owned(),
                "quarantine".to_owned(),
                "list".to_owned(),
            ]),
            Some(vec![
                "--json".to_owned(),
                "quarantine".to_owned(),
                "list".to_owned(),
            ])
        );
    }

    use std::collections::BTreeMap;

    #[test]
    fn parser_recognizes_all_legacy_modes_without_running_them() {
        let modes = [
            "Audit",
            "Scan",
            "ClamScan",
            "CombinedScan",
            "HighResourceProcessCheck",
            "RootkitDetect",
            "DefenderManage",
            "PrepareMigration",
            "ApplyMigration",
            "SoftwareMove",
            "DataMigration",
            "Clean",
            "PrepareWin11Upgrade",
            "ApplyWin11UpgradeCompatibility",
            "RevertWin11UpgradeCompatibility",
            "UpdateDefinitions",
            "PrepareReleaseAssets",
            "RegisterAutoUpdate",
            "UnregisterAutoUpdate",
            "UpdateDefenderSignatures",
            "UpdateClamAVDatabase",
            "UpdateClamAVRuntime",
            "YaraXScan",
            "UpdateYaraXRuntime",
            "UpdateYaraXRules",
            "UpdateSoftware",
            "Win11Debloat",
        ];
        for mode in modes {
            let parsed =
                parse_args(["-Mode".to_owned(), mode.to_owned()]).expect("known mode parses");
            assert_eq!(parsed.mode, Mode::parse(mode).expect("mode listed"));
        }
    }

    #[test]
    fn release_asset_preparation_maps_partial_components_to_failure_exit_code() {
        let result = as_release_preparation_step(Err((1, "partial update".to_owned())));
        assert_eq!(result, Err((2, "partial update".to_owned())));
    }

    #[test]
    fn win11_debloat_cli_preview_rejects_mutating_and_unknown_parameters() {
        let mut params = BTreeMap::new();
        params.insert("Action".to_owned(), Some("Preview".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert("Action".to_owned(), Some("Apply".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("需要 -Config 或 -ProfilePath"));

        params.clear();
        params.insert("Action".to_owned(), Some("Preview".to_owned()));
        params.insert("AllUsers".to_owned(), None);
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("不支持参数"));

        params.clear();
        params.insert("Action".to_owned(), Some("Preview".to_owned()));
        params.insert("ProfilePath".to_owned(), None);
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("都必须带值"));

        params.clear();
        params.insert("Action".to_owned(), Some("Preview".to_owned()));
        params.insert("Config".to_owned(), Some("legacy-config.json".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert("ProfilePath".to_owned(), Some("profile.json".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("不能同时指定"));
    }

    #[test]
    fn win11_debloat_cli_menu_only_accepts_profile_selection_without_write_authorization() {
        let mut default_profile_params =
            BTreeMap::from([("Action".to_owned(), Some("Menu".to_owned()))]);
        assert!(validate_win11_debloat_cli_params(&default_profile_params).is_ok());
        let mut params = BTreeMap::from([
            ("Action".to_owned(), Some("Menu".to_owned())),
            ("ProfilePath".to_owned(), Some("profile.json".to_owned())),
        ]);
        assert_eq!(
            validate_win11_debloat_cli_params(&params).as_deref(),
            Ok("Menu")
        );
        params.insert("Apply".to_owned(), None);
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("只读 Win11Debloat 操作"));
        params.remove("Apply");
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("APPLY-WIN11-DEBLOAT".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("只读 Win11Debloat 操作"));
        default_profile_params.insert("ConfirmationPhrase".to_owned(), Some("x".to_owned()));
        assert!(validate_win11_debloat_cli_params(&default_profile_params).is_err());
    }

    #[test]
    fn win11_debloat_cli_accepts_run_saved_settings_as_an_interactive_entry() {
        let params = BTreeMap::from([("Action".to_owned(), Some("RunSavedSettings".to_owned()))]);
        assert_eq!(
            validate_win11_debloat_cli_params(&params).as_deref(),
            Ok("RunSavedSettings")
        );
    }

    #[test]
    fn win11_debloat_default_modes_load_default_settings_with_expected_app_selection() {
        let resources = app_platform_windows::Win11DebloatResources {
            catalog: app_core::win11_debloat::parse_win11_debloat_catalog(
                r#"{"Version":"1.0","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[],"Features":[{"FeatureId":"DisableTelemetry","Label":"Telemetry"}]}"#,
            )
            .expect("parse feature catalog"),
            apps: app_core::win11_debloat::parse_win11_debloat_app_catalog(
                r#"{"Version":"1.0","Apps":[{"FriendlyName":"Default app","AppId":"Vendor.Default","SelectedByDefault":true,"Recommendation":"optional","RemovalMethod":"Appx"},{"FriendlyName":"Other app","AppId":"Vendor.Other","SelectedByDefault":false,"Recommendation":"optional","RemovalMethod":"Appx"}]}"#,
            )
            .expect("parse app catalog"),
            defaults: app_core::win11_debloat::parse_win11_debloat_default_settings(
                r#"{"Version":"1.0","Settings":[{"Name":"DisableTelemetry","Value":true}]}"#,
            )
            .expect("parse defaults"),
            registry_files: BTreeMap::new(),
        };
        let params = BTreeMap::from([("ProfilePreset".to_owned(), Some("Default".to_owned()))]);
        let default_profile =
            load_win11_debloat_cli_profile(&params, &resources).expect("load default preset");
        assert!(default_profile.feature_states["DisableTelemetry"]);
        assert_eq!(
            default_profile.selected_app_ids,
            std::collections::BTreeSet::from(["Vendor.Default".to_owned()])
        );

        let lite_params =
            BTreeMap::from([("ProfilePreset".to_owned(), Some("DefaultLite".to_owned()))]);
        let lite_profile = load_win11_debloat_cli_profile(&lite_params, &resources)
            .expect("load default-lite preset");
        assert!(lite_profile.feature_states["DisableTelemetry"]);
        assert!(lite_profile.selected_app_ids.is_empty());
    }

    #[test]
    fn win11_debloat_default_mode_actions_and_profile_presets_are_constrained() {
        for action in ["RunDefaults", "RunDefaultsLite"] {
            let params = BTreeMap::from([("Action".to_owned(), Some(action.to_owned()))]);
            assert_eq!(
                validate_win11_debloat_cli_params(&params).as_deref(),
                Ok(action)
            );
        }

        let preview = BTreeMap::from([
            ("Action".to_owned(), Some("Preview".to_owned())),
            ("ProfilePreset".to_owned(), Some("DefaultLite".to_owned())),
        ]);
        assert!(validate_win11_debloat_cli_params(&preview).is_ok());

        let invalid = BTreeMap::from([
            ("Action".to_owned(), Some("Preview".to_owned())),
            ("ProfilePreset".to_owned(), Some("Unknown".to_owned())),
        ]);
        assert!(validate_win11_debloat_cli_params(&invalid)
            .unwrap_err()
            .contains("仅支持 Default 或 DefaultLite"));

        let conflicting = BTreeMap::from([
            ("Action".to_owned(), Some("Preview".to_owned())),
            ("ProfilePreset".to_owned(), Some("Default".to_owned())),
            ("Config".to_owned(), Some("legacy.json".to_owned())),
        ]);
        assert!(validate_win11_debloat_cli_params(&conflicting)
            .unwrap_err()
            .contains("不能与 -Config"));
    }

    #[test]
    fn win11_debloat_app_picker_expands_aliases_and_rejects_invalid_or_duplicate_indices() {
        let catalog = app_core::win11_debloat::parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"Alias app","AppId":["Vendor.App","Vendor.App.Alias"],"Recommendation":"optional","RemovalMethod":"WinGet"},{"FriendlyName":"Second app","AppId":"Vendor.Second","Recommendation":"safe","RemovalMethod":"Appx"}]}"#,
        )
        .expect("catalog parses");
        assert_eq!(
            parse_win11_debloat_app_selection("2,1", &catalog).expect("valid indices"),
            [
                "Vendor.App".to_owned(),
                "Vendor.App.Alias".to_owned(),
                "Vendor.Second".to_owned()
            ]
        );
        assert!(parse_win11_debloat_app_selection("1,1", &catalog).is_err());
        assert!(parse_win11_debloat_app_selection("0", &catalog).is_err());
        assert!(parse_win11_debloat_app_selection("3", &catalog).is_err());
        assert!(parse_win11_debloat_app_selection("", &catalog).is_err());
    }

    #[test]
    fn win11_debloat_filtered_picker_maps_visible_indices_to_catalog_entries() {
        let catalog = app_core::win11_debloat::parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"Hidden","AppId":"Vendor.Hidden","Recommendation":"optional","RemovalMethod":"Appx"},{"FriendlyName":"Visible","AppId":["Vendor.Visible","Vendor.Visible.Alias"],"Recommendation":"safe","RemovalMethod":"WinGet"}]}"#,
        )
        .expect("catalog parses");
        assert_eq!(
            parse_win11_debloat_app_selection_for_indices("1", &catalog, &[1])
                .expect("visible entry selected"),
            [
                "Vendor.Visible".to_owned(),
                "Vendor.Visible.Alias".to_owned()
            ]
        );
        assert!(parse_win11_debloat_app_selection_for_indices("2", &catalog, &[1]).is_err());
    }

    #[test]
    fn win11_debloat_remove_apps_accepts_explicit_selection_without_profile_but_keeps_confirmation()
    {
        let params = BTreeMap::from([
            ("Action".to_owned(), Some("RemoveApps".to_owned())),
            ("Apps".to_owned(), Some("Vendor.App".to_owned())),
            ("Apply".to_owned(), None),
            (
                "ConfirmationPhrase".to_owned(),
                Some("REMOVE-WIN11-DEBLOAT-APP".to_owned()),
            ),
        ]);
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        let mut invalid_action = params.clone();
        invalid_action.insert("Action".to_owned(), Some("Preview".to_owned()));
        assert!(validate_win11_debloat_cli_params(&invalid_action)
            .unwrap_err()
            .contains("只有 RemoveApps"));
    }

    #[test]
    fn win11_debloat_cli_mutations_require_action_specific_confirmation() {
        let mut params = BTreeMap::from([
            ("Action".to_owned(), Some("Apply".to_owned())),
            ("Config".to_owned(), Some("profile.json".to_owned())),
            ("BackupPath".to_owned(), Some("backup.json".to_owned())),
            ("Apply".to_owned(), None),
        ]);
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("APPLY-WIN11-DEBLOAT"));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("APPLY-WIN11-DEBLOAT".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert("Action".to_owned(), Some("PreviewRestore".to_owned()));
        params.remove("Config");
        params.remove("Apply");
        params.remove("ConfirmationPhrase");
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert("Action".to_owned(), Some("Restore".to_owned()));
        params.insert("Apply".to_owned(), None);
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("RESTORE-WIN11-DEBLOAT"));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("RESTORE-WIN11-DEBLOAT".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("PreviewRestore"));
        params.insert("PreviewHash".to_owned(), Some("x".repeat(64)));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("SHA-256"));
        params.insert("PreviewHash".to_owned(), Some("a".repeat(64)));
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.clear();
        params.insert("Action".to_owned(), Some("Backup".to_owned()));
        params.insert("ProfilePath".to_owned(), Some("profile.json".to_owned()));
        params.insert("Apply".to_owned(), None);
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("BACKUP-WIN11-DEBLOAT".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert("Action".to_owned(), Some("RemoveApps".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("REMOVE-WIN11-DEBLOAT-APP"));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("REMOVE-WIN11-DEBLOAT-APP".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert(
            "AppRemovalTarget".to_owned(),
            Some("CurrentUser".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert("AppRemovalTarget".to_owned(), Some("AllUsers".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert("AppRemovalTarget".to_owned(), Some("Machine".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("AppRemovalTarget"));
        params.insert("AppRemovalTarget".to_owned(), Some("AllUsers".to_owned()));

        params.insert("Action".to_owned(), Some("ForceRemoveEdge".to_owned()));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("FORCE-REMOVE-MICROSOFT-EDGE".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("AppRemovalTarget"));
        params.remove("AppRemovalTarget");
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert("Action".to_owned(), Some("RemoveWidgets".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("REMOVE-WIN11-DEBLOAT-WIDGETS"));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("REMOVE-WIN11-DEBLOAT-WIDGETS".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert(
            "Action".to_owned(),
            Some("ApplyStoreSuggestions".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("APPLY-WIN11-DEBLOAT-STORE-SUGGESTIONS"));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("APPLY-WIN11-DEBLOAT-STORE-SUGGESTIONS".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert(
            "Action".to_owned(),
            Some("RestoreStoreSuggestions".to_owned()),
        );
        params.remove("Config");
        params.remove("ProfilePath");
        params.insert("Apply".to_owned(), None);
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("RESTORE-WIN11-DEBLOAT-STORE-SUGGESTIONS"));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("RESTORE-WIN11-DEBLOAT-STORE-SUGGESTIONS".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert(
            "Action".to_owned(),
            Some("EnableOptionalFeature".to_owned()),
        );
        params.insert("ProfilePath".to_owned(), Some("profile.json".to_owned()));
        params.remove("BackupPath");
        params.insert(
            "FeatureId".to_owned(),
            Some("EnableWindowsSandbox".to_owned()),
        );
        let missing_optional_feature_confirmation =
            validate_win11_debloat_cli_params(&params).unwrap_err();
        assert!(
            missing_optional_feature_confirmation.contains("ENABLE-WIN11-DEBLOAT-OPTIONAL-FEATURE"),
            "{missing_optional_feature_confirmation}"
        );
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("ENABLE-WIN11-DEBLOAT-OPTIONAL-FEATURE".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert("Action".to_owned(), Some("UndoOptionalFeature".to_owned()));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some("UNDO-WIN11-DEBLOAT-OPTIONAL-FEATURE".to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
        params.insert("FeatureId".to_owned(), Some("ArbitraryFeature".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("不支持 Windows 可选功能"));
    }

    #[test]
    fn migration_preflight_rejects_write_authorization_and_unknown_parameters() {
        let mut params = BTreeMap::new();
        params.insert("Apply".to_owned(), None);
        assert!(run_prepare_migration(&params).is_err());
        params.clear();
        params.insert("Unexpected".to_owned(), Some("value".to_owned()));
        assert!(run_prepare_migration(&params).is_err());
    }

    #[test]
    fn defender_management_cli_preserves_read_only_and_write_authorization_contracts() {
        let read_only = parse_args([
            "-Mode".to_owned(),
            "DefenderManage".to_owned(),
            "-DefenderCommand".to_owned(),
            "CheckExclusion".to_owned(),
            "-TargetPath".to_owned(),
            "C:\\Program Files\\Tool".to_owned(),
        ])
        .expect("read-only arguments parse");
        let request = parse_defender_management_request(&read_only.params)
            .expect("read-only command has a valid request");
        assert_eq!(
            request.validate_and_build_arguments().unwrap(),
            ["-CheckExclusion", "-Path", "C:\\Program Files\\Tool"]
        );

        let unauthorized_write = parse_args([
            "-Mode".to_owned(),
            "DefenderManage".to_owned(),
            "-DefenderCommand".to_owned(),
            "EnableAntivirus".to_owned(),
        ])
        .expect("write arguments parse");
        assert!(parse_defender_management_request(&unauthorized_write.params).is_err());

        let authorized_write = parse_args([
            "-Mode".to_owned(),
            "DefenderManage".to_owned(),
            "-DefenderCommand".to_owned(),
            "EnableAntivirus".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "DEFENDER-MANAGE".to_owned(),
        ])
        .expect("authorized write arguments parse");
        assert!(parse_defender_management_request(&authorized_write.params).is_ok());
    }

    #[test]
    fn parser_preserves_parameter_values_and_switches() {
        let parsed = parse_args([
            "--mode=Audit".to_owned(),
            "-CustomPath".to_owned(),
            "D:\\Folder With Spaces".to_owned(),
            "-Apply".to_owned(),
        ])
        .expect("arguments parse");
        assert_eq!(
            parsed.params.get("CustomPath"),
            Some(&Some("D:\\Folder With Spaces".to_owned()))
        );
        assert_eq!(parsed.params.get("Apply"), Some(&None));
    }

    #[test]
    fn software_update_cli_requires_engine_and_explicit_apply_confirmation() {
        let authorized = parse_args([
            "-Mode".to_owned(),
            "UpdateSoftware".to_owned(),
            "-Engine".to_owned(),
            "Chocolatey".to_owned(),
            "-ChocolateyPath".to_owned(),
            "C:\\ProgramData\\chocolatey\\bin\\choco.exe".to_owned(),
            "-LogPath".to_owned(),
            "D:\\reports\\software-update.log".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "UPDATE-SOFTWARE".to_owned(),
        ])
        .expect("authorized update arguments parse");
        assert_eq!(
            parse_software_update_request(&authorized.params).unwrap(),
            SoftwareUpdateRequest {
                engine: app_core::software_update::SoftwareUpdateEngine::Chocolatey,
                chocolatey_path: Some(PathBuf::from("C:\\ProgramData\\chocolatey\\bin\\choco.exe")),
                log_path: Some(PathBuf::from("D:\\reports\\software-update.log")),
            }
        );

        let missing_apply = parse_args([
            "-Mode".to_owned(),
            "UpdateSoftware".to_owned(),
            "-Engine".to_owned(),
            "WinGet".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "UPDATE-SOFTWARE".to_owned(),
        ])
        .expect("missing apply flag still parses");
        assert!(parse_software_update_request(&missing_apply.params).is_err());

        let wrong_phrase = parse_args([
            "-Mode".to_owned(),
            "UpdateSoftware".to_owned(),
            "-Engine".to_owned(),
            "WinGet".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "update-software".to_owned(),
        ])
        .expect("incorrect phrase still parses");
        assert!(parse_software_update_request(&wrong_phrase.params).is_err());

        let unknown_parameter = parse_args([
            "-Mode".to_owned(),
            "UpdateSoftware".to_owned(),
            "-Engine".to_owned(),
            "WinGet".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "UPDATE-SOFTWARE".to_owned(),
            "-Unexpected".to_owned(),
        ])
        .expect("unknown parameters are rejected by request validation");
        assert!(parse_software_update_request(&unknown_parameter.params).is_err());
    }

    #[test]
    fn software_update_cli_exit_codes_preserve_legacy_summary_contract() {
        assert_eq!(software_update_exit_code(SoftwareUpdateStatus::Success), 0);
        assert_eq!(software_update_exit_code(SoftwareUpdateStatus::Partial), 2);
        assert_eq!(software_update_exit_code(SoftwareUpdateStatus::Failure), 1);
        assert_eq!(software_update_exit_code(SoftwareUpdateStatus::Skipped), 1);
        assert_eq!(
            software_update_exit_code(SoftwareUpdateStatus::Cancelled),
            2
        );
    }

    #[test]
    fn win11_compatibility_writes_and_reverts_require_distinct_exact_confirmations() {
        let apply = parse_args([
            "-Mode".to_owned(),
            "ApplyWin11UpgradeCompatibility".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "ALLOW-WIN11-COMPAT-BYPASS".to_owned(),
        ])
        .expect("apply arguments parse");
        assert!(validate_win11_apply_authorization(&apply.params).is_ok());

        let unsafe_apply = parse_args([
            "-Mode".to_owned(),
            "ApplyWin11UpgradeCompatibility".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "wrong".to_owned(),
        ])
        .expect("wrong phrase still parses");
        assert!(validate_win11_apply_authorization(&unsafe_apply.params).is_err());

        let timeout = parse_args([
            "-Mode".to_owned(),
            "ApplyWin11UpgradeCompatibility".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "ALLOW-WIN11-COMPAT-BYPASS".to_owned(),
            "-WaitTimeoutSeconds".to_owned(),
            "300".to_owned(),
        ])
        .expect("timeout arguments parse");
        assert!(validate_win11_apply_authorization(&timeout.params).is_err());

        let revert = parse_args([
            "-Mode".to_owned(),
            "RevertWin11UpgradeCompatibility".to_owned(),
            "-Win11UpgradeRunId".to_owned(),
            "20261022-abc123".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "RESTORE-WIN11-COMPATIBILITY".to_owned(),
        ])
        .expect("revert arguments parse");
        assert_eq!(
            validate_win11_revert_authorization(&revert.params).unwrap(),
            "20261022-abc123"
        );
    }

    #[test]
    fn parser_rejects_unknown_mode_and_missing_mode() {
        assert!(parse_args(["-Mode".to_owned(), "Activate".to_owned()]).is_err());
        assert!(parse_args(Vec::<String>::new()).is_err());
    }

    #[test]
    fn defender_scan_defaults_to_quick_and_accepts_custom_scan() {
        let defaults = parse_args(["-Mode".to_owned(), "Scan".to_owned()]).expect("scan parses");
        let (request, cancel) =
            parse_defender_scan_request(&defaults.params).expect("default scan is valid");
        assert_eq!(request.level, DefenderScanLevel::Quick);
        assert!(!cancel);

        let custom = parse_args([
            "-Mode".to_owned(),
            "Scan".to_owned(),
            "-ScanLevel".to_owned(),
            "Custom".to_owned(),
            "-CustomPath".to_owned(),
            "C:\\Users\\Example Folder".to_owned(),
            "-CpuThrottling".to_owned(),
            "30".to_owned(),
            "-SkipSignatureUpdate".to_owned(),
        ])
        .expect("custom arguments parse");
        let (request, cancel) =
            parse_defender_scan_request(&custom.params).expect("custom scan is valid");
        assert_eq!(request.level, DefenderScanLevel::Custom);
        assert_eq!(request.cpu_throttling, 30);
        assert!(request.skip_signature_update);
        assert!(!cancel);
    }

    #[test]
    fn defender_scan_rejects_invalid_combinations_and_ranges() {
        for args in [
            vec![
                "-Mode".to_owned(),
                "Scan".to_owned(),
                "-ScanLevel".to_owned(),
                "Custom".to_owned(),
            ],
            vec![
                "-Mode".to_owned(),
                "Scan".to_owned(),
                "-CpuThrottling".to_owned(),
                "101".to_owned(),
            ],
            vec![
                "-Mode".to_owned(),
                "Scan".to_owned(),
                "-CancelScan".to_owned(),
                "-TimeoutDays".to_owned(),
                "1".to_owned(),
            ],
            vec![
                "-Mode".to_owned(),
                "Scan".to_owned(),
                "-UncPath".to_owned(),
                "\\\\server\\share".to_owned(),
            ],
        ] {
            let invocation = parse_args(args).expect("arguments parse");
            assert!(parse_defender_scan_request(&invocation.params).is_err());
        }
    }

    #[test]
    fn defender_update_accepts_unc_source_and_rejects_unmatched_path() {
        let unc = parse_args([
            "-Mode".to_owned(),
            "UpdateDefenderSignatures".to_owned(),
            "-SignatureUpdateSource".to_owned(),
            "UNC".to_owned(),
            "-UncPath".to_owned(),
            "\\\\server\\share".to_owned(),
        ])
        .expect("arguments parse");
        assert_eq!(
            parse_defender_update_request(&unc.params),
            Ok(("UNC".to_owned(), Some("\\\\server\\share".to_owned())))
        );

        let invalid = parse_args([
            "-Mode".to_owned(),
            "UpdateDefenderSignatures".to_owned(),
            "-UncPath".to_owned(),
            "\\\\server\\share".to_owned(),
        ])
        .expect("arguments parse");
        assert!(parse_defender_update_request(&invalid.params).is_err());
    }

    #[test]
    fn clamav_scan_preserves_default_full_target_and_custom_path_rules() {
        let full = parse_args(["-Mode".to_owned(), "ClamScan".to_owned()])
            .expect("default ClamScan parses");
        let request = parse_clamav_scan_request(&full.params).expect("default full scan is valid");
        assert!(request.custom_path.is_none());

        let custom = parse_args([
            "-Mode".to_owned(),
            "ClamScan".to_owned(),
            "-ScanLevel".to_owned(),
            "Custom".to_owned(),
            "-CustomPath".to_owned(),
            "C:\\Users\\Example Folder".to_owned(),
        ])
        .expect("custom arguments parse");
        let request = parse_clamav_scan_request(&custom.params).expect("custom scan is valid");
        assert_eq!(
            request.custom_path.as_deref(),
            Some("C:\\Users\\Example Folder")
        );

        let invalid = parse_args([
            "-Mode".to_owned(),
            "ClamScan".to_owned(),
            "-ScanLevel".to_owned(),
            "Full".to_owned(),
            "-CustomPath".to_owned(),
            "C:\\Users".to_owned(),
        ])
        .expect("invalid combination parses syntactically");
        assert!(parse_clamav_scan_request(&invalid.params).is_err());
    }

    #[test]
    fn combined_scan_defaults_to_updates_and_requires_custom_paths() {
        let empty = std::collections::BTreeMap::new();
        let request = parse_combined_scan_request(&empty).unwrap();
        assert_eq!(request.level, DefenderScanLevel::Quick);
        assert_eq!(
            request.update_policy,
            app_core::combined_scan::CombinedScanUpdatePolicy::UpdateThenScan
        );
        let custom =
            std::collections::BTreeMap::from([("ScanLevel".to_owned(), Some("Custom".to_owned()))]);
        assert!(parse_combined_scan_request(&custom).is_err());
    }

    #[test]
    fn combined_scan_rejects_path_for_non_custom_level() {
        let params = std::collections::BTreeMap::from([(
            "CustomPath".to_owned(),
            Some("C:\\Temp".to_owned()),
        )]);
        assert!(parse_combined_scan_request(&params).is_err());
    }

    #[test]
    fn rootkit_detection_rejects_unknown_parameters() {
        assert!(validate_rootkit_params(&std::collections::BTreeMap::new()).is_ok());
        let params = std::collections::BTreeMap::from([("Apply".to_owned(), None)]);
        assert!(validate_rootkit_params(&params).is_err());
    }

    #[test]
    fn high_resource_process_check_accepts_only_a_cancel_file_path() {
        let mut params = BTreeMap::new();
        params.insert("CancelFile".to_owned(), Some("C:\\Temp\\cancel".to_owned()));
        let request = parse_high_resource_process_request(&params).unwrap();
        assert_eq!(request.cancel_file.as_deref(), Some("C:\\Temp\\cancel"));
        params.insert("CancelFile".to_owned(), None);
        assert!(parse_high_resource_process_request(&params).is_err());
        params.insert("CpuThresholdPercent".to_owned(), Some("40".to_owned()));
        assert!(parse_high_resource_process_request(&params).is_err());
    }

    #[test]
    fn yarax_scan_accepts_optional_custom_path_and_rejects_empty_values() {
        let default = parse_args(["-Mode".to_owned(), "YaraXScan".to_owned()])
            .expect("default YARA-X arguments parse");
        assert_eq!(
            parse_yarax_scan_request(&default.params)
                .expect("default YARA-X request")
                .custom_path,
            None
        );
        let custom = parse_args([
            "-Mode".to_owned(),
            "YaraXScan".to_owned(),
            "-CustomPath".to_owned(),
            "C:\\Users\\Sample Folder".to_owned(),
        ])
        .expect("custom YARA-X arguments parse");
        assert_eq!(
            parse_yarax_scan_request(&custom.params)
                .expect("custom YARA-X request")
                .custom_path
                .as_deref(),
            Some("C:\\Users\\Sample Folder")
        );
        let empty = parse_args([
            "-Mode".to_owned(),
            "YaraXScan".to_owned(),
            "-CustomPath".to_owned(),
        ])
        .expect("empty parameter syntax parses");
        assert!(parse_yarax_scan_request(&empty.params).is_err());
    }

    #[test]
    fn data_migration_apply_requires_the_exact_confirmation_phrase() {
        let missing = parse_args([
            "-Mode".to_owned(),
            "DataMigration".to_owned(),
            "-Apply".to_owned(),
        ])
        .expect("arguments parse");
        assert!(validate_data_migration_authorization(&missing.params).is_err());

        let authorized = parse_args([
            "-Mode".to_owned(),
            "DataMigration".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "MOVE-USER-DATA".to_owned(),
        ])
        .expect("arguments parse");
        assert_eq!(
            validate_data_migration_authorization(&authorized.params),
            Ok(true)
        );
    }

    #[test]
    fn cleanup_apply_requires_phrase_and_recycle_bin_requires_apply() {
        let missing_phrase =
            parse_args(["-Mode".to_owned(), "Clean".to_owned(), "-Apply".to_owned()])
                .expect("arguments parse");
        assert!(validate_clean_authorization(&missing_phrase.params).is_err());

        let recycle_without_apply = parse_args([
            "-Mode".to_owned(),
            "Clean".to_owned(),
            "-EmptyRecycleBin".to_owned(),
        ])
        .expect("arguments parse");
        assert!(validate_clean_authorization(&recycle_without_apply.params).is_err());

        let authorized = parse_args([
            "-Mode".to_owned(),
            "Clean".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "CLEAN-C-DRIVE".to_owned(),
            "-EmptyRecycleBin".to_owned(),
        ])
        .expect("arguments parse");
        assert_eq!(
            validate_clean_authorization(&authorized.params),
            Ok((true, true))
        );
    }

    #[test]
    fn scheduled_cleanup_requires_confirmation_and_accepts_supported_features() {
        let missing = parse_args(["-Mode".to_owned(), "ScheduledCleanup".to_owned()])
            .expect("scheduled cleanup mode parses");
        assert!(validate_scheduled_cleanup(&missing.params).is_err());

        let default = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanup".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP".to_owned(),
        ])
        .expect("default scheduled cleanup parses");
        let (name, features, deletion_mode) = validate_scheduled_cleanup(&default.params).unwrap();
        assert!(name.is_empty());
        assert_eq!(features, ["clean"].into_iter().collect());
        assert_eq!(deletion_mode, ScheduledCleanupDeletionMode::RustQuarantine);

        let selected = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanup".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP".to_owned(),
            "-TaskName".to_owned(),
            "nightly-clean".to_owned(),
            "-FeatureShortcuts".to_owned(),
            "-FeatureRegistryCleanup".to_owned(),
        ])
        .expect("selected features parse");
        let (name, features, deletion_mode) = validate_scheduled_cleanup(&selected.params).unwrap();
        assert_eq!(name, "nightly-clean");
        assert_eq!(
            features,
            ["shortcuts", "registry_cleanup"].into_iter().collect()
        );
        assert_eq!(deletion_mode, ScheduledCleanupDeletionMode::RustQuarantine);

        let recycle = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanup".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP".to_owned(),
            "-RecycleBin".to_owned(),
        ])
        .expect("recycle-bin mode parses");
        assert_eq!(
            validate_scheduled_cleanup(&recycle.params).unwrap().2,
            ScheduledCleanupDeletionMode::RecycleBin
        );
        let conflicting_modes = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanup".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP".to_owned(),
            "-RecycleBin".to_owned(),
            "-PermanentDelete".to_owned(),
        ])
        .expect("conflicting mode arguments parse syntactically");
        assert!(validate_scheduled_cleanup(&conflicting_modes.params).is_err());

        let uninstall = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanup".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP".to_owned(),
            "-FeatureUninstallStd".to_owned(),
        ])
        .expect("standard uninstall feature parses syntactically");
        assert_eq!(
            validate_scheduled_cleanup(&uninstall.params).unwrap().1,
            ["uninstall_std"].into_iter().collect()
        );

        let valued_switch = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanup".to_owned(),
            "-Apply".to_owned(),
            "false".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP".to_owned(),
        ])
        .expect("valued switch parses syntactically");
        assert!(validate_scheduled_cleanup(&valued_switch.params).is_err());

        let invalid_name = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanup".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP".to_owned(),
            "-TaskName".to_owned(),
            "bad\nname".to_owned(),
        ])
        .expect("control character in name parses syntactically");
        assert!(validate_scheduled_cleanup(&invalid_name.params).is_err());
    }

    #[test]
    fn scheduled_cleanup_task_management_requires_confirmation_for_writes() {
        let list = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanupTasks".to_owned(),
            "-Action".to_owned(),
            "List".to_owned(),
        ])
        .expect("list request parses");
        assert!(matches!(
            validate_scheduled_cleanup_task_request(&list.params),
            Ok(ScheduledCleanupTaskRequest::List)
        ));

        let invalid_list = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanupTasks".to_owned(),
            "-Action".to_owned(),
            "List".to_owned(),
            "-FeatureClean".to_owned(),
        ])
        .expect("list with irrelevant feature parses syntactically");
        assert!(validate_scheduled_cleanup_task_request(&invalid_list.params).is_err());

        let missing_confirmation = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanupTasks".to_owned(),
            "-Action".to_owned(),
            "Create".to_owned(),
            "-Apply".to_owned(),
            "-ScheduleType".to_owned(),
            "Daily".to_owned(),
            "-ScheduleTime".to_owned(),
            "8:05".to_owned(),
        ])
        .expect("create request parses");
        assert!(validate_scheduled_cleanup_task_request(&missing_confirmation.params).is_err());

        let create = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanupTasks".to_owned(),
            "-Action".to_owned(),
            "Create".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP-TASK".to_owned(),
            "-TaskName".to_owned(),
            "nightly".to_owned(),
            "-ScheduleType".to_owned(),
            "Weekly".to_owned(),
            "-ScheduleInterval".to_owned(),
            "2".to_owned(),
            "-ScheduleTime".to_owned(),
            "08:30".to_owned(),
            "-ScheduleWeekday".to_owned(),
            "周三".to_owned(),
            "-FeatureShortcuts".to_owned(),
        ])
        .expect("confirmed create request parses");
        match validate_scheduled_cleanup_task_request(&create.params).unwrap() {
            ScheduledCleanupTaskRequest::Create(task) => {
                assert_eq!(task.name, "C盘强力清理工具 - nightly");
                assert_eq!(task.features, ["shortcuts"].into_iter().collect());
                assert_eq!(
                    task.deletion_mode,
                    ScheduledCleanupDeletionMode::RustQuarantine
                );
            }
            _ => panic!("expected a create request"),
        }

        let valued_switch = parse_args([
            "-Mode".to_owned(),
            "ScheduledCleanupTasks".to_owned(),
            "-Action".to_owned(),
            "Run".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "SCHEDULED-CLEANUP-TASK".to_owned(),
            "-TaskName".to_owned(),
            "nightly".to_owned(),
            "-FeatureClean".to_owned(),
            "true".to_owned(),
        ])
        .expect("malformed switch parses syntactically");
        assert!(validate_scheduled_cleanup_task_request(&valued_switch.params).is_err());
    }

    #[test]
    fn cleanup_restore_requires_apply_and_the_exact_confirmation_phrase() {
        let missing_apply = parse_args([
            "-Mode".to_owned(),
            "RestoreCleanup".to_owned(),
            "-ManifestPath".to_owned(),
            "C:\\cleanup\\manifest.json".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "RESTORE-CLEANUP".to_owned(),
        ])
        .expect("arguments parse");
        assert!(validate_restore_authorization(&missing_apply.params).is_err());

        let authorized = parse_args([
            "-Mode".to_owned(),
            "RestoreCleanup".to_owned(),
            "-ManifestPath".to_owned(),
            "C:\\cleanup\\manifest.json".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "RESTORE-CLEANUP".to_owned(),
        ])
        .expect("arguments parse");
        assert!(validate_restore_authorization(&authorized.params).is_ok());
    }

    #[test]
    fn portable_migration_requires_apply_and_legacy_confirmation_phrase() {
        let missing_phrase = parse_args([
            "-Mode".to_owned(),
            "ApplyMigration".to_owned(),
            "-Apply".to_owned(),
        ])
        .expect("arguments parse");
        assert!(validate_portable_migration_authorization(&missing_phrase.params).is_err());
        let authorized = parse_args([
            "-Mode".to_owned(),
            "ApplyMigration".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "MIGRATE-TO-D".to_owned(),
        ])
        .expect("arguments parse");
        assert!(validate_portable_migration_authorization(&authorized.params).is_ok());
    }

    #[test]
    fn portable_migration_restore_requires_apply_and_confirmation() {
        let missing_confirmation = parse_args([
            "-Mode".to_owned(),
            "RevertMigration".to_owned(),
            "-Apply".to_owned(),
            "-ManifestPath".to_owned(),
            "C:\\migration.json".to_owned(),
        ])
        .expect("arguments parse");
        assert!(
            validate_portable_migration_restore_authorization(&missing_confirmation.params)
                .is_err()
        );
        let authorized = parse_args([
            "-Mode".to_owned(),
            "RevertMigration".to_owned(),
            "-Apply".to_owned(),
            "-ConfirmationPhrase".to_owned(),
            "RESTORE-MIGRATION".to_owned(),
        ])
        .expect("arguments parse");
        assert!(validate_portable_migration_restore_authorization(&authorized.params).is_ok());
    }

    #[test]
    fn win11_start_menu_cli_requires_profile_scope_template_and_exact_confirmation() {
        let mut params = BTreeMap::from([
            ("Action".to_owned(), Some("StartMenuClear".to_owned())),
            ("ProfilePath".to_owned(), Some("profile.json".to_owned())),
            ("Scope".to_owned(), Some("CurrentUser".to_owned())),
            ("Apply".to_owned(), None),
            ("ConfirmationPhrase".to_owned(), Some("wrong".to_owned())),
        ]);
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains(app_platform_windows::WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some(app_platform_windows::WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION.to_owned()),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert("Action".to_owned(), Some("StartMenuReplace".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params)
            .unwrap_err()
            .contains("-TemplatePath"));
        params.insert("TemplatePath".to_owned(), Some("layout.bin".to_owned()));
        assert!(validate_win11_debloat_cli_params(&params).is_ok());

        params.insert("Action".to_owned(), Some("StartMenuRestore".to_owned()));
        params.remove("ProfilePath");
        params.remove("TemplatePath");
        params.insert("Scope".to_owned(), Some("AllUsers".to_owned()));
        params.insert(
            "ConfirmationPhrase".to_owned(),
            Some(
                app_platform_windows::WIN11_DEBLOAT_START_MENU_RESTORE_ALL_CONFIRMATION.to_owned(),
            ),
        );
        assert!(validate_win11_debloat_cli_params(&params).is_ok());
    }
}
