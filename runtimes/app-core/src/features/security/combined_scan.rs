use crate::clamav_scan::{ClamAvScanRequest, ClamAvScanResult, ClamAvStatus};
use crate::defender_scan::{
    DefenderScanLevel, DefenderScanOptions, DefenderScanRequest, DefenderScanResult,
    DefenderScanStatus,
};
use crate::definition_update::{
    run_combined_definition_updates_with_defender_options, DefinitionUpdateComponents,
    UpdateDefinitionsResult, UpdateStepStatus,
};
use crate::error::AppError;
use crate::yara_scan::{YaraScanRequest, YaraScanResult, YaraScanStatus};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CombinedScanUpdatePolicy {
    UpdateThenScan,
    LocalScan,
}

impl CombinedScanUpdatePolicy {
    pub fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("UpdateThenScan") {
            Some(Self::UpdateThenScan)
        } else if value.eq_ignore_ascii_case("LocalScan") {
            Some(Self::LocalScan)
        } else {
            None
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::UpdateThenScan => "UpdateThenScan",
            Self::LocalScan => "LocalScan",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CombinedScanRequest {
    pub level: DefenderScanLevel,
    pub custom_path: Option<String>,
    pub update_policy: CombinedScanUpdatePolicy,
    pub defender_options: DefenderScanOptions,
    pub engines: Vec<ScanEngine>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScanEngine {
    Defender,
    ClamAv,
    YaraX,
}

impl ScanEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Defender => "Windows Defender",
            Self::ClamAv => "ClamAV",
            Self::YaraX => "YARA-X",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CombinedScanReadiness {
    pub ready: bool,
    pub details: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CombinedScanProgress {
    pub engine: ScanEngine,
    pub stage: String,
    pub completed: u64,
    pub total: u64,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CombinedScanStatus {
    Success,
    Partial,
    Failure,
    Cancelled,
}

impl CombinedScanStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Failure => "Failure",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CombinedScanResult {
    pub status: CombinedScanStatus,
    pub update_policy: CombinedScanUpdatePolicy,
    pub update_result: Option<UpdateDefinitionsResult>,
    pub defender_result: Option<DefenderScanResult>,
    pub defender_skipped: Option<String>,
    pub clamav_result: Option<ClamAvScanResult>,
    pub clamav_skipped: Option<String>,
    pub yara_result: Option<YaraScanResult>,
    pub yara_skipped: Option<String>,
    pub elapsed_milliseconds: u128,
    pub message: String,
}

pub trait CombinedScanComponents: DefinitionUpdateComponents {
    fn local_clamav_readiness(&self) -> Result<CombinedScanReadiness, AppError>;
    fn defender_readiness(&self) -> Result<CombinedScanReadiness, AppError>;
    fn yara_readiness(&self) -> Result<CombinedScanReadiness, AppError>;
    fn scan_defender(&self, request: &DefenderScanRequest) -> Result<DefenderScanResult, AppError>;
    fn scan_clamav(&self, request: &ClamAvScanRequest) -> Result<ClamAvScanResult, AppError>;
    fn scan_yara(&self, request: &YaraScanRequest) -> Result<YaraScanResult, AppError>;
}

pub trait CombinedScanner: Send + Sync {
    fn scan_combined(&self, request: &CombinedScanRequest) -> Result<CombinedScanResult, AppError>;
    fn scan_combined_with_progress(
        &self,
        request: &CombinedScanRequest,
        _on_progress: &mut dyn FnMut(CombinedScanProgress),
    ) -> Result<CombinedScanResult, AppError> {
        self.scan_combined(request)
    }
    fn engine_readiness(&self, engine: ScanEngine) -> Result<CombinedScanReadiness, AppError>;
    fn cancel_combined(&self) -> Result<(), AppError>;
}

pub fn run_combined_scan(
    components: &dyn CombinedScanComponents,
    request: &CombinedScanRequest,
) -> Result<CombinedScanResult, AppError> {
    run_combined_scan_with_progress(components, request, &mut |_| {})
}

pub fn run_combined_scan_with_progress(
    components: &dyn CombinedScanComponents,
    request: &CombinedScanRequest,
    on_progress: &mut dyn FnMut(CombinedScanProgress),
) -> Result<CombinedScanResult, AppError> {
    validate_request(request)?;
    let started = Instant::now();
    let update_result =
        (request.update_policy == CombinedScanUpdatePolicy::UpdateThenScan).then(|| {
            run_combined_definition_updates_with_defender_options(
                components,
                &request.defender_options,
            )
        });
    if update_result
        .as_ref()
        .is_some_and(|result| result.status == UpdateStepStatus::Cancelled)
    {
        return Ok(CombinedScanResult {
            status: CombinedScanStatus::Cancelled,
            update_policy: request.update_policy,
            update_result,
            defender_result: None,
            defender_skipped: None,
            clamav_result: None,
            clamav_skipped: None,
            yara_result: None,
            yara_skipped: None,
            elapsed_milliseconds: started.elapsed().as_millis(),
            message: "联合查杀在更新阶段取消；扫描没有启动。".to_owned(),
        });
    }
    let update_incomplete = update_result.as_ref().is_some_and(|result| {
        result.steps.iter().any(|step| {
            matches!(
                step.status,
                UpdateStepStatus::Partial | UpdateStepStatus::Failure
            )
        })
    });
    let mut defender_result = None;
    let mut defender_skipped = None;
    let mut clamav_result = None;
    let mut clamav_skipped = None;
    let mut yara_result = None;
    let mut yara_skipped = None;
    let mut any_success = false;
    let mut any_failure = false;
    let mut any_skipped = false;

    for (index, engine) in request.engines.iter().enumerate() {
        on_progress(CombinedScanProgress {
            engine: *engine,
            stage: "检查就绪".to_owned(),
            completed: index as u64,
            total: request.engines.len() as u64,
            message: format!("正在检查 {} 是否可运行。", engine.as_str()),
        });
        let readiness = match engine {
            ScanEngine::Defender => components.defender_readiness(),
            ScanEngine::ClamAv => components.local_clamav_readiness(),
            ScanEngine::YaraX => components.yara_readiness(),
        }
        .unwrap_or_else(|error| CombinedScanReadiness {
            ready: false,
            details: vec![error.to_string()],
        });
        if !readiness.ready {
            let detail = if readiness.details.is_empty() {
                "未提供具体原因".to_owned()
            } else {
                readiness.details.join("、")
            };
            let reason = format!("{} 未就绪，已跳过：{detail}", engine.as_str());
            match engine {
                ScanEngine::Defender => defender_skipped = Some(reason.clone()),
                ScanEngine::ClamAv => clamav_skipped = Some(reason.clone()),
                ScanEngine::YaraX => yara_skipped = Some(reason.clone()),
            }
            any_skipped = true;
            on_progress(CombinedScanProgress {
                engine: *engine,
                stage: "已跳过".to_owned(),
                completed: index as u64 + 1,
                total: request.engines.len() as u64,
                message: reason.clone(),
            });
            continue;
        }

        on_progress(CombinedScanProgress {
            engine: *engine,
            stage: "扫描中".to_owned(),
            completed: index as u64,
            total: request.engines.len() as u64,
            message: format!("{} 正在扫描。", engine.as_str()),
        });

        match engine {
            ScanEngine::Defender => {
                let result = components
                    .scan_defender(&defender_request(request))
                    .unwrap_or_else(|error| defender_failure(request, error));
                let cancelled = result.status == DefenderScanStatus::Cancelled;
                any_success |= result.status == DefenderScanStatus::Success;
                any_failure |= !matches!(
                    result.status,
                    DefenderScanStatus::Success | DefenderScanStatus::Cancelled
                );
                on_progress(CombinedScanProgress {
                    engine: *engine,
                    stage: "扫描完成".to_owned(),
                    completed: index as u64 + 1,
                    total: request.engines.len() as u64,
                    message: format!("{}：{}。", engine.as_str(), result.message),
                });
                defender_result = Some(result);
                if cancelled {
                    return Ok(cancelled_result(
                        request.update_policy,
                        update_result,
                        defender_result,
                        defender_skipped,
                        clamav_result,
                        clamav_skipped,
                        yara_result,
                        yara_skipped,
                        started,
                    ));
                }
            }
            ScanEngine::ClamAv => {
                let result = components
                    .scan_clamav(&ClamAvScanRequest {
                        custom_path: request.custom_path.clone(),
                        skip_database_update: true,
                    })
                    .unwrap_or_else(|error| clamav_failure(request, error));
                let cancelled = result.status == ClamAvStatus::Cancelled;
                any_success |= result.status == ClamAvStatus::Success;
                any_failure |= !matches!(
                    result.status,
                    ClamAvStatus::Success | ClamAvStatus::Cancelled
                );
                on_progress(CombinedScanProgress {
                    engine: *engine,
                    stage: "扫描完成".to_owned(),
                    completed: index as u64 + 1,
                    total: request.engines.len() as u64,
                    message: format!("{}：{}。", engine.as_str(), result.message),
                });
                clamav_result = Some(result);
                if cancelled {
                    return Ok(cancelled_result(
                        request.update_policy,
                        update_result,
                        defender_result,
                        defender_skipped,
                        clamav_result,
                        clamav_skipped,
                        yara_result,
                        yara_skipped,
                        started,
                    ));
                }
            }
            ScanEngine::YaraX => {
                let result = components
                    .scan_yara(&YaraScanRequest {
                        custom_path: request.custom_path.clone(),
                    })
                    .unwrap_or_else(|error| yara_failure(request, error));
                let cancelled = result.status == YaraScanStatus::Cancelled;
                any_success |= result.status == YaraScanStatus::Success;
                any_failure |= !matches!(
                    result.status,
                    YaraScanStatus::Success | YaraScanStatus::Cancelled
                );
                on_progress(CombinedScanProgress {
                    engine: *engine,
                    stage: "扫描完成".to_owned(),
                    completed: index as u64 + 1,
                    total: request.engines.len() as u64,
                    message: format!("{}：{}。", engine.as_str(), result.message),
                });
                yara_result = Some(result);
                if cancelled {
                    return Ok(cancelled_result(
                        request.update_policy,
                        update_result,
                        defender_result,
                        defender_skipped,
                        clamav_result,
                        clamav_skipped,
                        yara_result,
                        yara_skipped,
                        started,
                    ));
                }
            }
        }
    }

    let status = if any_success && (any_failure || any_skipped || update_incomplete) {
        CombinedScanStatus::Partial
    } else if any_success {
        CombinedScanStatus::Success
    } else {
        CombinedScanStatus::Failure
    };
    let message = match status {
        CombinedScanStatus::Success => "扫描完成，所选引擎均正常结束。",
        CombinedScanStatus::Partial => {
            "扫描部分完成；部分引擎跳过、失败或更新不完整，详见逐项结果。"
        }
        CombinedScanStatus::Failure => "扫描失败；没有引擎成功完成，请查看各引擎状态。",
        CombinedScanStatus::Cancelled => "扫描已取消，未继续启动后续引擎。",
    }
    .to_owned();
    Ok(CombinedScanResult {
        status,
        update_policy: request.update_policy,
        update_result,
        defender_result,
        defender_skipped,
        clamav_result,
        clamav_skipped,
        yara_result,
        yara_skipped,
        elapsed_milliseconds: started.elapsed().as_millis(),
        message,
    })
}

fn validate_request(request: &CombinedScanRequest) -> Result<(), AppError> {
    if request.engines.is_empty() {
        return Err(AppError::new("至少需要选择一个扫描引擎。"));
    }
    for (index, engine) in request.engines.iter().enumerate() {
        if request.engines[..index].contains(engine) {
            return Err(AppError::new("扫描引擎列表不能包含重复项。"));
        }
    }
    if request.level == DefenderScanLevel::Custom
        && request
            .custom_path
            .as_deref()
            .map_or(true, |path| path.trim().is_empty())
    {
        return Err(AppError::new("Custom 联合查杀必须指定扫描路径。"));
    }
    if request.level != DefenderScanLevel::Custom
        && request
            .custom_path
            .as_deref()
            .is_some_and(|path| !path.trim().is_empty())
    {
        return Err(AppError::new("只有 Custom 联合查杀可以指定扫描路径。"));
    }
    if request.defender_options.cpu_throttling > 100 || request.defender_options.timeout_days > 30 {
        return Err(AppError::new(
            "Defender CpuThrottling 范围为 0–100，TimeoutDays 范围为 0–30。",
        ));
    }
    if !matches!(
        request.defender_options.signature_source.as_str(),
        "Default" | "UNC" | "MMPC"
    ) {
        return Err(AppError::new(
            "Defender SignatureUpdateSource 必须是 Default、UNC 或 MMPC。",
        ));
    }
    if request.defender_options.unc_path.is_some()
        && request.defender_options.signature_source != "UNC"
    {
        return Err(AppError::new(
            "Defender UncPath 仅适用于 UNC 签名更新来源。",
        ));
    }
    if request.update_policy == CombinedScanUpdatePolicy::LocalScan
        && (request.defender_options.skip_signature_update
            || request.defender_options.signature_source != "Default"
            || request.defender_options.unc_path.is_some())
    {
        return Err(AppError::new(
            "LocalScan 不接受 Defender 签名更新选项；该模式不会执行定义更新。",
        ));
    }
    Ok(())
}

fn defender_request(request: &CombinedScanRequest) -> DefenderScanRequest {
    let options = &request.defender_options;
    DefenderScanRequest {
        level: request.level,
        custom_path: request.custom_path.clone(),
        boot_sector_scan: request.level == DefenderScanLevel::Custom && options.boot_sector_scan,
        cpu_throttling: options.cpu_throttling,
        disable_remediation: request.level == DefenderScanLevel::Custom
            && options.disable_remediation,
        return_hresult: options.return_hresult,
        timeout_days: options.timeout_days,
        skip_signature_update: true,
        signature_source: "Default".to_owned(),
        unc_path: None,
    }
}

fn defender_failure(request: &CombinedScanRequest, error: AppError) -> DefenderScanResult {
    DefenderScanResult {
        level: request.level,
        status: DefenderScanStatus::Failure,
        signature_update_exit_code: None,
        scan_exit_code: None,
        scan_already_in_progress: false,
        elapsed_milliseconds: 0,
        output: error.to_string(),
        message: "Windows Defender 扫描步骤失败。".to_owned(),
    }
}

fn clamav_failure(request: &CombinedScanRequest, error: AppError) -> ClamAvScanResult {
    ClamAvScanResult {
        status: ClamAvStatus::Failure,
        scan_level: if request.custom_path.is_some() {
            "Custom".to_owned()
        } else {
            "Full".to_owned()
        },
        target_path: request
            .custom_path
            .clone()
            .unwrap_or_else(|| "Users".to_owned()),
        scanner_path: String::new(),
        database_path: String::new(),
        update: None,
        scan_exit_code: None,
        elapsed_milliseconds: 0,
        summary: Default::default(),
        output: error.to_string(),
        message: "ClamAV 必需扫描步骤失败。".to_owned(),
    }
}

fn yara_failure(request: &CombinedScanRequest, error: AppError) -> YaraScanResult {
    YaraScanResult {
        status: YaraScanStatus::Failure,
        target_path: request
            .custom_path
            .clone()
            .unwrap_or_else(|| "Users".to_owned()),
        engine_version: String::new(),
        rule_commit: String::new(),
        match_count: 0,
        findings: Vec::new(),
        exit_code: None,
        elapsed_milliseconds: 0,
        output: error.to_string(),
        message: "YARA-X 扫描步骤失败。".to_owned(),
    }
}

fn cancelled_result(
    update_policy: CombinedScanUpdatePolicy,
    update_result: Option<UpdateDefinitionsResult>,
    defender_result: Option<DefenderScanResult>,
    defender_skipped: Option<String>,
    clamav_result: Option<ClamAvScanResult>,
    clamav_skipped: Option<String>,
    yara_result: Option<YaraScanResult>,
    yara_skipped: Option<String>,
    started: Instant,
) -> CombinedScanResult {
    CombinedScanResult {
        status: CombinedScanStatus::Cancelled,
        update_policy,
        update_result,
        defender_result,
        defender_skipped,
        clamav_result,
        clamav_skipped,
        yara_result,
        yara_skipped,
        elapsed_milliseconds: started.elapsed().as_millis(),
        message: "联合查杀已取消。".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        run_combined_scan, CombinedScanComponents, CombinedScanReadiness, CombinedScanRequest,
        CombinedScanStatus, CombinedScanUpdatePolicy,
    };
    use crate::clamav_scan::{
        ClamAvScanRequest, ClamAvScanResult, ClamAvScanSummary, ClamAvStatus,
    };
    use crate::defender_scan::{
        DefenderScanLevel, DefenderScanOptions, DefenderScanRequest, DefenderScanResult,
        DefenderScanStatus,
    };
    use crate::definition_update::{
        DefinitionUpdateComponents, UpdateStepResult, UpdateStepStatus,
    };
    use crate::error::AppError;
    use crate::yara_scan::{YaraScanRequest, YaraScanResult, YaraScanStatus};
    use std::sync::Mutex;

    struct FakeComponents {
        clamav_ready: bool,
        defender_ready: bool,
        yara_ready: bool,
        clamav_runtime_update_status: UpdateStepStatus,
        calls: Mutex<Vec<&'static str>>,
        defender_update_requests: Mutex<Vec<(String, Option<String>)>>,
    }

    impl FakeComponents {
        fn record(&self, name: &'static str) {
            self.calls.lock().unwrap().push(name);
        }

        fn update(&self, name: &'static str, status: UpdateStepStatus) -> UpdateStepResult {
            self.record(name);
            UpdateStepResult {
                component: name.to_owned(),
                status,
                current_version: None,
                latest_version: None,
                detail: None,
                output: String::new(),
                message: name.to_owned(),
            }
        }
    }

    impl DefinitionUpdateComponents for FakeComponents {
        fn update_clamav_runtime(&self) -> Result<UpdateStepResult, AppError> {
            Ok(self.update("update-clamav-runtime", self.clamav_runtime_update_status))
        }
        fn update_yarax_runtime(&self) -> Result<UpdateStepResult, AppError> {
            Ok(self.update("update-yarax-runtime", UpdateStepStatus::Failure))
        }
        fn update_yarax_rules(&self) -> Result<UpdateStepResult, AppError> {
            Ok(self.update("update-yarax-rules", UpdateStepStatus::Success))
        }
        fn update_clamav_database(&self) -> Result<UpdateStepResult, AppError> {
            Ok(self.update("update-clamav-database", UpdateStepStatus::Success))
        }
        fn update_defender_signatures(&self) -> Result<UpdateStepResult, AppError> {
            Ok(self.update("update-defender", UpdateStepStatus::Success))
        }
        fn update_defender_signatures_from(
            &self,
            signature_source: &str,
            unc_path: Option<&str>,
        ) -> Result<UpdateStepResult, AppError> {
            self.defender_update_requests
                .lock()
                .unwrap()
                .push((signature_source.to_owned(), unc_path.map(str::to_owned)));
            Ok(self.update("update-defender", UpdateStepStatus::Success))
        }
        fn cancel_updates(&self) -> Result<(), AppError> {
            Ok(())
        }
    }

    impl CombinedScanComponents for FakeComponents {
        fn local_clamav_readiness(&self) -> Result<CombinedScanReadiness, AppError> {
            self.record("clamav-ready");
            Ok(CombinedScanReadiness {
                ready: self.clamav_ready,
                details: vec!["test database".to_owned()],
            })
        }
        fn defender_readiness(&self) -> Result<CombinedScanReadiness, AppError> {
            self.record("defender-ready");
            Ok(CombinedScanReadiness {
                ready: self.defender_ready,
                details: vec!["test service".to_owned()],
            })
        }
        fn yara_readiness(&self) -> Result<CombinedScanReadiness, AppError> {
            self.record("yara-ready");
            Ok(CombinedScanReadiness {
                ready: self.yara_ready,
                details: vec!["test rules".to_owned()],
            })
        }
        fn scan_defender(
            &self,
            _request: &DefenderScanRequest,
        ) -> Result<DefenderScanResult, AppError> {
            self.record("scan-defender");
            Ok(DefenderScanResult {
                level: DefenderScanLevel::Quick,
                status: DefenderScanStatus::Success,
                signature_update_exit_code: None,
                scan_exit_code: Some(0),
                scan_already_in_progress: false,
                elapsed_milliseconds: 1,
                output: String::new(),
                message: "clean".to_owned(),
            })
        }
        fn scan_clamav(&self, _request: &ClamAvScanRequest) -> Result<ClamAvScanResult, AppError> {
            self.record("scan-clamav");
            Ok(ClamAvScanResult {
                status: ClamAvStatus::Success,
                scan_level: "Full".to_owned(),
                target_path: "Users".to_owned(),
                scanner_path: "clamscan.exe".to_owned(),
                database_path: "db".to_owned(),
                update: None,
                scan_exit_code: Some(0),
                elapsed_milliseconds: 1,
                summary: ClamAvScanSummary::default(),
                output: String::new(),
                message: "clean".to_owned(),
            })
        }
        fn scan_yara(&self, _request: &YaraScanRequest) -> Result<YaraScanResult, AppError> {
            self.record("scan-yara");
            Ok(YaraScanResult {
                status: YaraScanStatus::Success,
                target_path: "Users".to_owned(),
                engine_version: "1.2.3".to_owned(),
                rule_commit: "a".repeat(40),
                match_count: 0,
                findings: Vec::new(),
                exit_code: Some(0),
                elapsed_milliseconds: 1,
                output: String::new(),
                message: "clean".to_owned(),
            })
        }
    }

    fn components(clamav_ready: bool, defender_ready: bool, yara_ready: bool) -> FakeComponents {
        FakeComponents {
            clamav_ready,
            defender_ready,
            yara_ready,
            clamav_runtime_update_status: UpdateStepStatus::Success,
            calls: Mutex::new(Vec::new()),
            defender_update_requests: Mutex::new(Vec::new()),
        }
    }

    fn request(policy: CombinedScanUpdatePolicy) -> CombinedScanRequest {
        CombinedScanRequest {
            level: DefenderScanLevel::Quick,
            custom_path: None,
            update_policy: policy,
            defender_options: DefenderScanOptions::default(),
            engines: vec![
                super::ScanEngine::Defender,
                super::ScanEngine::ClamAv,
                super::ScanEngine::YaraX,
            ],
        }
    }

    #[test]
    fn local_scan_policy_skips_updates_and_skips_unready_clamav() {
        let fake = components(false, true, true);
        let result =
            run_combined_scan(&fake, &request(CombinedScanUpdatePolicy::LocalScan)).unwrap();
        assert_eq!(result.status, CombinedScanStatus::Partial);
        assert!(result.update_result.is_none());
        assert!(result.clamav_result.is_none());
        assert!(result.clamav_skipped.is_some());
        assert_eq!(
            *fake.calls.lock().unwrap(),
            vec![
                "defender-ready",
                "scan-defender",
                "clamav-ready",
                "yara-ready",
                "scan-yara"
            ]
        );
    }

    #[test]
    fn local_scan_rejects_defender_update_options_before_running_components() {
        let fake = components(true, true, true);
        let mut requests = Vec::new();

        let mut skip_update = request(CombinedScanUpdatePolicy::LocalScan);
        skip_update.defender_options.skip_signature_update = true;
        requests.push(skip_update);

        let mut alternate_source = request(CombinedScanUpdatePolicy::LocalScan);
        alternate_source.defender_options.signature_source = "MMPC".to_owned();
        requests.push(alternate_source);

        let mut unc_source = request(CombinedScanUpdatePolicy::LocalScan);
        unc_source.defender_options.signature_source = "UNC".to_owned();
        unc_source.defender_options.unc_path = Some(r"\\server\share".to_owned());
        requests.push(unc_source);

        for request in requests {
            assert!(run_combined_scan(&fake, &request).is_err());
            assert!(fake.calls.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn update_then_scan_passes_defender_unc_source_to_shared_update_pipeline() {
        let fake = components(true, true, true);
        let mut request = request(CombinedScanUpdatePolicy::UpdateThenScan);
        request.defender_options.signature_source = "UNC".to_owned();
        request.defender_options.unc_path = Some(r"\\server\share".to_owned());

        let result = run_combined_scan(&fake, &request).unwrap();

        assert!(result.update_result.is_some());
        assert_eq!(
            *fake.defender_update_requests.lock().unwrap(),
            vec![("UNC".to_owned(), Some(r"\\server\share".to_owned()))]
        );
    }

    #[test]
    fn update_then_scan_skips_only_defender_signature_update_when_requested() {
        let fake = components(true, true, true);
        let mut request = request(CombinedScanUpdatePolicy::UpdateThenScan);
        request.defender_options.skip_signature_update = true;

        let result = run_combined_scan(&fake, &request).unwrap();

        let updates = result.update_result.unwrap();
        assert_eq!(updates.steps.len(), 5);
        assert_eq!(
            updates
                .steps
                .iter()
                .map(|step| step.status)
                .collect::<Vec<_>>(),
            vec![
                UpdateStepStatus::Success,
                UpdateStepStatus::Failure,
                UpdateStepStatus::Success,
                UpdateStepStatus::Success,
                UpdateStepStatus::Success,
            ]
        );
        let defender = updates
            .steps
            .iter()
            .find(|step| step.component == "DefenderSignatureUpdate")
            .unwrap();
        assert_eq!(defender.status, UpdateStepStatus::Success);
        assert_eq!(defender.detail.as_deref(), Some("按用户设置跳过"));
        assert!(fake.defender_update_requests.lock().unwrap().is_empty());
        assert_eq!(
            fake.calls.lock().unwrap()[..4],
            [
                "update-clamav-runtime",
                "update-yarax-runtime",
                "update-yarax-rules",
                "update-clamav-database"
            ]
        );
    }

    #[test]
    fn update_failures_fall_back_to_ready_local_clamav_and_optional_engines_skip() {
        let fake = components(true, false, false);
        let result =
            run_combined_scan(&fake, &request(CombinedScanUpdatePolicy::UpdateThenScan)).unwrap();
        assert_eq!(result.status, CombinedScanStatus::Partial);
        assert_eq!(result.update_result.as_ref().unwrap().steps.len(), 5);
        assert!(result.defender_skipped.is_some());
        assert!(result.yara_skipped.is_some());
        assert_eq!(
            result.clamav_result.as_ref().unwrap().status,
            ClamAvStatus::Success
        );
        assert_eq!(fake.calls.lock().unwrap().last(), Some(&"yara-ready"));
    }

    #[test]
    fn combined_update_continues_after_clamav_runtime_failure_when_local_scan_is_ready() {
        let mut fake = components(true, false, false);
        fake.clamav_runtime_update_status = UpdateStepStatus::Failure;
        let result =
            run_combined_scan(&fake, &request(CombinedScanUpdatePolicy::UpdateThenScan)).unwrap();

        assert_eq!(result.status, CombinedScanStatus::Partial);
        assert_eq!(result.update_result.as_ref().unwrap().steps.len(), 5);
        assert!(result.clamav_result.is_some());
        assert_eq!(
            fake.calls.lock().unwrap().first(),
            Some(&"update-clamav-runtime")
        );
        assert_eq!(
            fake.calls.lock().unwrap().get(1),
            Some(&"update-yarax-runtime")
        );
    }

    #[test]
    fn custom_scan_requires_a_target_before_any_update_or_scan() {
        let fake = components(true, true, true);
        let mut request = request(CombinedScanUpdatePolicy::LocalScan);
        request.level = DefenderScanLevel::Custom;
        assert!(run_combined_scan(&fake, &request).is_err());
        assert!(fake.calls.lock().unwrap().is_empty());
    }
}
