use app_core::clamav_scan::{ClamAvScanRequest, ClamAvScanResult};
use app_core::clamav_scan::{ClamAvScanner, ClamAvStatus};
use app_core::combined_scan::{
    run_combined_scan, run_combined_scan_with_progress, CombinedScanComponents,
    CombinedScanProgress, CombinedScanReadiness, CombinedScanRequest, CombinedScanResult,
    CombinedScanner,
};
use app_core::defender_scan::{DefenderScanRequest, DefenderScanResult};
use app_core::defender_scan::{DefenderScanStatus, DefenderScanner};
use app_core::definition_update::{
    run_definition_updates_with_defender_options, DefenderUpdateOptions,
    DefinitionUpdateComponents, DefinitionUpdater, UpdateDefinitionsResult, UpdateStepResult,
    UpdateStepStatus,
};
use app_core::error::AppError;
use app_core::platform::PlatformInfo;
use app_core::yara_maintenance::{YaraMaintainer, YaraMaintenanceStatus};
use app_core::yara_scan::{YaraScanRequest, YaraScanResult, YaraScanner};

use crate::{
    WindowsClamAvScanner, WindowsDefenderScanner, WindowsYaraMaintainer, WindowsYaraScanner,
};
use app_platform_windows::WindowsPlatform;

#[derive(Clone, Debug, Default)]
pub struct WindowsDefinitionUpdater {
    clamav: WindowsClamAvScanner,
    defender: WindowsDefenderScanner,
    yara: WindowsYaraMaintainer,
    yara_scanner: WindowsYaraScanner,
}

impl DefinitionUpdater for WindowsDefinitionUpdater {
    fn update_definitions(
        &self,
        defender_options: &DefenderUpdateOptions,
    ) -> Result<UpdateDefinitionsResult, AppError> {
        #[cfg(windows)]
        if !WindowsPlatform
            .snapshot()
            .map_err(|error| AppError::new(error.to_string()))?
            .elevated
        {
            return Err(AppError::new(
                "安全定义更新需要以管理员身份运行；尚未启动任何更新步骤。",
            ));
        }
        Ok(run_definition_updates_with_defender_options(
            self,
            defender_options,
        ))
    }

    fn cancel_updates(&self) -> Result<(), AppError> {
        let mut cancelled = false;
        cancelled |= self.clamav.cancel_scan().is_ok();
        cancelled |= self.defender.cancel().is_ok();
        cancelled |= self.yara_scanner.cancel_scan().is_ok();
        cancelled |= self.yara.cancel_update().is_ok();
        if cancelled {
            Ok(())
        } else {
            Err(AppError::new("当前没有正在运行的定义更新步骤。"))
        }
    }
}

impl CombinedScanner for WindowsDefinitionUpdater {
    fn scan_combined(&self, request: &CombinedScanRequest) -> Result<CombinedScanResult, AppError> {
        #[cfg(windows)]
        if !WindowsPlatform
            .snapshot()
            .map_err(|error| AppError::new(error.to_string()))?
            .elevated
        {
            return Err(AppError::new(
                "联合查杀需要以管理员身份运行；尚未执行更新或扫描。",
            ));
        }
        run_combined_scan(self, request)
    }

    fn scan_combined_with_progress(
        &self,
        request: &CombinedScanRequest,
        on_progress: &mut dyn FnMut(CombinedScanProgress),
    ) -> Result<CombinedScanResult, AppError> {
        #[cfg(windows)]
        if !WindowsPlatform
            .snapshot()
            .map_err(|error| AppError::new(error.to_string()))?
            .elevated
        {
            return Err(AppError::new(
                "病毒扫描需要以管理员身份运行；尚未执行更新或扫描。",
            ));
        }
        run_combined_scan_with_progress(self, request, on_progress)
    }

    fn engine_readiness(
        &self,
        engine: app_core::combined_scan::ScanEngine,
    ) -> Result<CombinedScanReadiness, AppError> {
        match engine {
            app_core::combined_scan::ScanEngine::Defender => self.defender_readiness(),
            app_core::combined_scan::ScanEngine::ClamAv => self.local_clamav_readiness(),
            app_core::combined_scan::ScanEngine::YaraX => self.yara_readiness(),
        }
    }

    fn cancel_combined(&self) -> Result<(), AppError> {
        DefinitionUpdater::cancel_updates(self)
    }
}

impl CombinedScanComponents for WindowsDefinitionUpdater {
    fn local_clamav_readiness(&self) -> Result<CombinedScanReadiness, AppError> {
        Ok(readiness(self.clamav.ensure_local_scan_ready()))
    }

    fn defender_readiness(&self) -> Result<CombinedScanReadiness, AppError> {
        Ok(readiness(self.defender.ensure_available()))
    }

    fn yara_readiness(&self) -> Result<CombinedScanReadiness, AppError> {
        Ok(readiness(self.yara_scanner.ensure_local_scan_ready()))
    }

    fn scan_defender(&self, request: &DefenderScanRequest) -> Result<DefenderScanResult, AppError> {
        self.defender.scan(request)
    }

    fn scan_clamav(&self, request: &ClamAvScanRequest) -> Result<ClamAvScanResult, AppError> {
        self.clamav.scan(request)
    }

    fn scan_yara(&self, request: &YaraScanRequest) -> Result<YaraScanResult, AppError> {
        self.yara_scanner.scan(request)
    }
}

fn readiness(result: Result<(), AppError>) -> CombinedScanReadiness {
    match result {
        Ok(()) => CombinedScanReadiness {
            ready: true,
            details: Vec::new(),
        },
        Err(error) => CombinedScanReadiness {
            ready: false,
            details: vec![error.to_string()],
        },
    }
}

impl DefinitionUpdateComponents for WindowsDefinitionUpdater {
    fn update_clamav_runtime(&self) -> Result<UpdateStepResult, AppError> {
        self.clamav.update_runtime().map(|result| UpdateStepResult {
            component: "ClamAVRuntimeUpdate".to_owned(),
            status: clamav_status(result.status),
            current_version: result.current_version,
            latest_version: result.latest_version,
            detail: result.release_url,
            output: result.output,
            message: result.message,
        })
    }

    fn update_yarax_runtime(&self) -> Result<UpdateStepResult, AppError> {
        self.yara.update_runtime().map(|result| UpdateStepResult {
            component: result.component,
            status: yara_status(result.status),
            current_version: result.current_version,
            latest_version: result.latest_version,
            detail: result.detail,
            output: result.output,
            message: result.message,
        })
    }

    fn update_yarax_rules(&self) -> Result<UpdateStepResult, AppError> {
        self.yara.update_rules().map(|result| UpdateStepResult {
            component: result.component,
            status: yara_status(result.status),
            current_version: result.current_version,
            latest_version: result.latest_version,
            detail: result.detail,
            output: result.output,
            message: result.message,
        })
    }

    fn update_clamav_database(&self) -> Result<UpdateStepResult, AppError> {
        self.clamav
            .update_database()
            .map(|result| UpdateStepResult {
                component: "ClamAVUpdate".to_owned(),
                status: clamav_status(result.status),
                current_version: None,
                latest_version: None,
                detail: Some(result.database_path),
                output: result.output,
                message: result.message,
            })
    }

    fn update_defender_signatures(&self) -> Result<UpdateStepResult, AppError> {
        self.update_defender_signatures_from("Default", None)
    }

    fn update_defender_signatures_from(
        &self,
        signature_source: &str,
        unc_path: Option<&str>,
    ) -> Result<UpdateStepResult, AppError> {
        self.defender
            .update_signatures(signature_source, unc_path)
            .map(|result| UpdateStepResult {
                component: "DefenderSignatureUpdate".to_owned(),
                status: defender_status(result.status),
                current_version: None,
                latest_version: None,
                detail: result
                    .signature_update_exit_code
                    .map(|code| format!("退出码 {code}")),
                output: result.output,
                message: result.message,
            })
    }

    fn cancel_updates(&self) -> Result<(), AppError> {
        DefinitionUpdater::cancel_updates(self)
    }
}

fn clamav_status(status: ClamAvStatus) -> UpdateStepStatus {
    match status {
        ClamAvStatus::Success => UpdateStepStatus::Success,
        ClamAvStatus::Partial => UpdateStepStatus::Partial,
        ClamAvStatus::Failure => UpdateStepStatus::Failure,
        ClamAvStatus::Cancelled => UpdateStepStatus::Cancelled,
    }
}

fn yara_status(status: YaraMaintenanceStatus) -> UpdateStepStatus {
    match status {
        YaraMaintenanceStatus::Success => UpdateStepStatus::Success,
        YaraMaintenanceStatus::Partial => UpdateStepStatus::Partial,
        YaraMaintenanceStatus::Failure => UpdateStepStatus::Failure,
        YaraMaintenanceStatus::Cancelled => UpdateStepStatus::Cancelled,
    }
}

fn defender_status(status: DefenderScanStatus) -> UpdateStepStatus {
    match status {
        DefenderScanStatus::Success => UpdateStepStatus::Success,
        DefenderScanStatus::Partial => UpdateStepStatus::Partial,
        DefenderScanStatus::Failure => UpdateStepStatus::Failure,
        DefenderScanStatus::Cancelled => UpdateStepStatus::Cancelled,
    }
}
