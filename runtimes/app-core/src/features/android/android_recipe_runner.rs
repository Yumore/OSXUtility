use crate::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use crate::android_recipe::{
    AndroidActionPlan, AndroidBuildMatch, AndroidRecipeAction, AndroidRecipeCatalog,
    AndroidRecipeFeatureSurface, AndroidRecipeImplementationStatus, AndroidRecipeMatchKind,
    AndroidRecipeMigrationGate, AndroidRecipePageIdentity, AndroidRecipeSelection,
    AndroidRecipeSourceEvidence, AndroidRecipeSourceEvidenceStatus,
    AndroidRecipeStepExecutionStatus, AndroidRecipeStepMetadataStatus,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MAX_ANDROID_RECIPE_RUN_STEPS: usize = 256;
pub const MAX_ANDROID_RECIPE_ROUTE_STEPS: usize = 16;

/// Static coverage only; constructing this report never reads or changes an Android device.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeStepCoverage {
    pub index: usize,
    pub source_label: String,
    pub surface: AndroidRecipeFeatureSurface,
    pub metadata_status: AndroidRecipeStepMetadataStatus,
    pub execution_status: AndroidRecipeStepExecutionStatus,
    #[serde(default)]
    pub source_evidence: AndroidRecipeSourceEvidence,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeCoverageReport {
    pub recipe_id: String,
    pub source_revision: String,
    pub implementation_status: AndroidRecipeImplementationStatus,
    pub mapped_metadata_count: usize,
    #[serde(default)]
    pub partial_source_evidence_count: usize,
    #[serde(default)]
    pub unsupported_source_evidence_count: usize,
    pub unsupported_step_count: usize,
    pub executable_step_count: usize,
    pub shared_migration_gates: Vec<AndroidRecipeMigrationGate>,
    pub recipe_migration_gates: Vec<AndroidRecipeMigrationGate>,
    pub steps: Vec<AndroidRecipeStepCoverage>,
}

impl AndroidRecipeCoverageReport {
    /// Reports bounded source evidence only. It never authorizes or executes a source step.
    pub fn from_catalog(catalog: &AndroidRecipeCatalog, recipe_id: &str) -> Result<Self, String> {
        catalog.validate()?;
        let recipe = catalog
            .recipes
            .iter()
            .find(|recipe| recipe.id == recipe_id)
            .ok_or_else(|| "Android 配方目录中没有该配方 ID。".to_owned())?;
        if recipe.source_step_semantics.len() != recipe.source_steps.len() {
            return Err("该配方的来源步骤元数据不完整；拒绝生成覆盖摘要。".to_owned());
        }

        let steps: Vec<AndroidRecipeStepCoverage> = recipe
            .source_step_semantics
            .iter()
            .enumerate()
            .map(|(index, semantics)| AndroidRecipeStepCoverage {
                index,
                source_label: semantics.source_step.clone(),
                surface: semantics.surface,
                metadata_status: semantics.metadata_status,
                execution_status: semantics.execution_status,
                source_evidence: semantics.source_evidence.clone(),
            })
            .collect();
        let mapped_metadata_count = steps
            .iter()
            .filter(|step| {
                step.metadata_status == AndroidRecipeStepMetadataStatus::SurfaceLabelOnly
            })
            .count();
        let unsupported_step_count = steps
            .iter()
            .filter(|step| step.execution_status == AndroidRecipeStepExecutionStatus::Unsupported)
            .count();
        let partial_source_evidence_count = steps
            .iter()
            .filter(|step| {
                step.source_evidence.status == AndroidRecipeSourceEvidenceStatus::Partial
            })
            .count();
        let unsupported_source_evidence_count = steps
            .iter()
            .filter(|step| {
                step.source_evidence.status == AndroidRecipeSourceEvidenceStatus::Unsupported
            })
            .count();

        Ok(Self {
            recipe_id: recipe.id.clone(),
            source_revision: recipe.source_revision.clone(),
            implementation_status: recipe.implementation_status,
            mapped_metadata_count,
            partial_source_evidence_count,
            unsupported_source_evidence_count,
            unsupported_step_count,
            executable_step_count: steps
                .iter()
                .filter(|step| {
                    step.execution_status == AndroidRecipeStepExecutionStatus::Executable
                })
                .count(),
            shared_migration_gates: catalog.migration_gates.clone(),
            recipe_migration_gates: recipe.migration_gates.clone(),
            steps,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidRecipeActionKind {
    StartActivity,
    NavigateToPage,
    WaitForPage,
    SetUiToggle,
    SetNotificationChannel,
    SetPackageSuspended,
    SetQuickAppService,
    ReturnHome,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidRecipeStepStatus {
    Pending,
    ActivityStartWouldRun,
    NavigationTargetFound,
    PageFound,
    AlreadyAtDesiredState,
    ChangeWouldBeRequired,
    CurrentPageNotMatched,
    PageIdentityUnverified,
    TargetNotFound,
    TargetAmbiguous,
    ControlNotSupported,
    ControlDisabled,
    SkippedSafeMode,
    UnsupportedAction,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidRecipeInspectionState {
    Planned,
    Inspecting,
    Completed,
    Partial,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidRecipeRouteOutcome {
    Completed,
    Failed,
    Cancelled,
    TimedOut,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidRecipeRouteStepStatus {
    ActivityStarted,
    PageNavigated,
    PageConfirmed,
    /// A launch or tap was issued, but the resulting page identity was not confirmed.
    OutcomeUnconfirmed,
    Failed,
    Cancelled,
    NotRun,
}

/// Result of a bounded route containing navigation and page-identity checks only.
/// It intentionally excludes device identifiers, page text, and command output.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeRouteStepResult {
    pub index: usize,
    pub step_id: String,
    pub status: AndroidRecipeRouteStepStatus,
    pub identity_checks: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeRouteResult {
    pub recipe_id: String,
    pub outcome: AndroidRecipeRouteOutcome,
    pub steps: Vec<AndroidRecipeRouteStepResult>,
}

/// A route may only sequence fixed Activity starts, same-app single-hop navigation, and
/// identity-bound waits. Any device-setting or package mutation must use a dedicated executor.
pub fn validate_read_only_recipe_route(actions: &[AndroidRecipeAction]) -> Result<(), String> {
    if actions.is_empty() || actions.len() > MAX_ANDROID_RECIPE_ROUTE_STEPS {
        return Err("Android 配方路由步骤数量无效或超过限制。".to_owned());
    }
    let mut current_page: Option<&AndroidRecipePageIdentity> = None;
    for action in actions {
        match action {
            AndroidRecipeAction::StartActivity { page_identity, .. } => {
                page_identity.expectation()?;
                if !route_page_component_belongs_to_package(
                    &page_identity.owner_package,
                    &page_identity.owner_component,
                ) {
                    return Err("Android 路由 Activity 必须属于固定目标应用。".to_owned());
                }
                current_page = Some(page_identity);
            }
            AndroidRecipeAction::NavigateToPage {
                labels,
                source_page_identity,
                target_page_identity,
                ..
            } => {
                validate_route_labels(labels)?;
                if labels.len() != 1
                    || source_page_identity.owner_package != target_page_identity.owner_package
                    || source_page_identity == target_page_identity
                    || current_page.is_some_and(|current| current != source_page_identity)
                {
                    return Err("Android 路由只允许固定同应用单跳导航。".to_owned());
                }
                source_page_identity.expectation()?;
                target_page_identity.expectation()?;
                if !route_page_component_belongs_to_package(
                    &source_page_identity.owner_package,
                    &source_page_identity.owner_component,
                ) || !route_page_component_belongs_to_package(
                    &target_page_identity.owner_package,
                    &target_page_identity.owner_component,
                ) {
                    return Err("Android 路由页面组件必须属于固定目标应用。".to_owned());
                }
                current_page = Some(target_page_identity);
            }
            AndroidRecipeAction::WaitForPage {
                expected_titles,
                timeout_seconds,
                page_identity: Some(page_identity),
                ..
            } => {
                validate_route_labels(expected_titles)?;
                if *timeout_seconds == 0
                    || *timeout_seconds > 120
                    || expected_titles.len() != 1
                    || expected_titles[0] != page_identity.title
                    || current_page.is_some_and(|current| current != page_identity)
                {
                    return Err("Android 路由等待必须绑定唯一固定页面标题。".to_owned());
                }
                page_identity.expectation()?;
                if !route_page_component_belongs_to_package(
                    &page_identity.owner_package,
                    &page_identity.owner_component,
                ) {
                    return Err("Android 路由等待页面组件必须属于固定目标应用。".to_owned());
                }
                current_page = Some(page_identity);
            }
            AndroidRecipeAction::WaitForPage {
                page_identity: None,
                ..
            }
            | AndroidRecipeAction::SetUiToggle { .. }
            | AndroidRecipeAction::SetNotificationChannel { .. }
            | AndroidRecipeAction::SetPackageSuspended { .. }
            | AndroidRecipeAction::SetQuickAppService { .. }
            | AndroidRecipeAction::ReturnHome { .. } => {
                return Err("Android 路由包含不支持的动作类型；未访问设备。".to_owned());
            }
        }
    }
    Ok(())
}

fn validate_route_labels(labels: &[String]) -> Result<(), String> {
    if labels.is_empty() || labels.len() > 24 {
        return Err("Android 路由标签数量无效。".to_owned());
    }
    if labels.iter().any(|label| {
        label.trim().is_empty() || label.len() > 128 || label.chars().any(char::is_control)
    }) {
        return Err("Android 路由标签无效。".to_owned());
    }
    Ok(())
}

fn route_page_component_belongs_to_package(package: &str, component: &str) -> bool {
    (component.starts_with('.') && component.len() > 1)
        || component
            .strip_prefix(package)
            .is_some_and(|suffix| suffix.starts_with('.') && suffix.len() > 1)
}

/// Successful result for one validated, same-app page navigation. It intentionally omits device
/// identifiers and observed page text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeNavigationResult {
    pub recipe_id: String,
    pub step_id: String,
    pub identity_checks: u8,
}

/// Successful result for one fixed, source-validated Android Activity launch. It intentionally
/// omits the package, component, device serial, and observed page text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeActivityStartResult {
    pub recipe_id: String,
    pub step_id: String,
    pub identity_checks: u8,
}

/// Successful result for one source-validated UI toggle transaction. Device serials, page labels,
/// and target text are omitted; the backup ID is returned so the caller can retain the receipt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeToggleResult {
    pub recipe_id: String,
    pub step_id: String,
    pub before_enabled: bool,
    pub enabled: bool,
    pub backup_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeStepInspection {
    pub index: usize,
    pub step_id: String,
    pub action_kind: AndroidRecipeActionKind,
    pub status: AndroidRecipeStepStatus,
    pub observed_enabled: Option<bool>,
    pub desired_enabled: Option<bool>,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeInspectionReport {
    pub recipe_id: String,
    /// Hash of the selected device and immutable action plan; it never contains the serial.
    pub plan_fingerprint: String,
    pub state: AndroidRecipeInspectionState,
    pub requires_confirmation: bool,
    pub backup_required: bool,
    pub steps: Vec<AndroidRecipeStepInspection>,
}

impl AndroidRecipeActionKind {
    fn from_action(action: &AndroidRecipeAction) -> Self {
        match action {
            AndroidRecipeAction::StartActivity { .. } => Self::StartActivity,
            AndroidRecipeAction::NavigateToPage { .. } => Self::NavigateToPage,
            AndroidRecipeAction::WaitForPage { .. } => Self::WaitForPage,
            AndroidRecipeAction::SetUiToggle { .. } => Self::SetUiToggle,
            AndroidRecipeAction::SetNotificationChannel { .. } => Self::SetNotificationChannel,
            AndroidRecipeAction::SetPackageSuspended { .. } => Self::SetPackageSuspended,
            AndroidRecipeAction::SetQuickAppService { .. } => Self::SetQuickAppService,
            AndroidRecipeAction::ReturnHome { .. } => Self::ReturnHome,
        }
    }
}

impl AndroidRecipeAction {
    fn step_id(&self) -> &str {
        match self {
            Self::StartActivity { step_id, .. }
            | Self::NavigateToPage { step_id, .. }
            | Self::WaitForPage { step_id, .. }
            | Self::SetUiToggle { step_id, .. }
            | Self::SetNotificationChannel { step_id, .. }
            | Self::SetPackageSuspended { step_id, .. }
            | Self::SetQuickAppService { step_id, .. }
            | Self::ReturnHome { step_id } => step_id,
        }
    }

    fn desired_enabled(&self) -> Option<bool> {
        match self {
            Self::SetUiToggle { intent, .. } => Some(intent.target_enabled()),
            Self::SetNotificationChannel {
                desired_enabled, ..
            }
            | Self::SetQuickAppService {
                desired_enabled, ..
            } => Some(*desired_enabled),
            Self::SetPackageSuspended {
                desired_suspended, ..
            } => Some(!*desired_suspended),
            Self::StartActivity { .. }
            | Self::NavigateToPage { .. }
            | Self::WaitForPage { .. }
            | Self::ReturnHome { .. } => None,
        }
    }
}

/// Builds a plan only for a validated, executable recipe with an exact model and build match.
/// Same-brand fallbacks, unresolved gates, missing build constraints, and safe-mode selections
/// remain diagnostic-only and cannot produce an action plan.
pub fn plan_android_recipe_actions(
    device: &AndroidDeviceInfo,
    selection: &AndroidRecipeSelection,
) -> Result<AndroidActionPlan, String> {
    if device.connection_state != AndroidConnectionState::Device {
        return Err("Android 设备尚未处于可用连接状态。".to_owned());
    }
    if !is_valid_device_serial(&device.serial) {
        return Err("Android 设备标识无效；未生成机型配方计划。".to_owned());
    }
    let recipe = selection
        .recipe
        .as_ref()
        .ok_or_else(|| "当前设备没有可供预览的机型配方。".to_owned())?;
    recipe
        .validate_for_execution(&selection.shared_migration_gates)
        .map_err(|_| "Android 配方未通过执行前安全校验；拒绝生成动作计划。".to_owned())?;
    if recipe.implementation_status != AndroidRecipeImplementationStatus::Executable
        || recipe.actions.is_empty()
    {
        return Err("该机型配方尚未完成全部来源步骤映射；当前仅支持诊断。".to_owned());
    }
    if !selection.shared_migration_gates.is_empty()
        || !recipe.migration_gates.is_empty()
        || recipe.build_constraints.is_empty()
        || selection.build_match != AndroidBuildMatch::Matched
        || selection.match_kind != AndroidRecipeMatchKind::ExactModel
        || selection.safe_mode
    {
        return Err(
            "配方仍有共享或逐配方门槛，或没有精确机型/系统版本命中；拒绝生成动作计划。".to_owned(),
        );
    }
    if selection.match_kind == AndroidRecipeMatchKind::Unsupported {
        return Err("当前机型配方匹配结果不受支持。".to_owned());
    }
    if recipe.actions.len() > MAX_ANDROID_RECIPE_RUN_STEPS {
        return Err("机型配方动作数量超过安全限制。".to_owned());
    }
    Ok(AndroidActionPlan {
        device_serial: device.serial.clone(),
        recipe_id: recipe.id.clone(),
        selection: selection.clone(),
        actions: recipe.actions.clone(),
        backup_required: recipe
            .actions
            .iter()
            .any(AndroidRecipeAction::mutates_device),
    })
}

impl AndroidRecipeInspectionReport {
    pub fn new(plan: &AndroidActionPlan) -> Result<Self, String> {
        let recipe = plan
            .selection
            .recipe
            .as_ref()
            .ok_or_else(|| "配方预览缺少已选配方。".to_owned())?;
        recipe
            .validate_for_execution(&plan.selection.shared_migration_gates)
            .map_err(|_| "Android 配方未通过执行前安全校验；拒绝生成预览。".to_owned())?;
        if plan.recipe_id != recipe.id
            || plan.actions != recipe.actions
            || plan.actions.is_empty()
            || plan.actions.len() > MAX_ANDROID_RECIPE_RUN_STEPS
            || recipe.implementation_status != AndroidRecipeImplementationStatus::Executable
            || !plan.selection.shared_migration_gates.is_empty()
            || !recipe.migration_gates.is_empty()
            || recipe.build_constraints.is_empty()
            || plan.selection.build_match != AndroidBuildMatch::Matched
            || plan.selection.match_kind != AndroidRecipeMatchKind::ExactModel
            || plan.selection.safe_mode
            || plan.backup_required != plan.actions.iter().any(AndroidRecipeAction::mutates_device)
        {
            return Err("机型配方计划与受限 Rust 配方数据不一致。".to_owned());
        }
        let fingerprint = plan_fingerprint(plan)?;
        let steps = plan
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| AndroidRecipeStepInspection {
                index,
                step_id: action.step_id().to_owned(),
                action_kind: AndroidRecipeActionKind::from_action(action),
                status: AndroidRecipeStepStatus::Pending,
                observed_enabled: None,
                desired_enabled: action.desired_enabled(),
                message: String::new(),
            })
            .collect();
        Ok(Self {
            recipe_id: plan.recipe_id.clone(),
            plan_fingerprint: fingerprint,
            state: AndroidRecipeInspectionState::Planned,
            requires_confirmation: plan.requires_confirmation(),
            backup_required: plan.backup_required,
            steps,
        })
    }

    pub fn begin(&mut self) -> Result<(), String> {
        if self.state != AndroidRecipeInspectionState::Planned {
            return Err("Android 配方检查状态不能重复启动。".to_owned());
        }
        self.state = AndroidRecipeInspectionState::Inspecting;
        Ok(())
    }

    pub fn record_step(
        &mut self,
        index: usize,
        status: AndroidRecipeStepStatus,
        observed_enabled: Option<bool>,
        message: impl Into<String>,
    ) -> Result<(), String> {
        if self.state != AndroidRecipeInspectionState::Inspecting
            || status == AndroidRecipeStepStatus::Pending
            || status == AndroidRecipeStepStatus::Cancelled
        {
            return Err("Android 配方步骤检查状态无效。".to_owned());
        }
        let Some(existing_step) = self.steps.get(index) else {
            return Err("Android 配方步骤索引超出范围。".to_owned());
        };
        if existing_step.status != AndroidRecipeStepStatus::Pending
            || self.steps[..index]
                .iter()
                .any(|previous| previous.status == AndroidRecipeStepStatus::Pending)
        {
            return Err("Android 配方步骤必须按顺序且只记录一次。".to_owned());
        }
        if observed_enabled.is_some() && existing_step.desired_enabled.is_none() {
            return Err("只读页面动作不能记录开关状态。".to_owned());
        }
        let message = message.into();
        if message.len() > 256 || message.chars().any(char::is_control) {
            return Err("Android 配方步骤说明无效或超过长度限制。".to_owned());
        }
        let step = &mut self.steps[index];
        step.status = status;
        step.observed_enabled = observed_enabled;
        step.message = message;
        Ok(())
    }

    pub fn finish(&mut self) -> Result<(), String> {
        if self.state != AndroidRecipeInspectionState::Inspecting
            || self
                .steps
                .iter()
                .any(|step| step.status == AndroidRecipeStepStatus::Pending)
        {
            return Err("Android 配方检查仍有未完成步骤。".to_owned());
        }
        self.state = if self
            .steps
            .iter()
            .any(|step| step.status == AndroidRecipeStepStatus::Failed)
        {
            AndroidRecipeInspectionState::Failed
        } else if self.steps.iter().any(|step| {
            matches!(
                step.status,
                AndroidRecipeStepStatus::CurrentPageNotMatched
                    | AndroidRecipeStepStatus::PageIdentityUnverified
                    | AndroidRecipeStepStatus::TargetNotFound
                    | AndroidRecipeStepStatus::TargetAmbiguous
                    | AndroidRecipeStepStatus::ControlNotSupported
                    | AndroidRecipeStepStatus::ControlDisabled
                    | AndroidRecipeStepStatus::SkippedSafeMode
                    | AndroidRecipeStepStatus::UnsupportedAction
            )
        }) {
            AndroidRecipeInspectionState::Partial
        } else {
            AndroidRecipeInspectionState::Completed
        };
        Ok(())
    }

    pub fn cancel_remaining(&mut self) -> Result<(), String> {
        if !matches!(
            self.state,
            AndroidRecipeInspectionState::Planned | AndroidRecipeInspectionState::Inspecting
        ) {
            return Err("已结束的 Android 配方检查不能取消。".to_owned());
        }
        for step in &mut self.steps {
            if step.status == AndroidRecipeStepStatus::Pending {
                step.status = AndroidRecipeStepStatus::Cancelled;
                step.message = "已取消，未执行该步骤。".to_owned();
            }
        }
        self.state = AndroidRecipeInspectionState::Cancelled;
        Ok(())
    }
}

fn plan_fingerprint(plan: &AndroidActionPlan) -> Result<String, String> {
    let actions = serde_json::to_vec(&plan.actions)
        .map_err(|_| "Android 配方计划无法生成指纹。".to_owned())?;
    let mut digest = Sha256::new();
    digest.update(plan.device_serial.as_bytes());
    digest.update([0]);
    digest.update(plan.recipe_id.as_bytes());
    digest.update([0]);
    if let Some(recipe) = &plan.selection.recipe {
        digest.update(recipe.source_revision.as_bytes());
    }
    digest.update([0]);
    digest.update(format!("{:?}", plan.selection.match_kind).as_bytes());
    digest.update([0]);
    digest.update(format!("{:?}", plan.selection.build_match).as_bytes());
    digest.update([0]);
    digest.update(actions);
    digest.update([u8::from(plan.selection.safe_mode)]);
    digest.update([u8::from(plan.backup_required)]);
    let bytes = digest.finalize();
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn is_valid_device_serial(serial: &str) -> bool {
    !serial.is_empty()
        && serial.len() <= 256
        && serial
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
}

#[cfg(test)]
mod route_tests {
    use super::{validate_read_only_recipe_route, MAX_ANDROID_RECIPE_ROUTE_STEPS};
    use crate::android_recipe::{
        AndroidActionImpact, AndroidRecipeAction, AndroidRecipePageIdentity,
        AndroidRecoveryDataType,
    };

    fn page(title: &str) -> AndroidRecipePageIdentity {
        AndroidRecipePageIdentity {
            owner_package: "com.example.settings".to_owned(),
            owner_component: ".SettingsActivity".to_owned(),
            title: title.to_owned(),
        }
    }

    fn wait(title: &str) -> AndroidRecipeAction {
        AndroidRecipeAction::WaitForPage {
            step_id: format!("wait-{title}"),
            expected_titles: vec![title.to_owned()],
            timeout_seconds: 10,
            page_identity: Some(page(title)),
        }
    }

    #[test]
    fn read_only_route_accepts_fixed_activity_navigation_and_identity_waits() {
        let source = page("Settings");
        let target = page("Privacy");
        let actions = vec![
            AndroidRecipeAction::StartActivity {
                step_id: "open-settings".to_owned(),
                page_identity: source.clone(),
            },
            wait("Settings"),
            AndroidRecipeAction::NavigateToPage {
                step_id: "open-privacy".to_owned(),
                labels: vec!["Privacy".to_owned()],
                source_page_identity: source,
                target_page_identity: target,
            },
            wait("Privacy"),
        ];

        assert_eq!(validate_read_only_recipe_route(&actions), Ok(()));
    }

    #[test]
    fn read_only_route_rejects_device_mutations_and_unbound_waits() {
        let impact = AndroidActionImpact {
            target: "测试".to_owned(),
            explanation: "测试说明".to_owned(),
            confirmation_text: "确认测试".to_owned(),
            recovery_data_type: AndroidRecoveryDataType::QuickAppServiceSetting,
        };
        let mutation = AndroidRecipeAction::SetQuickAppService {
            step_id: "change-service".to_owned(),
            setting_key: "switch_quick_app_service".to_owned(),
            desired_enabled: false,
            impact,
        };
        assert!(validate_read_only_recipe_route(&[wait("Settings"), mutation]).is_err());

        let unbound_wait = AndroidRecipeAction::WaitForPage {
            step_id: "wait-unbound".to_owned(),
            expected_titles: vec!["Settings".to_owned()],
            timeout_seconds: 10,
            page_identity: None,
        };
        assert!(validate_read_only_recipe_route(&[unbound_wait]).is_err());
    }

    #[test]
    fn read_only_route_rejects_page_transitions_not_bound_to_the_previous_step() {
        let actions = vec![
            AndroidRecipeAction::StartActivity {
                step_id: "open-settings".to_owned(),
                page_identity: page("Settings"),
            },
            AndroidRecipeAction::NavigateToPage {
                step_id: "open-privacy".to_owned(),
                labels: vec!["Privacy".to_owned()],
                source_page_identity: page("Other page"),
                target_page_identity: page("Privacy"),
            },
        ];

        assert!(validate_read_only_recipe_route(&actions).is_err());
    }

    #[test]
    fn read_only_route_enforces_a_small_action_limit() {
        let actions = (0..=MAX_ANDROID_RECIPE_ROUTE_STEPS)
            .map(|index| wait(&format!("Settings {index}")))
            .collect::<Vec<_>>();

        assert!(validate_read_only_recipe_route(&actions).is_err());
    }
}
