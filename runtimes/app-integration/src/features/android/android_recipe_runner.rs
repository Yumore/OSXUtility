use app_core::android_backup::{
    android_device_identity_digest, android_ui_toggle_backup_ids, AndroidBackupEntry,
};
use app_core::android_page_identity::{AndroidPageIdentityExpectation, AndroidPageIdentityOutcome};
use app_core::android_recipe::{
    AndroidActionPlan, AndroidBuildMatch, AndroidRecipeAction, AndroidRecipeCatalog,
    AndroidRecipeMatchKind, AndroidRecipePageIdentity,
};
use app_core::android_recipe_runner::{
    validate_read_only_recipe_route, AndroidRecipeActivityStartResult, AndroidRecipeCoverageReport,
    AndroidRecipeInspectionReport, AndroidRecipeNavigationResult, AndroidRecipeRouteOutcome,
    AndroidRecipeRouteResult, AndroidRecipeRouteStepResult, AndroidRecipeRouteStepStatus,
    AndroidRecipeStepStatus, AndroidRecipeToggleResult, MAX_ANDROID_RECIPE_ROUTE_STEPS,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

use crate::android_adb::AndroidAdbCommandOutput;
use crate::android_device_session::AndroidDeviceSession;
use crate::android_ui_hierarchy::{AndroidUiHierarchy, AndroidUiNode};
use std::collections::{BTreeMap, HashSet};
use std::thread;
use std::time::{Duration, Instant};

const NAVIGATION_TIMEOUT: Duration = Duration::from_secs(15);
const READ_ONLY_ROUTE_TIMEOUT: Duration = Duration::from_secs(120);
const READ_ONLY_ROUTE_ACTION_TIMEOUT: Duration = Duration::from_secs(15);
const NAVIGATION_IDENTITY_RETRIES: usize = 3;
const NAVIGATION_RETRY_DELAY: Duration = Duration::from_millis(200);
const WAIT_FOR_PAGE_POLL_INTERVAL: Duration = Duration::from_millis(250);
const WAIT_FOR_PAGE_STABLE_MATCHES: u8 = 2;
const UI_TOGGLE_VERIFY_ATTEMPTS: usize = 8;
const UI_TOGGLE_VERIFY_INTERVAL: Duration = Duration::from_millis(250);
const UI_TOGGLE_TIMEOUT: Duration = Duration::from_secs(45);
const UI_TOGGLE_RECOVERY_TIMEOUT: Duration = Duration::from_secs(15);

enum WaitForPageResult {
    Found,
    TimedOut(AndroidPageIdentityOutcome),
    Ambiguous,
    IdentityUnverified,
    Cancelled,
}

#[allow(clippy::too_many_arguments)]
fn apply_single_toggle_locked(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
    backups: &super::AndroidBackupProvider,
    recipe_id: &str,
    step_id: &str,
    page_labels: &[String],
    page_identity: &AndroidRecipePageIdentity,
    page_expectation: &AndroidPageIdentityExpectation,
    target_text: &str,
    desired_enabled: bool,
    protected_terms: &[String],
    deadline: Instant,
) -> Result<AndroidRecipeToggleResult, AppError> {
    let page_check = super::android_page_identity::inspect_page_locked_with_deadline(
        session,
        page_expectation,
        cancellation,
        deadline,
    )?;
    require_toggle_page(&page_check, page_labels)?;
    let target = resolve_toggle_target(&page_check.hierarchy, target_text)
        .map_err(toggle_resolution_error)?;
    let (status, observed, message) = inspect_toggle(target, desired_enabled);
    let before_enabled = match (status, observed) {
        (AndroidRecipeStepStatus::AlreadyAtDesiredState, Some(state)) => {
            return Ok(AndroidRecipeToggleResult {
                recipe_id: recipe_id.to_owned(),
                step_id: step_id.to_owned(),
                before_enabled: state,
                enabled: state,
                backup_id: None,
            });
        }
        (AndroidRecipeStepStatus::ChangeWouldBeRequired, Some(state)) => state,
        _ => return Err(AppError::new(message).at_stage("预检 Android UI 开关")),
    };
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 开关操作已取消；未修改。"));
    }

    let (page_id, target_id) = toggle_backup_ids(page_identity, target, target_text);
    let protected_before =
        capture_protected_toggle_states(&page_check.hierarchy, page_identity, protected_terms)?;
    if protected_before.contains_key(&target_id) {
        return Err(AppError::new(
            "目标开关与来源保留项绑定到同一控件；未修改。",
        ));
    }
    let mut backup_entries = vec![AndroidBackupEntry::UiToggle {
        page_id: page_id.clone(),
        target_id: target_id.clone(),
        enabled: before_enabled,
    }];
    backup_entries.extend(protected_before.iter().map(|(protected_id, enabled)| {
        AndroidBackupEntry::UiToggle {
            page_id: page_id.clone(),
            target_id: protected_id.clone(),
            enabled: *enabled,
        }
    }));
    let backup = backups.create_locked(session, backup_entries.clone())?;
    let expected_device_digest = android_device_identity_digest(session.serial())
        .map_err(|message| backup_context(AppError::new(message), &backup.backup_id))?;
    if backup.device_identity_digest != expected_device_digest
        || backup_entries
            .iter()
            .any(|entry| !backup.entries.contains(entry))
    {
        return Err(AppError::new(format!(
            "执行前 UI 开关备份无法完整复核；未点击。备份 {} 已保留。",
            backup.backup_id
        )));
    }
    if Instant::now() >= deadline {
        return Err(AppError::new(format!(
            "Android UI 开关预检达到时限；未点击。执行前备份 {} 已保留。",
            backup.backup_id
        )));
    }

    // Re-read page, target, and protected controls after the durable backup and immediately
    // before the one click. A changed page or switch state requires a fresh preview.
    let pre_tap = super::android_page_identity::inspect_page_locked_with_deadline(
        session,
        page_expectation,
        cancellation,
        deadline,
    )
    .map_err(|error| backup_context(error, &backup.backup_id))?;
    require_toggle_page(&pre_tap, page_labels)
        .map_err(|error| backup_context(error, &backup.backup_id))?;
    let current_target = resolve_toggle_target(&pre_tap.hierarchy, target_text)
        .map_err(toggle_resolution_error)
        .map_err(|error| backup_context(error, &backup.backup_id))?;
    let current_ids = toggle_backup_ids(page_identity, current_target, target_text);
    if current_ids.1 != target_id
        || !current_target.checked_known
        || current_target.checked != before_enabled
    {
        return Err(AppError::new(format!(
            "Android UI 开关在点击前发生变化；未点击。执行前备份 {} 已保留。",
            backup.backup_id
        )));
    }
    if capture_protected_toggle_states(&pre_tap.hierarchy, page_identity, protected_terms)
        .map_err(|error| backup_context(error, &backup.backup_id))?
        != protected_before
    {
        return Err(AppError::new(format!(
            "Android 来源保留项在点击前发生变化；未点击。执行前备份 {} 已保留。",
            backup.backup_id
        )));
    }
    if cancellation.is_cancelled() {
        return Err(AppError::new(format!(
            "Android 开关操作已取消；未点击。执行前备份 {} 已保留。",
            backup.backup_id
        )));
    }

    let (x, y) = current_target.bounds.center();
    let click_result = session
        .run_shell_locked_until(&["input", "tap", &x.to_string(), &y.to_string()], deadline)
        .and_then(|output| ensure_toggle_command_succeeded(&output, "点击 Android UI 开关"));
    let verify_result = wait_for_toggle_state(
        session,
        cancellation,
        page_labels,
        page_identity,
        page_expectation,
        target_text,
        &target_id,
        desired_enabled,
        protected_terms,
        &protected_before,
        deadline,
    );
    if click_result.is_ok() && verify_result.is_ok() {
        return Ok(AndroidRecipeToggleResult {
            recipe_id: recipe_id.to_owned(),
            step_id: step_id.to_owned(),
            before_enabled,
            enabled: desired_enabled,
            backup_id: Some(backup.backup_id),
        });
    }

    let rollback = compensate_ui_toggle(
        session,
        page_labels,
        page_identity,
        page_expectation,
        target_text,
        &target_id,
        before_enabled,
        protected_terms,
        &protected_before,
        Instant::now() + UI_TOGGLE_RECOVERY_TIMEOUT,
    );
    let reason = if click_result.is_err() {
        "点击结果未确认"
    } else if verify_result.is_err() {
        "写后复读未通过"
    } else {
        "操作结果未确认"
    };
    Err(AppError::new(if rollback {
        format!(
            "{reason}；回滚核验确认执行前状态。执行前备份 {} 已保留。",
            backup.backup_id
        )
    } else {
        format!(
            "{reason}，且自动回滚无法确认；执行前备份 {} 已保留，请在手机上检查该页面。",
            backup.backup_id
        )
    }))
}

fn require_toggle_page(
    page_check: &super::android_page_identity::AndroidPageIdentityCheck,
    page_labels: &[String],
) -> Result<(), AppError> {
    if page_check.observation.outcome != AndroidPageIdentityOutcome::Matched {
        return Err(AppError::new(
            "窗口归属与固定页面标题未同时匹配；未读取或修改开关。",
        ));
    }
    if page_labels
        .iter()
        .any(|label| exact_visible_nodes(&page_check.hierarchy, label).len() != 1)
    {
        return Err(AppError::new(
            "固定来源页面标签未能全部唯一匹配；未修改开关。",
        ));
    }
    Ok(())
}

fn toggle_resolution_error(status: AndroidRecipeStepStatus) -> AppError {
    let message = match status {
        AndroidRecipeStepStatus::TargetNotFound => "固定来源目标开关未找到；未修改。",
        AndroidRecipeStepStatus::TargetAmbiguous => "固定来源目标开关存在歧义；未修改。",
        AndroidRecipeStepStatus::ControlDisabled => "固定来源目标开关不可操作；未修改。",
        _ => "固定来源目标没有绑定到可验证的开关控件；未修改。",
    };
    AppError::new(message)
}

fn backup_context(error: AppError, backup_id: &str) -> AppError {
    AppError::new(format!("{} 执行前备份 {backup_id} 已保留。", error))
}

fn ensure_toggle_command_succeeded(
    output: &AndroidAdbCommandOutput,
    stage: &str,
) -> Result<(), AppError> {
    if output.cancelled {
        return Err(AppError::new("Android UI 开关操作已取消。").at_stage(stage));
    }
    if output.timed_out {
        return Err(
            AppError::new("Android UI 开关操作超时。结果需要复核。".to_owned()).at_stage(stage),
        );
    }
    if output.exit_code != Some(0) {
        return Err(
            AppError::new("Android UI 开关操作失败。结果需要复核。".to_owned()).at_stage(stage),
        );
    }
    Ok(())
}

fn toggle_backup_ids(
    page_identity: &AndroidRecipePageIdentity,
    node: &AndroidUiNode,
    label: &str,
) -> (String, String) {
    android_ui_toggle_backup_ids(
        &page_identity.owner_package,
        &page_identity.owner_component,
        &page_identity.title,
        &node.package_name,
        &node.resource_id,
        &node.class_name,
        label,
    )
}

fn capture_protected_toggle_states(
    hierarchy: &AndroidUiHierarchy,
    page_identity: &AndroidRecipePageIdentity,
    protected_terms: &[String],
) -> Result<BTreeMap<String, bool>, AppError> {
    let mut states = BTreeMap::new();
    let mut seen_controls = HashSet::new();
    for term in protected_terms {
        if hierarchy.nodes.iter().any(|node| {
            node.visible
                && node.bounds.within(hierarchy.screen)
                && node.text.trim().is_empty()
                && node.content_description.contains(term)
        }) {
            return Err(AppError::new(
                "来源保留项只出现在无障碍描述中，当前执行器不能稳定绑定其开关；未修改。",
            ));
        }
        let mut matched_term = false;
        for label in hierarchy.nodes.iter().filter_map(|node| {
            (node.visible
                && node.bounds.within(hierarchy.screen)
                && !node.text.trim().is_empty()
                && node.text.trim().contains(term))
            .then(|| node.text.trim().to_owned())
        }) {
            match resolve_toggle_target(hierarchy, &label) {
                Ok(node)
                    if node.checkable
                        && node.checked_known
                        && is_semantic_toggle(&node.class_name) =>
                {
                    matched_term = true;
                    if !seen_controls.insert(node_identity(node)) {
                        continue;
                    }
                    let (_, target_id) = toggle_backup_ids(page_identity, node, &label);
                    if states
                        .insert(target_id, node.checked)
                        .is_some_and(|previous| previous != node.checked)
                    {
                        return Err(AppError::new("来源保留项映射到冲突的开关状态；未修改。"));
                    }
                }
                Ok(_)
                | Err(AndroidRecipeStepStatus::ControlNotSupported)
                | Err(AndroidRecipeStepStatus::TargetNotFound) => {}
                Err(status) => return Err(toggle_resolution_error(status)),
            }
        }
        if !matched_term {
            return Err(AppError::new(
                "来源保留项没有绑定到当前页面可读的标准开关；保护快照不完整，未修改。",
            ));
        }
    }
    Ok(states)
}

#[allow(clippy::too_many_arguments)]
fn wait_for_toggle_state(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
    page_labels: &[String],
    page_identity: &AndroidRecipePageIdentity,
    page_expectation: &AndroidPageIdentityExpectation,
    target_text: &str,
    target_id: &str,
    desired_enabled: bool,
    protected_terms: &[String],
    protected_before: &BTreeMap<String, bool>,
    deadline: Instant,
) -> Result<(), AppError> {
    let mut last_error = None;
    let mut recovery_deadline = None;
    for attempt in 0..UI_TOGGLE_VERIFY_ATTEMPTS {
        let observation = if cancellation.is_cancelled() {
            let deadline = *recovery_deadline
                .get_or_insert_with(|| Instant::now() + UI_TOGGLE_RECOVERY_TIMEOUT);
            super::android_page_identity::inspect_page_locked_for_recovery(
                session,
                page_expectation,
                deadline,
            )
        } else {
            if Instant::now() >= deadline {
                return Err(AppError::new("Android UI 开关写后复读超时。"));
            }
            super::android_page_identity::inspect_page_locked_with_deadline(
                session,
                page_expectation,
                cancellation,
                deadline,
            )
        };
        match observation {
            Ok(page_check) => {
                require_toggle_page(&page_check, page_labels)?;
                let target = resolve_toggle_target(&page_check.hierarchy, target_text)
                    .map_err(toggle_resolution_error)?;
                if toggle_backup_ids(page_identity, target, target_text).1 != target_id
                    || !target.checked_known
                {
                    return Err(AppError::new("写后目标开关身份或状态不可确认。"));
                }
                let protected_after = capture_protected_toggle_states(
                    &page_check.hierarchy,
                    page_identity,
                    protected_terms,
                )?;
                if target.checked == desired_enabled && protected_after == *protected_before {
                    return Ok(());
                }
                last_error = Some(AppError::new(if protected_after != *protected_before {
                    "写后来源保留项状态发生变化。"
                } else {
                    "目标开关尚未达到请求状态。"
                }));
            }
            Err(error) => last_error = Some(error),
        }
        if attempt + 1 < UI_TOGGLE_VERIFY_ATTEMPTS {
            thread::sleep(UI_TOGGLE_VERIFY_INTERVAL);
        }
    }
    Err(last_error.unwrap_or_else(|| AppError::new("Android UI 开关复读未完成。")))
}

#[allow(clippy::too_many_arguments)]
fn compensate_ui_toggle(
    session: &AndroidDeviceSession,
    page_labels: &[String],
    page_identity: &AndroidRecipePageIdentity,
    page_expectation: &AndroidPageIdentityExpectation,
    target_text: &str,
    target_id: &str,
    before_enabled: bool,
    protected_terms: &[String],
    protected_before: &BTreeMap<String, bool>,
    deadline: Instant,
) -> bool {
    let Ok(page_check) = super::android_page_identity::inspect_page_locked_for_recovery(
        session,
        page_expectation,
        deadline,
    ) else {
        return false;
    };
    if require_toggle_page(&page_check, page_labels).is_err() {
        return false;
    }
    let Ok(target) = resolve_toggle_target(&page_check.hierarchy, target_text) else {
        return false;
    };
    if toggle_backup_ids(page_identity, target, target_text).1 != target_id || !target.checked_known
    {
        return false;
    }
    if target.checked == before_enabled {
        return protected_snapshot_matches(
            &page_check.hierarchy,
            page_identity,
            protected_terms,
            protected_before,
        );
    }
    let (x, y) = target.bounds.center();
    let click = session
        .run_shell_locked_for_recovery_until(
            &["input", "tap", &x.to_string(), &y.to_string()],
            deadline,
        )
        .and_then(|output| ensure_toggle_command_succeeded(&output, "回滚 Android UI 开关"));
    if click.is_err() {
        return false;
    }
    for attempt in 0..UI_TOGGLE_VERIFY_ATTEMPTS {
        let Ok(page_check) = super::android_page_identity::inspect_page_locked_for_recovery(
            session,
            page_expectation,
            deadline,
        ) else {
            return false;
        };
        if require_toggle_page(&page_check, page_labels).is_err() {
            return false;
        }
        let Ok(target) = resolve_toggle_target(&page_check.hierarchy, target_text) else {
            return false;
        };
        if toggle_backup_ids(page_identity, target, target_text).1 != target_id
            || !target.checked_known
        {
            return false;
        }
        if target.checked == before_enabled {
            return protected_snapshot_matches(
                &page_check.hierarchy,
                page_identity,
                protected_terms,
                protected_before,
            );
        }
        if attempt + 1 < UI_TOGGLE_VERIFY_ATTEMPTS {
            thread::sleep(UI_TOGGLE_VERIFY_INTERVAL);
        }
    }
    false
}

fn protected_snapshot_matches(
    hierarchy: &AndroidUiHierarchy,
    page_identity: &AndroidRecipePageIdentity,
    protected_terms: &[String],
    expected: &BTreeMap<String, bool>,
) -> bool {
    capture_protected_toggle_states(hierarchy, page_identity, protected_terms)
        .is_ok_and(|observed| observed == *expected)
}

/// Constrained consumer for closed Android recipe actions.
///
/// Preview remains read-only. Mutating entry points currently accept only a catalog-validated
/// same-app navigation or one backed-up, source-validated single-action UI toggle transaction;
/// other mutating action types and multi-action execution remain unavailable.
#[derive(Clone)]
pub struct AndroidRecipeRunner {
    session: AndroidDeviceSession,
    cancellation: CancellationToken,
}

impl AndroidRecipeRunner {
    /// Returns static source-step coverage without reading the device session or attempting any
    /// navigation or setting change. Coverage itself never authorizes or executes an action.
    pub fn preview_source_semantics(
        catalog: &AndroidRecipeCatalog,
        recipe_id: &str,
    ) -> Result<AndroidRecipeCoverageReport, AppError> {
        AndroidRecipeCoverageReport::from_catalog(catalog, recipe_id)
            .map_err(|message| AppError::new(message).at_stage("预览 Android 配方来源语义"))
    }

    /// `cancellation` must be the same shared token passed to `AndroidDeviceSession::new` so a
    /// cancellation request also interrupts an in-flight ADB hierarchy read.
    pub fn new(session: AndroidDeviceSession, cancellation: CancellationToken) -> Self {
        Self {
            session,
            cancellation,
        }
    }

    pub fn cancel(&self) {
        self.cancellation.cancel();
    }

    /// Inspects closed actions using read-only page observations. `WaitForPage` polls for a bounded
    /// interval; page navigation is not executed, so other off-screen actions remain unverified.
    pub fn preview(
        &self,
        plan: &AndroidActionPlan,
    ) -> Result<AndroidRecipeInspectionReport, AppError> {
        if plan.device_serial != self.session.serial() {
            return Err(AppError::new(
                "Android 配方计划与当前设备不匹配；未检查或执行动作。",
            ));
        }
        let mut report = AndroidRecipeInspectionReport::new(plan)
            .map_err(|message| AppError::new(message).at_stage("准备 Android 配方只读预览"))?;
        report
            .begin()
            .map_err(|message| AppError::new(message).at_stage("启动 Android 配方只读预览"))?;
        if self.cancellation.is_cancelled() {
            report.cancel_remaining().map_err(AppError::new)?;
            return Ok(report);
        }
        let plan_has_start_activity = plan
            .actions
            .iter()
            .any(|action| matches!(action, AndroidRecipeAction::StartActivity { .. }));
        if plan_has_start_activity {
            for (index, action) in plan.actions.iter().enumerate() {
                if self.cancellation.is_cancelled() {
                    report.cancel_remaining().map_err(AppError::new)?;
                    return Ok(report);
                }
                let (status, message) =
                    if matches!(action, AndroidRecipeAction::StartActivity { .. }) {
                        if plan.selection.safe_mode {
                            (
                                AndroidRecipeStepStatus::SkippedSafeMode,
                                "机型/系统匹配处于安全模式；跳过 Activity 启动。",
                            )
                        } else {
                            (
                            AndroidRecipeStepStatus::ActivityStartWouldRun,
                            "固定 Activity 目标已通过来源校验；预览阶段没有启动或访问设备页面。",
                        )
                        }
                    } else {
                        (
                            AndroidRecipeStepStatus::UnsupportedAction,
                            "预览不会启动配方中的 Activity；该计划的其他步骤未做设备检查。",
                        )
                    };
                report
                    .record_step(index, status, None, message.to_owned())
                    .map_err(|message| {
                        AppError::new(message).at_stage("记录 Android Activity 计划预览")
                    })?;
            }
            report.finish().map_err(|message| {
                AppError::new(message).at_stage("完成 Android Activity 计划预览")
            })?;
            return Ok(report);
        }
        let mut hierarchy = None;

        for (index, action) in plan.actions.iter().enumerate() {
            if self.cancellation.is_cancelled() {
                report.cancel_remaining().map_err(AppError::new)?;
                return Ok(report);
            }
            if let AndroidRecipeAction::WaitForPage {
                expected_titles,
                timeout_seconds,
                page_identity,
                ..
            } = action
            {
                let result = match page_identity {
                    Some(identity)
                        if expected_titles.len() == 1 && expected_titles[0] == identity.title =>
                    {
                        self.wait_for_page(identity, *timeout_seconds)?
                    }
                    _ => WaitForPageResult::IdentityUnverified,
                };
                let (status, message) = match result {
                    WaitForPageResult::Found => (
                        AndroidRecipeStepStatus::PageFound,
                        "固定页面归属与唯一标题连续匹配；等待完成。".to_owned(),
                    ),
                    WaitForPageResult::Ambiguous => (
                        AndroidRecipeStepStatus::TargetAmbiguous,
                        "固定页面标题出现多个可见匹配；等待失败。".to_owned(),
                    ),
                    WaitForPageResult::TimedOut(AndroidPageIdentityOutcome::PageTitleAmbiguous) => {
                        (
                            AndroidRecipeStepStatus::TargetAmbiguous,
                            "等待超时前页面标题存在多个可见匹配；未判定成功。".to_owned(),
                        )
                    }
                    WaitForPageResult::IdentityUnverified => (
                        AndroidRecipeStepStatus::PageIdentityUnverified,
                        "等待动作缺少与预期标题一致的固定页面身份；未判定成功。".to_owned(),
                    ),
                    WaitForPageResult::TimedOut(AndroidPageIdentityOutcome::WindowOwnerUnknown)
                    | WaitForPageResult::TimedOut(AndroidPageIdentityOutcome::WindowOwnerChanged)
                    | WaitForPageResult::TimedOut(AndroidPageIdentityOutcome::Matched) => (
                        AndroidRecipeStepStatus::PageIdentityUnverified,
                        "等待结束前未能连续确认窗口归属与页面身份；未判定成功。".to_owned(),
                    ),
                    WaitForPageResult::TimedOut(
                        AndroidPageIdentityOutcome::WindowOwnerMismatch
                        | AndroidPageIdentityOutcome::PageTitleNotFound,
                    ) => (
                        AndroidRecipeStepStatus::CurrentPageNotMatched,
                        "等待结束时当前页面与固定页面身份不匹配。".to_owned(),
                    ),
                    WaitForPageResult::Cancelled => {
                        report.cancel_remaining().map_err(AppError::new)?;
                        return Ok(report);
                    }
                };
                report
                    .record_step(index, status, None, message)
                    .map_err(|message| AppError::new(message).at_stage("记录 Android 页面等待"))?;
                // A later action must inspect a fresh hierarchy after the wait completes.
                hierarchy = None;
                continue;
            }
            if hierarchy.is_none() {
                match self.session.read_hierarchy() {
                    Ok(current) => hierarchy = Some(current),
                    Err(_error) if self.cancellation.is_cancelled() => {
                        report.cancel_remaining().map_err(AppError::new)?;
                        return Ok(report);
                    }
                    Err(error) => return Err(error.at_stage("读取 Android 配方预览页面")),
                }
            }
            let mut action_hierarchy = None;
            let mut page_identity_verified = false;
            if !plan.selection.safe_mode {
                if let AndroidRecipeAction::SetUiToggle {
                    page_identity: Some(identity),
                    ..
                } = action
                {
                    let expectation = identity
                        .expectation()
                        .map_err(|message| AppError::new(message).at_stage("核对配方页面身份"))?;
                    let page_check = match self.session.with_exclusive(|session| {
                        super::android_page_identity::inspect_page_locked(
                            session,
                            &expectation,
                            &self.cancellation,
                        )
                    }) {
                        Ok(check) => check,
                        Err(_error) if self.cancellation.is_cancelled() => {
                            report.cancel_remaining().map_err(AppError::new)?;
                            return Ok(report);
                        }
                        Err(error) => {
                            return Err(error.at_stage("核对 Android 配方页面身份"));
                        }
                    };
                    if page_check.observation.outcome != AndroidPageIdentityOutcome::Matched {
                        let status = match page_check.observation.outcome {
                            AndroidPageIdentityOutcome::WindowOwnerUnknown => {
                                AndroidRecipeStepStatus::PageIdentityUnverified
                            }
                            _ => AndroidRecipeStepStatus::CurrentPageNotMatched,
                        };
                        report
                            .record_step(
                                index,
                                status,
                                None,
                                "窗口归属与精确页面标题未同时匹配；未读取或变更开关。".to_owned(),
                            )
                            .map_err(|message| {
                                AppError::new(message).at_stage("记录 Android 配方页面身份")
                            })?;
                        continue;
                    }
                    page_identity_verified = true;
                    action_hierarchy = Some(page_check.hierarchy);
                }
            }
            let action_hierarchy = action_hierarchy
                .as_ref()
                .or(hierarchy.as_ref())
                .ok_or_else(|| AppError::new("Android 配方预览页面尚未读取。"))?;
            let (status, observed_enabled, message) = inspect_action(
                action,
                plan.selection.safe_mode,
                action_hierarchy,
                page_identity_verified,
            );
            report
                .record_step(index, status, observed_enabled, message)
                .map_err(|message| AppError::new(message).at_stage("记录 Android 配方预览"))?;
        }
        report
            .finish()
            .map_err(|message| AppError::new(message).at_stage("完成 Android 配方只读预览"))?;
        Ok(report)
    }

    fn wait_for_page(
        &self,
        identity: &AndroidRecipePageIdentity,
        timeout_seconds: u8,
    ) -> Result<WaitForPageResult, AppError> {
        if !(1..=120).contains(&timeout_seconds) {
            return Ok(WaitForPageResult::IdentityUnverified);
        }
        let expectation = identity
            .expectation()
            .map_err(|message| AppError::new(message).at_stage("校验 Android 等待页面身份"))?;
        let deadline = Instant::now() + Duration::from_secs(u64::from(timeout_seconds));
        let result = self.session.with_exclusive_until(deadline, |session| {
            let mut stable_matches = 0u8;
            let mut last_outcome = AndroidPageIdentityOutcome::PageTitleNotFound;
            loop {
                if self.cancellation.is_cancelled() {
                    return Ok(WaitForPageResult::Cancelled);
                }
                if Instant::now() >= deadline {
                    return Ok(WaitForPageResult::TimedOut(last_outcome));
                }
                let check = super::android_page_identity::inspect_page_locked_with_deadline(
                    session,
                    &expectation,
                    &self.cancellation,
                    deadline,
                )?;
                last_outcome = check.observation.outcome;
                match last_outcome {
                    AndroidPageIdentityOutcome::Matched => {
                        stable_matches = stable_matches.saturating_add(1);
                        if stable_matches >= WAIT_FOR_PAGE_STABLE_MATCHES {
                            return Ok(WaitForPageResult::Found);
                        }
                    }
                    AndroidPageIdentityOutcome::PageTitleAmbiguous => {
                        return Ok(WaitForPageResult::Ambiguous);
                    }
                    _ => stable_matches = 0,
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Ok(WaitForPageResult::TimedOut(last_outcome));
                }
                thread::sleep(WAIT_FOR_PAGE_POLL_INTERVAL.min(remaining));
            }
        });
        match result {
            Ok(result) => Ok(result),
            Err(_error) if self.cancellation.is_cancelled() => Ok(WaitForPageResult::Cancelled),
            Err(_error) if Instant::now() >= deadline => Ok(WaitForPageResult::TimedOut(
                AndroidPageIdentityOutcome::WindowOwnerUnknown,
            )),
            Err(error) => Err(error.at_stage("等待 Android 固定页面身份")),
        }
    }

    /// Executes one validated, same-app `NavigateToPage` action. It never accepts a free label or
    /// executes another action type; the destination and source identities come from the plan.
    pub fn navigate_to_page(
        &self,
        plan: &AndroidActionPlan,
    ) -> Result<AndroidRecipeNavigationResult, AppError> {
        if plan.device_serial != self.session.serial() {
            return Err(AppError::new(
                "Android 配方计划与当前显式绑定设备不匹配；未导航。",
            ));
        }
        AndroidRecipeInspectionReport::new(plan)
            .map_err(|message| AppError::new(message).at_stage("校验 Android 导航计划"))?;
        if plan.actions.len() != 1 || plan.selection.safe_mode {
            return Err(AppError::new(
                "Android 导航仅支持非安全模式下的单个已审核动作；未导航。",
            ));
        }
        if plan.selection.match_kind != AndroidRecipeMatchKind::ExactModel
            || plan.selection.build_match != AndroidBuildMatch::Matched
            || plan.backup_required
            || plan.requires_confirmation()
        {
            return Err(AppError::new(
                "Android 导航计划未通过精确机型、版本或只读安全边界校验；未导航。",
            ));
        }
        let AndroidRecipeAction::NavigateToPage {
            step_id,
            labels,
            source_page_identity,
            target_page_identity,
        } = &plan.actions[0]
        else {
            return Err(AppError::new(
                "当前执行入口只接受一个 NavigateToPage 动作；未执行其他动作。",
            ));
        };
        if labels.len() != 1
            || source_page_identity.owner_package != target_page_identity.owner_package
            || source_page_identity == target_page_identity
        {
            return Err(AppError::new(
                "Android 导航动作不是有效的单跳同应用动作；未导航。",
            ));
        }
        let source_expectation = source_page_identity
            .expectation()
            .map_err(|message| AppError::new(message).at_stage("校验 Android 源页面身份"))?;
        let target_expectation = target_page_identity
            .expectation()
            .map_err(|message| AppError::new(message).at_stage("校验 Android 目标页面身份"))?;
        let deadline = Instant::now() + NAVIGATION_TIMEOUT;
        self.session.with_exclusive_until(deadline, |session| {
            let mut action_attempted = false;
            execute_single_page_navigation(
                session,
                &self.cancellation,
                &plan.recipe_id,
                step_id,
                &labels[0],
                source_page_identity,
                &source_expectation,
                &target_expectation,
                &mut action_attempted,
                deadline,
            )
        })
    }

    /// Starts exactly one source-validated package Activity and verifies its fixed owner and
    /// exact page title twice while holding the device lock. No arbitrary shell or UI text is
    /// accepted, and raw ADB output is never returned or persisted.
    pub fn start_fixed_activity(
        &self,
        plan: &AndroidActionPlan,
    ) -> Result<AndroidRecipeActivityStartResult, AppError> {
        if plan.device_serial != self.session.serial() {
            return Err(AppError::new(
                "Android 配方计划与当前显式绑定设备不匹配；未启动 Activity。",
            ));
        }
        AndroidRecipeInspectionReport::new(plan)
            .map_err(|message| AppError::new(message).at_stage("校验 Android Activity 计划"))?;
        if plan.actions.len() != 1 || plan.selection.safe_mode {
            return Err(AppError::new(
                "Android Activity 启动仅支持非安全模式下的单个已审核动作；未启动。",
            ));
        }
        if plan.selection.match_kind != AndroidRecipeMatchKind::ExactModel
            || plan.selection.build_match != AndroidBuildMatch::Matched
            || plan.backup_required
            || plan.requires_confirmation()
        {
            return Err(AppError::new(
                "Android Activity 计划未通过精确机型、版本或只读安全边界校验；未启动。",
            ));
        }
        let AndroidRecipeAction::StartActivity {
            step_id,
            page_identity,
        } = &plan.actions[0]
        else {
            return Err(AppError::new(
                "当前执行入口只接受一个 StartActivity 动作；未执行其他动作。",
            ));
        };
        let expectation = page_identity
            .expectation()
            .map_err(|message| AppError::new(message).at_stage("校验 Android Activity 身份"))?;
        let deadline = Instant::now() + NAVIGATION_TIMEOUT;
        self.session.with_exclusive_until(deadline, |session| {
            let mut action_attempted = false;
            let identity_checks = execute_fixed_activity_start_locked(
                session,
                &self.cancellation,
                page_identity,
                &expectation,
                &mut action_attempted,
                deadline,
            )?;
            Ok(AndroidRecipeActivityStartResult {
                recipe_id: plan.recipe_id.clone(),
                step_id: step_id.clone(),
                identity_checks,
            })
        })
    }

    /// Runs a bounded route made only from fixed Activity starts, same-app navigation, and
    /// page-identity waits. The route may change the visible screen but cannot alter settings.
    /// Any route failure stops remaining steps and returns a redacted per-step result.
    pub fn run_read_only_route(
        &self,
        plan: &AndroidActionPlan,
    ) -> Result<AndroidRecipeRouteResult, AppError> {
        if plan.device_serial != self.session.serial() {
            return Err(AppError::new(
                "Android 配方计划与当前显式绑定设备不匹配；未导航。",
            ));
        }
        AndroidRecipeInspectionReport::new(plan)
            .map_err(|message| AppError::new(message).at_stage("校验 Android 路由计划"))?;
        validate_read_only_recipe_route(&plan.actions)
            .map_err(|message| AppError::new(message).at_stage("校验 Android 路由动作"))?;
        if plan.selection.safe_mode
            || plan.selection.match_kind != AndroidRecipeMatchKind::ExactModel
            || plan.selection.build_match != AndroidBuildMatch::Matched
            || plan.backup_required
            || plan.requires_confirmation()
            || plan.actions.len() > MAX_ANDROID_RECIPE_ROUTE_STEPS
        {
            return Err(AppError::new(
                "Android 路由只接受精确机型/系统版本命中且不含写入动作的计划；未导航。",
            ));
        }

        let route_deadline = Instant::now() + READ_ONLY_ROUTE_TIMEOUT;
        self.session
            .with_exclusive_until(route_deadline, |session| {
                let mut report = AndroidRecipeRouteResult {
                    recipe_id: plan.recipe_id.clone(),
                    outcome: AndroidRecipeRouteOutcome::Completed,
                    steps: plan
                        .actions
                        .iter()
                        .enumerate()
                        .map(|(index, action)| AndroidRecipeRouteStepResult {
                            index,
                            step_id: recipe_action_step_id(action).to_owned(),
                            status: AndroidRecipeRouteStepStatus::NotRun,
                            identity_checks: 0,
                        })
                        .collect(),
                };

                for (index, action) in plan.actions.iter().enumerate() {
                    let mut action_attempted = false;
                    let action_budget = match action {
                        AndroidRecipeAction::WaitForPage {
                            timeout_seconds, ..
                        } => Duration::from_secs(u64::from(*timeout_seconds)),
                        _ => READ_ONLY_ROUTE_ACTION_TIMEOUT,
                    };
                    let step_deadline = (Instant::now() + action_budget).min(route_deadline);
                    if self.cancellation.is_cancelled() {
                        report.steps[index].status = AndroidRecipeRouteStepStatus::Cancelled;
                        report.outcome = AndroidRecipeRouteOutcome::Cancelled;
                        return Ok(report);
                    }
                    if Instant::now() >= step_deadline {
                        report.steps[index].status = AndroidRecipeRouteStepStatus::Failed;
                        report.outcome = AndroidRecipeRouteOutcome::TimedOut;
                        return Ok(report);
                    }

                    let execution = match action {
                        AndroidRecipeAction::StartActivity {
                            step_id: _,
                            page_identity,
                        } => {
                            let expectation = page_identity.expectation().map_err(AppError::new)?;
                            execute_fixed_activity_start_locked(
                                session,
                                &self.cancellation,
                                page_identity,
                                &expectation,
                                &mut action_attempted,
                                step_deadline,
                            )
                            .map(|checks| (AndroidRecipeRouteStepStatus::ActivityStarted, checks))
                        }
                        AndroidRecipeAction::NavigateToPage {
                            step_id,
                            labels,
                            source_page_identity,
                            target_page_identity,
                        } => {
                            let source_expectation =
                                source_page_identity.expectation().map_err(AppError::new)?;
                            let target_expectation =
                                target_page_identity.expectation().map_err(AppError::new)?;
                            execute_single_page_navigation(
                                session,
                                &self.cancellation,
                                &plan.recipe_id,
                                step_id,
                                &labels[0],
                                source_page_identity,
                                &source_expectation,
                                &target_expectation,
                                &mut action_attempted,
                                step_deadline,
                            )
                            .map(|result| {
                                (
                                    AndroidRecipeRouteStepStatus::PageNavigated,
                                    result.identity_checks,
                                )
                            })
                        }
                        AndroidRecipeAction::WaitForPage {
                            page_identity: Some(page_identity),
                            ..
                        } => {
                            let expectation = page_identity.expectation().map_err(AppError::new)?;
                            let wait_result = wait_for_page_locked(
                                session,
                                &self.cancellation,
                                &expectation,
                                step_deadline,
                            );
                            match wait_result {
                                Ok((WaitForPageResult::Found, checks)) => {
                                    Ok((AndroidRecipeRouteStepStatus::PageConfirmed, checks))
                                }
                                Ok((WaitForPageResult::Cancelled, _)) => Err(AppError::new(
                                    "Android 路由页面等待已取消；已停止后续步骤。",
                                )),
                                Ok((WaitForPageResult::TimedOut(_), _)) => Err(AppError::new(
                                    "Android 路由页面身份等待超时；已停止后续步骤。",
                                )),
                                Ok((
                                    WaitForPageResult::Ambiguous
                                    | WaitForPageResult::IdentityUnverified,
                                    _,
                                )) => Err(AppError::new(
                                    "Android 路由页面身份不唯一或无法确认；已停止后续步骤。",
                                )),
                                Err(_error) if self.cancellation.is_cancelled() => Err(
                                    AppError::new("Android 路由页面检查已取消；已停止后续步骤。"),
                                ),
                                Err(_error) => {
                                    Err(AppError::new("Android 路由页面检查失败；已停止后续步骤。"))
                                }
                            }
                        }
                        _ => Err(AppError::new(
                            "Android 路由计划在执行期间包含了不支持的动作；已停止。",
                        )),
                    };

                    match execution {
                        Ok((status, identity_checks)) => {
                            report.steps[index].status = status;
                            report.steps[index].identity_checks = identity_checks;
                        }
                        Err(_error) if self.cancellation.is_cancelled() => {
                            report.steps[index].status = if action_attempted {
                                AndroidRecipeRouteStepStatus::OutcomeUnconfirmed
                            } else {
                                AndroidRecipeRouteStepStatus::Cancelled
                            };
                            report.outcome = AndroidRecipeRouteOutcome::Cancelled;
                            return Ok(report);
                        }
                        Err(_error) if Instant::now() >= step_deadline => {
                            report.steps[index].status = if action_attempted {
                                AndroidRecipeRouteStepStatus::OutcomeUnconfirmed
                            } else {
                                AndroidRecipeRouteStepStatus::Failed
                            };
                            report.outcome = AndroidRecipeRouteOutcome::TimedOut;
                            return Ok(report);
                        }
                        Err(_error) => {
                            report.steps[index].status = if action_attempted {
                                AndroidRecipeRouteStepStatus::OutcomeUnconfirmed
                            } else {
                                AndroidRecipeRouteStepStatus::Failed
                            };
                            report.outcome = AndroidRecipeRouteOutcome::Failed;
                            return Ok(report);
                        }
                    }
                }
                Ok(report)
            })
    }

    /// Applies exactly one source-validated UI toggle. The page and protected rows are backed up
    /// before the click; the operation is re-read after the click and compensated if verification
    /// fails while the original page and target can still be uniquely identified.
    pub fn apply_single_ui_toggle(
        &self,
        plan: &AndroidActionPlan,
        confirmation: &str,
        backups: &super::AndroidBackupProvider,
    ) -> Result<AndroidRecipeToggleResult, AppError> {
        if plan.device_serial != self.session.serial() {
            return Err(AppError::new(
                "Android 配方计划与当前显式绑定设备不匹配；未修改开关。",
            ));
        }
        AndroidRecipeInspectionReport::new(plan)
            .map_err(|message| AppError::new(message).at_stage("校验 Android 开关计划"))?;
        if plan.actions.len() != 1
            || plan.selection.safe_mode
            || plan.selection.match_kind != AndroidRecipeMatchKind::ExactModel
            || plan.selection.build_match != AndroidBuildMatch::Matched
            || !plan.backup_required
        {
            return Err(AppError::new(
                "Android 开关写入只接受精确机型/系统版本命中的单动作计划；未修改。",
            ));
        }
        let AndroidRecipeAction::SetUiToggle {
            step_id,
            page,
            page_identity: Some(page_identity),
            target_text,
            intent,
            protected_terms,
            impact,
        } = &plan.actions[0]
        else {
            return Err(AppError::new(
                "当前事务入口只接受一个带固定页面身份的 SetUiToggle 动作；未修改。",
            ));
        };
        if confirmation != impact.confirmation_text {
            return Err(AppError::new("Android 开关操作未获得精确确认；未修改。"));
        }
        if protected_terms
            .iter()
            .any(|term| !term.is_empty() && target_text.contains(term))
        {
            return Err(AppError::new(
                "目标开关命中来源的保留词；按上游 keep 规则跳过，未修改。",
            ));
        }
        let page_expectation = page_identity
            .expectation()
            .map_err(|message| AppError::new(message).at_stage("校验 Android 开关页面身份"))?;
        let deadline = Instant::now() + UI_TOGGLE_TIMEOUT;
        self.session.with_exclusive_until(deadline, |session| {
            apply_single_toggle_locked(
                session,
                &self.cancellation,
                backups,
                &plan.recipe_id,
                step_id,
                page,
                page_identity,
                &page_expectation,
                target_text,
                intent.target_enabled(),
                protected_terms,
                deadline,
            )
        })
    }
}

fn recipe_action_step_id(action: &AndroidRecipeAction) -> &str {
    match action {
        AndroidRecipeAction::StartActivity { step_id, .. }
        | AndroidRecipeAction::NavigateToPage { step_id, .. }
        | AndroidRecipeAction::WaitForPage { step_id, .. }
        | AndroidRecipeAction::SetUiToggle { step_id, .. }
        | AndroidRecipeAction::SetNotificationChannel { step_id, .. }
        | AndroidRecipeAction::SetPackageSuspended { step_id, .. }
        | AndroidRecipeAction::SetQuickAppService { step_id, .. }
        | AndroidRecipeAction::ReturnHome { step_id } => step_id,
    }
}

fn execute_fixed_activity_start_locked(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
    page_identity: &AndroidRecipePageIdentity,
    expectation: &AndroidPageIdentityExpectation,
    action_attempted: &mut bool,
    deadline: Instant,
) -> Result<u8, AppError> {
    ensure_navigation_active(cancellation, deadline)?;
    let component = format!(
        "{}/{}",
        page_identity.owner_package, page_identity.owner_component
    );
    let command = match session.run_shell_locked_until_on_dispatch(
        &["am", "start", "-n", &component],
        deadline,
        || *action_attempted = true,
    ) {
        Ok(command) => command,
        Err(_error) if cancellation.is_cancelled() => {
            return Err(AppError::new(
                "Android Activity 启动命令已取消；目标应用可能已打开，页面身份未确认。",
            ));
        }
        Err(_error) => {
            return Err(AppError::new(
                "Android Activity 启动命令没有得到可确认结果；目标应用可能已打开，页面身份未确认。",
            ));
        }
    };
    if command.cancelled || cancellation.is_cancelled() {
        return Err(AppError::new(
            "Android Activity 启动命令已取消；目标应用可能已打开，页面身份未确认。",
        ));
    }
    if command.timed_out || Instant::now() >= deadline {
        return Err(AppError::new(
            "Android Activity 启动命令超时；目标应用可能已打开，页面身份未确认。",
        ));
    }
    if command.exit_code != Some(0) || command.stdout_truncated || command.stderr_truncated {
        return Err(AppError::new(
            "Android Activity 启动命令未通过退出状态与完整性校验；目标应用可能已打开，未判定成功。",
        ));
    }

    let mut identity_checks = 0u8;
    let mut stable_matches = 0u8;
    loop {
        if cancellation.is_cancelled() {
            return Err(AppError::new(
                "Activity 启动命令已返回成功，但任务已取消；目标应用可能已打开，页面身份未确认。",
            ));
        }
        if Instant::now() >= deadline {
            return Err(AppError::new(
                "Activity 启动命令已返回成功，但页面身份复核超时；目标应用可能已打开，未判定成功。",
            ));
        }
        let check = match super::android_page_identity::inspect_page_locked_with_deadline(
            session,
            expectation,
            cancellation,
            deadline,
        ) {
            Ok(check) => check,
            Err(_error) if cancellation.is_cancelled() => {
                return Err(AppError::new(
                    "Activity 启动命令已返回成功，但任务已取消；目标应用可能已打开，页面身份未确认。",
                ));
            }
            Err(_error) => {
                return Err(AppError::new(
                    "Activity 启动命令已返回成功，但页面身份复核失败；目标应用可能已打开，未判定成功。",
                ));
            }
        };
        identity_checks = identity_checks.saturating_add(1);
        match check.observation.outcome {
            AndroidPageIdentityOutcome::Matched => {
                stable_matches = stable_matches.saturating_add(1);
                if stable_matches >= WAIT_FOR_PAGE_STABLE_MATCHES {
                    return Ok(identity_checks);
                }
            }
            AndroidPageIdentityOutcome::PageTitleAmbiguous => {
                return Err(AppError::new(
                    "Activity 启动后页面标题重复；身份不明确，未判定成功。",
                ));
            }
            AndroidPageIdentityOutcome::WindowOwnerUnknown
            | AndroidPageIdentityOutcome::WindowOwnerChanged
            | AndroidPageIdentityOutcome::WindowOwnerMismatch
            | AndroidPageIdentityOutcome::PageTitleNotFound => stable_matches = 0,
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(AppError::new(
                "Activity 启动命令已返回成功，但未能连续确认固定窗口归属与页面标题；目标应用可能已打开，未判定成功。",
            ));
        }
        thread::sleep(WAIT_FOR_PAGE_POLL_INTERVAL.min(remaining));
    }
}

fn wait_for_page_locked(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
    expectation: &AndroidPageIdentityExpectation,
    deadline: Instant,
) -> Result<(WaitForPageResult, u8), AppError> {
    let mut stable_matches = 0u8;
    let mut identity_checks = 0u8;
    let mut last_outcome = AndroidPageIdentityOutcome::PageTitleNotFound;
    loop {
        if cancellation.is_cancelled() {
            return Ok((WaitForPageResult::Cancelled, identity_checks));
        }
        if Instant::now() >= deadline {
            return Ok((WaitForPageResult::TimedOut(last_outcome), identity_checks));
        }
        let check = super::android_page_identity::inspect_page_locked_with_deadline(
            session,
            expectation,
            cancellation,
            deadline,
        )?;
        identity_checks = identity_checks.saturating_add(1);
        last_outcome = check.observation.outcome;
        match last_outcome {
            AndroidPageIdentityOutcome::Matched => {
                stable_matches = stable_matches.saturating_add(1);
                if stable_matches >= WAIT_FOR_PAGE_STABLE_MATCHES {
                    return Ok((WaitForPageResult::Found, identity_checks));
                }
            }
            AndroidPageIdentityOutcome::PageTitleAmbiguous => {
                return Ok((WaitForPageResult::Ambiguous, identity_checks));
            }
            _ => stable_matches = 0,
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok((WaitForPageResult::TimedOut(last_outcome), identity_checks));
        }
        thread::sleep(WAIT_FOR_PAGE_POLL_INTERVAL.min(remaining));
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_single_page_navigation(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
    recipe_id: &str,
    step_id: &str,
    label: &str,
    source_identity: &AndroidRecipePageIdentity,
    source_expectation: &AndroidPageIdentityExpectation,
    target_expectation: &AndroidPageIdentityExpectation,
    action_attempted: &mut bool,
    deadline: Instant,
) -> Result<AndroidRecipeNavigationResult, AppError> {
    ensure_navigation_active(cancellation, deadline)?;
    let mut identity_checks = 0u8;
    let source = super::android_page_identity::inspect_page_locked_with_deadline(
        session,
        source_expectation,
        cancellation,
        deadline,
    )?;
    identity_checks = identity_checks.saturating_add(1);
    require_identity_match(&source, "源页面", AndroidPageIdentityOutcome::Matched)?;
    let initial_target = resolve_navigation_target(
        &source.hierarchy,
        label,
        source_identity.owner_package.as_str(),
    )?;

    // Re-read identity and target immediately before the one generated tap to close the gap
    // between selection and execution. Any page or control movement aborts without retrying.
    ensure_navigation_active(cancellation, deadline)?;
    let source_before_tap = super::android_page_identity::inspect_page_locked_with_deadline(
        session,
        source_expectation,
        cancellation,
        deadline,
    )?;
    identity_checks = identity_checks.saturating_add(1);
    require_identity_match(
        &source_before_tap,
        "点击前源页面",
        AndroidPageIdentityOutcome::Matched,
    )?;
    let current_target = resolve_navigation_target(
        &source_before_tap.hierarchy,
        label,
        source_identity.owner_package.as_str(),
    )?;
    if initial_target != current_target {
        return Err(AppError::new("Android 导航目标在点击前发生变化；未点击。"));
    }
    ensure_navigation_active(cancellation, deadline)?;
    let (x, y) = current_target.tap_point;
    let x = x.to_string();
    let y = y.to_string();
    let tap =
        session.run_shell_locked_until_on_dispatch(&["input", "tap", &x, &y], deadline, || {
            *action_attempted = true
        })?;
    if tap.cancelled || cancellation.is_cancelled() {
        return Err(AppError::new("Android 导航已取消；未执行后续检查。"));
    }
    if tap.timed_out {
        return Err(AppError::new("Android 导航点击超时；已停止。"));
    }
    if tap.exit_code != Some(0) {
        return Err(AppError::new("Android 导航点击失败；已停止。"));
    }

    for attempt in 0..NAVIGATION_IDENTITY_RETRIES {
        ensure_navigation_active(cancellation, deadline)?;
        let target = super::android_page_identity::inspect_page_locked_with_deadline(
            session,
            target_expectation,
            cancellation,
            deadline,
        )?;
        identity_checks = identity_checks.saturating_add(1);
        match target.observation.outcome {
            AndroidPageIdentityOutcome::Matched => {
                return Ok(AndroidRecipeNavigationResult {
                    recipe_id: recipe_id.to_owned(),
                    step_id: step_id.to_owned(),
                    identity_checks,
                });
            }
            AndroidPageIdentityOutcome::PageTitleNotFound
            | AndroidPageIdentityOutcome::WindowOwnerMismatch => {
                let source_after_tap =
                    super::android_page_identity::inspect_page_locked_with_deadline(
                        session,
                        source_expectation,
                        cancellation,
                        deadline,
                    )?;
                identity_checks = identity_checks.saturating_add(1);
                if source_after_tap.observation.outcome != AndroidPageIdentityOutcome::Matched {
                    return Err(AppError::new(
                        "Android 页面跳转后既未匹配目标页，也不再匹配源页；已停止。",
                    ));
                }
                if attempt + 1 < NAVIGATION_IDENTITY_RETRIES {
                    ensure_navigation_active(cancellation, deadline)?;
                    thread::sleep(
                        NAVIGATION_RETRY_DELAY
                            .min(deadline.saturating_duration_since(Instant::now())),
                    );
                }
            }
            _ => {
                return Err(AppError::new(
                    "Android 导航后的目标页面身份存在歧义、归属变化或无法确认；已停止。",
                ));
            }
        }
    }
    Err(AppError::new(
        "Android 导航未能在有限复核次数内确认目标页面；已停止。",
    ))
}

fn ensure_navigation_active(
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 导航已取消；已停止后续动作。"));
    }
    if deadline.saturating_duration_since(Instant::now()).is_zero() {
        return Err(AppError::new("Android 导航总时限已到；已停止后续动作。"));
    }
    Ok(())
}

fn require_identity_match(
    check: &super::android_page_identity::AndroidPageIdentityCheck,
    phase: &str,
    expected: AndroidPageIdentityOutcome,
) -> Result<(), AppError> {
    if check.observation.outcome == expected {
        Ok(())
    } else {
        Err(AppError::new(format!(
            "Android {phase}身份不匹配或不确定；未执行后续动作。"
        )))
    }
}

#[derive(Clone, Eq, PartialEq)]
struct ResolvedNavigationTarget {
    tap_point: (i32, i32),
    label_node: AndroidUiNode,
    clickable_node: AndroidUiNode,
}

fn resolve_navigation_target(
    hierarchy: &AndroidUiHierarchy,
    label: &str,
    owner_package: &str,
) -> Result<ResolvedNavigationTarget, AppError> {
    let mut matches = hierarchy.nodes.iter().enumerate().filter(|(_, node)| {
        node.visible && node.bounds.within(hierarchy.screen) && node.text.trim() == label
    });
    let Some((label_index, label_node)) = matches.next() else {
        return Err(AppError::new("Android 导航目标标签未找到；未点击。"));
    };
    if matches.next().is_some() {
        return Err(AppError::new("Android 导航目标标签不唯一；未点击。"));
    }
    if label_node.package_name != owner_package
        || !label_node.enabled
        || label_node.checkable
        || is_mutable_control_class(&label_node.class_name)
    {
        return Err(AppError::new(
            "Android 导航目标不属于固定应用或是可变控件；未点击。",
        ));
    }

    let mut current_index = Some(label_index);
    let mut child_index = label_index;
    let mut clickable_index = None;
    for _ in 0..64 {
        let Some(index) = current_index else {
            break;
        };
        let node = hierarchy
            .nodes
            .get(index)
            .ok_or_else(|| AppError::new("Android 导航节点层级无效；未点击。"))?;
        if node.package_name != owner_package
            || !node.visible
            || !node.enabled
            || !node.bounds.within(hierarchy.screen)
            || node.checkable
            || is_mutable_control_class(&node.class_name)
            || (index != label_index
                && !bounds_contained(node.bounds, hierarchy.nodes[child_index].bounds))
        {
            return Err(AppError::new(
                "Android 导航目标祖先不是稳定的同应用容器；未点击。",
            ));
        }
        if node.clickable {
            if clickable_index.replace(index).is_some() {
                return Err(AppError::new(
                    "Android 导航目标存在多个可点击祖先；未点击。",
                ));
            }
        }
        child_index = index;
        current_index = node.parent_index;
    }
    if current_index.is_some() {
        return Err(AppError::new("Android 导航目标层级过深或循环；未点击。"));
    }
    let clickable_index = clickable_index
        .ok_or_else(|| AppError::new("Android 导航目标没有唯一可点击入口；未点击。"))?;
    let clickable_node = &hierarchy.nodes[clickable_index];
    if clickable_node.scrollable {
        return Err(AppError::new("Android 导航目标是可滚动容器；未点击。"));
    }
    for (index, node) in hierarchy.nodes.iter().enumerate() {
        if !is_descendant_or_self(hierarchy, index, clickable_index) {
            continue;
        }
        if node.package_name != owner_package
            || node.checkable
            || is_mutable_control_class(&node.class_name)
            || (index != clickable_index && node.clickable)
        {
            return Err(AppError::new(
                "Android 导航入口包含可变控件或多义点击区域；未点击。",
            ));
        }
    }
    Ok(ResolvedNavigationTarget {
        tap_point: label_node.bounds.center(),
        label_node: label_node.clone(),
        clickable_node: clickable_node.clone(),
    })
}

fn is_mutable_control_class(class_name: &str) -> bool {
    let class = class_name.to_ascii_lowercase();
    [
        "switch",
        "checkbox",
        "radiobutton",
        "togglebutton",
        "compoundbutton",
        "seekbar",
        "slider",
        "edittext",
        "spinner",
        "numberpicker",
    ]
    .iter()
    .any(|blocked| class.contains(blocked))
}

impl std::fmt::Debug for AndroidRecipeRunner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AndroidRecipeRunner")
            .field("session", &"<redacted>")
            .field("cancelled", &self.cancellation.is_cancelled())
            .finish()
    }
}

fn inspect_action(
    action: &AndroidRecipeAction,
    safe_mode: bool,
    hierarchy: &AndroidUiHierarchy,
    page_identity_verified: bool,
) -> (AndroidRecipeStepStatus, Option<bool>, String) {
    match action {
        AndroidRecipeAction::StartActivity { .. } => (
            AndroidRecipeStepStatus::ActivityStartWouldRun,
            None,
            "固定 Activity 目标已通过来源校验；预览阶段没有启动。".to_owned(),
        ),
        AndroidRecipeAction::NavigateToPage { labels, .. } => {
            let Some(destination) = labels.last() else {
                return (
                    AndroidRecipeStepStatus::UnsupportedAction,
                    None,
                    "导航步骤没有目标标签。".to_owned(),
                );
            };
            match exact_visible_nodes(hierarchy, destination).as_slice() {
                [node] if node.enabled => (
                    AndroidRecipeStepStatus::NavigationTargetFound,
                    None,
                    "目标入口可见；预览阶段没有点击或导航。".to_owned(),
                ),
                [] => (
                    AndroidRecipeStepStatus::TargetNotFound,
                    None,
                    "当前页面未找到目标入口；没有导航。".to_owned(),
                ),
                [_] => (
                    AndroidRecipeStepStatus::ControlDisabled,
                    None,
                    "目标入口当前不可用；没有导航。".to_owned(),
                ),
                _ => (
                    AndroidRecipeStepStatus::TargetAmbiguous,
                    None,
                    "当前页面有多个同名入口；没有导航。".to_owned(),
                ),
            }
        }
        AndroidRecipeAction::WaitForPage { .. } => (
            AndroidRecipeStepStatus::PageIdentityUnverified,
            None,
            "页面等待没有完成固定归属和稳定性检查；未判定成功。".to_owned(),
        ),
        AndroidRecipeAction::SetUiToggle {
            page,
            page_identity,
            target_text,
            intent,
            ..
        } => {
            if safe_mode {
                return (
                    AndroidRecipeStepStatus::SkippedSafeMode,
                    None,
                    "机型/系统匹配处于安全模式；跳过设置变更。".to_owned(),
                );
            }
            if !page
                .iter()
                .all(|label| matches!(exact_visible_nodes(hierarchy, label).as_slice(), [_]))
            {
                return (
                    AndroidRecipeStepStatus::CurrentPageNotMatched,
                    None,
                    "当前页面未能唯一确认配方目标页；未读取或变更开关。".to_owned(),
                );
            }
            let node = match resolve_toggle_target(hierarchy, target_text) {
                Ok(node) => node,
                Err(AndroidRecipeStepStatus::TargetNotFound) => {
                    return (
                        AndroidRecipeStepStatus::TargetNotFound,
                        None,
                        "当前页面未找到目标开关标签；未变更。".to_owned(),
                    );
                }
                Err(AndroidRecipeStepStatus::TargetAmbiguous) => {
                    return (
                        AndroidRecipeStepStatus::TargetAmbiguous,
                        None,
                        "目标标签或其控件行包含多个匹配项；未变更。".to_owned(),
                    );
                }
                Err(_) => {
                    return (
                        AndroidRecipeStepStatus::ControlNotSupported,
                        None,
                        "目标标签未绑定到可验证的标准开关控件；未变更。".to_owned(),
                    );
                }
            };
            let (status, observed, message) = inspect_toggle(node, intent.target_enabled());
            if page_identity.is_none() || !page_identity_verified {
                (
                    AndroidRecipeStepStatus::PageIdentityUnverified,
                    observed,
                    format!("{message} 配方没有通过固定 Activity 与精确标题核验；没有变更。"),
                )
            } else if matches!(
                status,
                AndroidRecipeStepStatus::AlreadyAtDesiredState
                    | AndroidRecipeStepStatus::ChangeWouldBeRequired
            ) {
                (status, observed, message)
            } else {
                (status, observed, message)
            }
        }
        AndroidRecipeAction::SetNotificationChannel { .. }
        | AndroidRecipeAction::SetPackageSuspended { .. }
        | AndroidRecipeAction::SetQuickAppService { .. }
        | AndroidRecipeAction::ReturnHome { .. } => (
            AndroidRecipeStepStatus::UnsupportedAction,
            None,
            "该动作类型尚无只读检查处理器；未执行。".to_owned(),
        ),
    }
}

fn inspect_toggle(
    node: &AndroidUiNode,
    desired_enabled: bool,
) -> (AndroidRecipeStepStatus, Option<bool>, String) {
    if !is_semantic_toggle(&node.class_name) || !node.checkable {
        return (
            AndroidRecipeStepStatus::ControlNotSupported,
            None,
            "目标不是可验证状态的标准开关控件；未变更。".to_owned(),
        );
    }
    if !node.checked_known {
        return (
            AndroidRecipeStepStatus::ControlNotSupported,
            None,
            "目标控件没有可验证的 checked 状态；当前状态未知，未变更。".to_owned(),
        );
    }
    if node.checked == desired_enabled {
        return (
            AndroidRecipeStepStatus::AlreadyAtDesiredState,
            Some(node.checked),
            "目标开关已处于预期状态；未变更。".to_owned(),
        );
    }
    if !node.enabled {
        return (
            AndroidRecipeStepStatus::ControlDisabled,
            Some(node.checked),
            "目标开关当前不可操作；未变更。".to_owned(),
        );
    }
    (
        AndroidRecipeStepStatus::ChangeWouldBeRequired,
        Some(node.checked),
        "需要确认、前置备份和写后复读；本接口只生成只读预览。".to_owned(),
    )
}

fn exact_visible_nodes<'a>(
    hierarchy: &'a AndroidUiHierarchy,
    expected_text: &str,
) -> Vec<&'a AndroidUiNode> {
    hierarchy
        .nodes
        .iter()
        .filter(|node| {
            node.visible
                && node.bounds.within(hierarchy.screen)
                && node.text.trim() == expected_text
        })
        .collect()
}

fn resolve_toggle_target<'a>(
    hierarchy: &'a AndroidUiHierarchy,
    expected_text: &str,
) -> Result<&'a AndroidUiNode, AndroidRecipeStepStatus> {
    let mut matching_indices = hierarchy
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| {
            node.visible
                && node.bounds.within(hierarchy.screen)
                && node.text.trim() == expected_text
        })
        .map(|(index, _)| index);
    let Some(first_index) = matching_indices.next() else {
        return Err(AndroidRecipeStepStatus::TargetNotFound);
    };
    let first_node = &hierarchy.nodes[first_index];
    let mut matching_identities = HashSet::new();
    matching_identities.insert(node_identity(first_node));
    if matching_indices
        .any(|index| matching_identities.insert(node_identity(&hierarchy.nodes[index])))
    {
        return Err(AndroidRecipeStepStatus::TargetAmbiguous);
    }

    if is_semantic_toggle(&first_node.class_name) {
        return Ok(first_node);
    }

    let row_index = nearest_control_row(hierarchy, first_index)
        .ok_or(AndroidRecipeStepStatus::ControlNotSupported)?;
    let row = &hierarchy.nodes[row_index];
    if !row.visible
        || !row.bounds.within(hierarchy.screen)
        || !bounds_contained(row.bounds, first_node.bounds)
    {
        return Err(AndroidRecipeStepStatus::ControlNotSupported);
    }
    let mut controls = hierarchy
        .nodes
        .iter()
        .enumerate()
        .filter(|(index, node)| {
            is_descendant_or_self(hierarchy, *index, row_index)
                && node.visible
                && node.bounds.within(hierarchy.screen)
                && bounds_contained(row.bounds, node.bounds)
                && node.checkable
                && is_semantic_toggle(&node.class_name)
        })
        .map(|(_, node)| node);
    let Some(control) = controls.next() else {
        return Err(AndroidRecipeStepStatus::ControlNotSupported);
    };
    let mut control_identities = HashSet::new();
    control_identities.insert(node_identity(control));
    if controls.any(|node| control_identities.insert(node_identity(node))) {
        return Err(AndroidRecipeStepStatus::TargetAmbiguous);
    }
    Ok(control)
}

fn nearest_control_row(hierarchy: &AndroidUiHierarchy, anchor_index: usize) -> Option<usize> {
    let anchor = hierarchy.nodes.get(anchor_index)?;
    if anchor.clickable || anchor.checkable {
        return Some(anchor_index);
    }
    let mut child_index = anchor_index;
    let mut parent_index = anchor.parent_index;
    for _ in 0..64 {
        let parent = hierarchy.nodes.get(parent_index?)?;
        if is_scroll_container(parent) {
            return Some(child_index);
        }
        if parent.clickable || parent.checkable {
            return parent_index;
        }
        child_index = parent_index?;
        parent_index = parent.parent_index;
    }
    None
}

fn is_descendant_or_self(
    hierarchy: &AndroidUiHierarchy,
    node_index: usize,
    ancestor_index: usize,
) -> bool {
    let mut current_index = Some(node_index);
    for _ in 0..=64 {
        let Some(index) = current_index else {
            return false;
        };
        if index == ancestor_index {
            return true;
        }
        current_index = hierarchy
            .nodes
            .get(index)
            .and_then(|node| node.parent_index);
    }
    false
}

fn is_scroll_container(node: &AndroidUiNode) -> bool {
    let class = node.class_name.to_ascii_lowercase();
    node.scrollable
        || class.ends_with("listview")
        || class.ends_with("recyclerview")
        || class.ends_with("scrollview")
}

fn bounds_contained(
    outer: crate::android_ui_hierarchy::AndroidUiBounds,
    inner: crate::android_ui_hierarchy::AndroidUiBounds,
) -> bool {
    inner.left >= outer.left
        && inner.top >= outer.top
        && inner.right <= outer.right
        && inner.bottom <= outer.bottom
}

fn node_identity<'a>(
    node: &'a AndroidUiNode,
) -> (
    Option<usize>,
    (&'a str, &'a str, &'a str, &'a str, &'a str),
    (i32, i32, i32, i32),
    (bool, bool, bool, bool, bool, bool, bool),
) {
    (
        node.parent_index,
        (
            node.text.as_str(),
            node.content_description.as_str(),
            node.package_name.as_str(),
            node.resource_id.as_str(),
            node.class_name.as_str(),
        ),
        (
            node.bounds.left,
            node.bounds.top,
            node.bounds.right,
            node.bounds.bottom,
        ),
        (
            node.checked,
            node.checked_known,
            node.checkable,
            node.enabled,
            node.visible,
            node.clickable,
            node.scrollable,
        ),
    )
}

fn is_semantic_toggle(class_name: &str) -> bool {
    let class = class_name.to_ascii_lowercase();
    class.ends_with("switch") || class.ends_with("checkbox") || class.ends_with("compoundbutton")
}
