use crate::defender_scan::DefenderScanOptions;
use crate::error::AppError;
use std::time::Instant;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefenderUpdateOptions {
    pub skip_signature_update: bool,
    pub signature_source: String,
    pub unc_path: Option<String>,
}

impl Default for DefenderUpdateOptions {
    fn default() -> Self {
        Self {
            skip_signature_update: false,
            signature_source: "Default".to_owned(),
            unc_path: None,
        }
    }
}

impl From<&DefenderScanOptions> for DefenderUpdateOptions {
    fn from(options: &DefenderScanOptions) -> Self {
        Self {
            skip_signature_update: options.skip_signature_update,
            signature_source: options.signature_source.clone(),
            unc_path: options.unc_path.clone(),
        }
    }
}

type UpdateOperation = fn(&dyn DefinitionUpdateComponents) -> Result<UpdateStepResult, AppError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateStepStatus {
    Success,
    Partial,
    Failure,
    Cancelled,
}

impl UpdateStepStatus {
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
pub struct UpdateStepResult {
    pub component: String,
    pub status: UpdateStepStatus,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub detail: Option<String>,
    pub output: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateDefinitionsResult {
    pub status: UpdateStepStatus,
    pub steps: Vec<UpdateStepResult>,
    pub elapsed_milliseconds: u128,
    pub message: String,
}

pub trait DefinitionUpdateComponents: Send + Sync {
    fn update_clamav_runtime(&self) -> Result<UpdateStepResult, AppError>;
    fn update_yarax_runtime(&self) -> Result<UpdateStepResult, AppError>;
    fn update_yarax_rules(&self) -> Result<UpdateStepResult, AppError>;
    fn update_clamav_database(&self) -> Result<UpdateStepResult, AppError>;
    fn update_defender_signatures(&self) -> Result<UpdateStepResult, AppError>;
    fn update_defender_signatures_from(
        &self,
        signature_source: &str,
        unc_path: Option<&str>,
    ) -> Result<UpdateStepResult, AppError> {
        if signature_source == "Default" && unc_path.is_none() {
            self.update_defender_signatures()
        } else {
            Err(AppError::new(
                "当前定义更新组件不支持指定 Defender 签名来源。",
            ))
        }
    }
    fn cancel_updates(&self) -> Result<(), AppError>;
}

pub trait DefinitionUpdater: Send + Sync {
    fn update_definitions(
        &self,
        defender_options: &DefenderUpdateOptions,
    ) -> Result<UpdateDefinitionsResult, AppError>;
    fn cancel_updates(&self) -> Result<(), AppError>;
}

pub fn run_definition_updates(
    components: &dyn DefinitionUpdateComponents,
) -> UpdateDefinitionsResult {
    run_definition_updates_inner(components, true, DefenderUpdateOptions::default())
}

pub fn run_combined_definition_updates(
    components: &dyn DefinitionUpdateComponents,
) -> UpdateDefinitionsResult {
    run_definition_updates_inner(components, false, DefenderUpdateOptions::default())
}

pub fn run_combined_definition_updates_with_defender_options(
    components: &dyn DefinitionUpdateComponents,
    options: &DefenderScanOptions,
) -> UpdateDefinitionsResult {
    run_definition_updates_inner(components, false, DefenderUpdateOptions::from(options))
}

pub fn run_definition_updates_with_defender_options(
    components: &dyn DefinitionUpdateComponents,
    options: &DefenderUpdateOptions,
) -> UpdateDefinitionsResult {
    run_definition_updates_inner(components, true, options.clone())
}

fn run_definition_updates_inner(
    components: &dyn DefinitionUpdateComponents,
    stop_if_runtime_update_fails: bool,
    defender_options: DefenderUpdateOptions,
) -> UpdateDefinitionsResult {
    let started = Instant::now();
    let mut steps = Vec::with_capacity(5);
    let operations: [(&str, UpdateOperation); 4] = [
        ("ClamAVRuntimeUpdate", |component| {
            component.update_clamav_runtime()
        }),
        ("YaraXRuntimeUpdate", |component| {
            component.update_yarax_runtime()
        }),
        ("YaraXRulesUpdate", |component| {
            component.update_yarax_rules()
        }),
        ("ClamAVUpdate", |component| {
            component.update_clamav_database()
        }),
    ];
    let mut continue_updates = true;
    for (component, operation) in operations {
        let mut step = match operation(components) {
            Ok(result) => result,
            Err(error) => UpdateStepResult {
                component: component.to_owned(),
                status: UpdateStepStatus::Failure,
                current_version: None,
                latest_version: None,
                detail: None,
                output: String::new(),
                message: error.to_string(),
            },
        };
        step.component = component.to_owned();
        let cancelled = step.status == UpdateStepStatus::Cancelled;
        let stop_after_clamav_runtime = stop_if_runtime_update_fails
            && component == "ClamAVRuntimeUpdate"
            && step.status != UpdateStepStatus::Success;
        steps.push(step);
        if cancelled || stop_after_clamav_runtime {
            continue_updates = false;
            break;
        }
    }
    if continue_updates {
        let mut step = match &defender_options {
            options if options.skip_signature_update => Ok(UpdateStepResult {
                component: "DefenderSignatureUpdate".to_owned(),
                status: UpdateStepStatus::Success,
                current_version: None,
                latest_version: None,
                detail: Some("按用户设置跳过".to_owned()),
                output: String::new(),
                message: "已按设置跳过 Defender 签名更新；其他安全定义仍按序更新。".to_owned(),
            }),
            options => components.update_defender_signatures_from(
                &options.signature_source,
                options.unc_path.as_deref(),
            ),
        }
        .unwrap_or_else(|error| UpdateStepResult {
            component: "DefenderSignatureUpdate".to_owned(),
            status: UpdateStepStatus::Failure,
            current_version: None,
            latest_version: None,
            detail: None,
            output: String::new(),
            message: error.to_string(),
        });
        step.component = "DefenderSignatureUpdate".to_owned();
        steps.push(step);
    }
    let defender_skipped = steps.iter().any(|step| {
        step.component == "DefenderSignatureUpdate"
            && step.detail.as_deref() == Some("按用户设置跳过")
    });
    let successes = steps
        .iter()
        .filter(|step| {
            step.status == UpdateStepStatus::Success
                && !(step.component == "DefenderSignatureUpdate"
                    && step.detail.as_deref() == Some("按用户设置跳过"))
        })
        .count();
    let has_failure = steps
        .iter()
        .any(|step| step.status == UpdateStepStatus::Failure);
    let has_partial = steps
        .iter()
        .any(|step| step.status == UpdateStepStatus::Partial);
    let cancelled = steps
        .iter()
        .any(|step| step.status == UpdateStepStatus::Cancelled);
    let status = if cancelled {
        UpdateStepStatus::Cancelled
    } else if has_partial || (has_failure && successes > 0) {
        UpdateStepStatus::Partial
    } else if has_failure {
        UpdateStepStatus::Failure
    } else {
        UpdateStepStatus::Success
    };
    let message = match (status, defender_skipped) {
        (UpdateStepStatus::Success, true) => "安全定义更新已完成；Defender 签名更新按设置跳过。",
        (UpdateStepStatus::Success, false) => "所有安全智能、病毒库和扫描引擎更新步骤均已完成。",
        (UpdateStepStatus::Partial, _) => "部分更新步骤未完全成功；各组件结果已分别列出。",
        (UpdateStepStatus::Failure, _) => "所有更新步骤均失败；请检查逐项错误信息。",
        (UpdateStepStatus::Cancelled, _) => "更新流程已取消；尚未执行的步骤已停止。",
    }
    .to_owned();
    UpdateDefinitionsResult {
        status,
        steps,
        elapsed_milliseconds: started.elapsed().as_millis(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        run_definition_updates, DefinitionUpdateComponents, UpdateStepResult, UpdateStepStatus,
    };
    use crate::error::AppError;
    use std::sync::Mutex;

    struct FakeComponents {
        statuses: Vec<UpdateStepStatus>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl FakeComponents {
        fn run(&self, name: &'static str) -> Result<UpdateStepResult, AppError> {
            self.calls.lock().unwrap().push(name);
            let status = self.statuses[self.calls.lock().unwrap().len() - 1];
            Ok(UpdateStepResult {
                component: name.to_owned(),
                status,
                current_version: None,
                latest_version: None,
                detail: None,
                output: String::new(),
                message: name.to_owned(),
            })
        }
    }

    impl DefinitionUpdateComponents for FakeComponents {
        fn update_clamav_runtime(&self) -> Result<UpdateStepResult, AppError> {
            self.run("ClamAVRuntimeUpdate")
        }
        fn update_yarax_runtime(&self) -> Result<UpdateStepResult, AppError> {
            self.run("YaraXRuntimeUpdate")
        }
        fn update_yarax_rules(&self) -> Result<UpdateStepResult, AppError> {
            self.run("YaraXRulesUpdate")
        }
        fn update_clamav_database(&self) -> Result<UpdateStepResult, AppError> {
            self.run("ClamAVUpdate")
        }
        fn update_defender_signatures(&self) -> Result<UpdateStepResult, AppError> {
            self.run("DefenderSignatureUpdate")
        }
        fn cancel_updates(&self) -> Result<(), AppError> {
            Ok(())
        }
    }

    #[test]
    fn runs_every_update_step_and_reports_partial_success() {
        let components = FakeComponents {
            statuses: vec![
                UpdateStepStatus::Success,
                UpdateStepStatus::Failure,
                UpdateStepStatus::Success,
                UpdateStepStatus::Success,
                UpdateStepStatus::Success,
            ],
            calls: Mutex::new(Vec::new()),
        };
        let result = run_definition_updates(&components);
        assert_eq!(result.status, UpdateStepStatus::Partial);
        assert_eq!(result.steps.len(), 5);
        assert_eq!(
            *components.calls.lock().unwrap(),
            vec![
                "ClamAVRuntimeUpdate",
                "YaraXRuntimeUpdate",
                "YaraXRulesUpdate",
                "ClamAVUpdate",
                "DefenderSignatureUpdate"
            ]
        );
    }

    #[test]
    fn cancellation_stops_later_update_steps() {
        let components = FakeComponents {
            statuses: vec![UpdateStepStatus::Success, UpdateStepStatus::Cancelled],
            calls: Mutex::new(Vec::new()),
        };
        let result = run_definition_updates(&components);
        assert_eq!(result.status, UpdateStepStatus::Cancelled);
        assert_eq!(result.steps.len(), 2);
        assert_eq!(components.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn partial_component_results_remain_partial_without_full_successes() {
        let components = FakeComponents {
            statuses: vec![UpdateStepStatus::Partial; 5],
            calls: Mutex::new(Vec::new()),
        };
        let result = run_definition_updates(&components);
        assert_eq!(result.status, UpdateStepStatus::Partial);
    }

    #[test]
    fn failed_clamav_runtime_stops_the_legacy_update_sequence() {
        let components = FakeComponents {
            statuses: vec![UpdateStepStatus::Failure],
            calls: Mutex::new(Vec::new()),
        };
        let result = run_definition_updates(&components);
        assert_eq!(result.status, UpdateStepStatus::Failure);
        assert_eq!(result.steps.len(), 1);
    }
}
