use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::android_recipe::{
    AndroidActionImpact, AndroidBuildConstraint, AndroidBuildProperty, AndroidRecipeAction,
    AndroidRecoveryDataType, AndroidUiToggleIntent, MAX_ANDROID_RECIPE_PROTECTED_TERMS,
};

pub const ANDROID_ADAPTATION_REPORT_SCHEMA_VERSION: u32 = 1;
pub const ANDROID_RECIPE_DRAFT_SCHEMA_VERSION: u32 = 1;
pub const ANDROID_ADAPTATION_TSV_MAX_BYTES: usize = 1024 * 1024;
pub const ANDROID_ADAPTATION_PICK_MAX_BYTES: usize = 1024 * 1024;
/// Keep synchronized with `configs/android-cleanad/package-policy.json`.
pub const ANDROID_CLEANAD_SOURCE_REVISION: &str = "ed1cef11e955262caef20a4a90a7c7fe933f816c";
const MAX_EXPLORATION_TOGGLES: usize = 512;
const MAX_DRAFT_STEPS: usize = 128;
const MAX_ADAPTATION_TSV_ROWS: usize = 20_000;
const MAX_ADAPTATION_TSV_COLUMN_BYTES: usize = 4096;
pub const ANDROID_ADAPTATION_PICK_MAX_ROWS: usize = 20_000;
const MAX_ADAPTATION_PICK_TITLE_BYTES: usize = 4096;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidAdaptationTsvDraftBindings {
    pub schema_version: u32,
    pub snapshot_id: String,
    pub tsv_sha256: String,
    pub bindings: Vec<AndroidAdaptationTsvDraftBinding>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidAdaptationTsvDraftBinding {
    pub line_number: usize,
    pub source_binding_confirmed: bool,
    pub selection: AndroidToggleSelection,
}

#[derive(Clone, Eq, PartialEq)]
struct AndroidAdaptationTsvDraftRow {
    line_number: usize,
    title: String,
    source_enabled: Option<bool>,
    intent: AndroidUiToggleIntent,
}

/// Parsed, manually selected TSV rows plus a content digest used for explicit target binding.
/// Raw labels stay in memory and must not be logged or persisted outside the generated draft.
pub struct AndroidAdaptationTsvDraftInput {
    pub summary: AndroidAdaptationTsvSummary,
    pub sha256: String,
    rows: Vec<AndroidAdaptationTsvDraftRow>,
}

/// Aggregate-only result for a user-selected upstream exploration TSV.
///
/// The parser may transiently inspect package/page/title fields to mirror upstream duplicate
/// handling, but this result intentionally carries no raw identifiers or labels and is never
/// persisted by the application.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AndroidAdaptationTsvSummary {
    pub data_rows: usize,
    pub candidate_switches: usize,
    pub ignored_placeholder_rows: usize,
    pub selected_action_switches: usize,
    pub selected_protection_switches: usize,
    pub selected_unsupported_switches: usize,
    pub unselected_suspected_ad_switches: usize,
    pub currently_open_suspected_ad_switches: usize,
    pub duplicate_selected_switch_rows: usize,
    pub unmatched_pick_titles: usize,
}

/// Parses the fixed upstream six-column TSV and optional `--pick` title lists and returns counts only.
///
/// It mirrors `tool/adapt.py::parse_tsv/select_rows`: UTF-8 with an optional BOM, CRLF, comments,
/// one optional header, missing-column padding, extra-column truncation, manual selection marks,
/// external exact-title picks, protected toggle handling and selected `(package, page, title)`
/// de-duplication. Raw fields are never copied into the returned summary, logged or persisted.
pub fn summarize_android_adaptation_tsv(
    bytes: &[u8],
) -> Result<AndroidAdaptationTsvSummary, String> {
    summarize_android_adaptation_tsv_with_picks(bytes, &[])
}

/// Parses the upstream `--pick` title list in memory. Empty lines and `#` comments are ignored;
/// titles are returned only to the caller and must not be persisted or printed.
pub fn parse_android_adaptation_pick_titles(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.len() > ANDROID_ADAPTATION_PICK_MAX_BYTES {
        return Err("探路勾选清单超过 1 MiB 本机解析上限。".to_owned());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "探路勾选清单不是有效 UTF-8；未显示或保存文件内容。".to_owned())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut titles = Vec::new();
    for line in text.lines() {
        let title = line.trim();
        if title.is_empty() || title.starts_with('#') {
            continue;
        }
        if title.len() > MAX_ADAPTATION_PICK_TITLE_BYTES || title.chars().any(char::is_control) {
            return Err("探路勾选清单包含超长或无效标题；未显示或保存文件内容。".to_owned());
        }
        if titles.len() == ANDROID_ADAPTATION_PICK_MAX_ROWS {
            return Err("探路勾选清单行数超过本机解析上限；未显示或保存文件内容。".to_owned());
        }
        titles.push(title.to_owned());
    }
    Ok(titles)
}

pub fn summarize_android_adaptation_tsv_with_picks(
    bytes: &[u8],
    pick_titles: &[String],
) -> Result<AndroidAdaptationTsvSummary, String> {
    Ok(parse_android_adaptation_tsv(bytes, pick_titles, false)?.0)
}

/// Parses selected action rows and binds them to the exact TSV content digest.
pub fn prepare_android_adaptation_tsv_draft_input(
    bytes: &[u8],
    pick_titles: &[String],
) -> Result<AndroidAdaptationTsvDraftInput, String> {
    let (summary, rows) = parse_android_adaptation_tsv(bytes, pick_titles, true)?;
    Ok(AndroidAdaptationTsvDraftInput {
        summary,
        sha256: format!("{:x}", Sha256::digest(bytes)),
        rows,
    })
}

pub fn android_adaptation_tsv_sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn parse_android_adaptation_tsv(
    bytes: &[u8],
    pick_titles: &[String],
    collect_draft_rows: bool,
) -> Result<
    (
        AndroidAdaptationTsvSummary,
        Vec<AndroidAdaptationTsvDraftRow>,
    ),
    String,
> {
    if bytes.len() > ANDROID_ADAPTATION_TSV_MAX_BYTES {
        return Err("探路 TSV 超过 1 MiB 本机解析上限。".to_owned());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "探路 TSV 不是有效 UTF-8；未显示或保存文件内容。".to_owned())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if pick_titles.len() > ANDROID_ADAPTATION_PICK_MAX_ROWS {
        return Err("探路勾选清单行数超过本机解析上限。".to_owned());
    }
    let mut selected_title_bytes = 0usize;
    let mut selected_titles = HashSet::<&str>::new();
    for title in pick_titles {
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        if title.len() > MAX_ADAPTATION_PICK_TITLE_BYTES || title.chars().any(char::is_control) {
            return Err("探路勾选清单包含超长或无效标题。".to_owned());
        }
        selected_title_bytes = selected_title_bytes
            .checked_add(title.len())
            .filter(|total| *total <= ANDROID_ADAPTATION_PICK_MAX_BYTES)
            .ok_or_else(|| "探路勾选清单总内容超过 1 MiB 本机解析上限。".to_owned())?;
        selected_titles.insert(title);
    }

    let mut summary = AndroidAdaptationTsvSummary::default();
    let mut selected_action_keys = HashSet::<(String, String, String)>::new();
    let mut selected_row_facts =
        HashMap::<(String, String, String), (Option<bool>, AndroidUiToggleIntent)>::new();
    let mut known_titles = HashSet::<&str>::new();
    let mut selected_rows = Vec::new();

    for (line_index, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut columns = line.split('\t').map(str::trim).take(6);
        let package = columns.next().unwrap_or_default();
        if package == "包名" {
            continue;
        }
        summary.data_rows += 1;
        if summary.data_rows > MAX_ADAPTATION_TSV_ROWS {
            return Err("探路 TSV 行数超过本机解析上限；未显示或保存文件内容。".to_owned());
        }
        let page = columns.next().unwrap_or_default();
        let title = columns.next().unwrap_or_default();
        let state = columns.next().unwrap_or_default();
        let suspected_ad_marker = columns.next().unwrap_or_default();
        let selection_mark = columns.next().unwrap_or_default();
        if [
            package,
            page,
            title,
            state,
            suspected_ad_marker,
            selection_mark,
        ]
        .iter()
        .any(|column| column.len() > MAX_ADAPTATION_TSV_COLUMN_BYTES)
        {
            return Err("探路 TSV 单列超过本机解析上限；未显示或保存文件内容。".to_owned());
        }
        known_titles.insert(title);

        let suspected_ad = !suspected_ad_marker.is_empty();
        let manually_selected =
            is_adaptation_tsv_selection_mark(selection_mark) || selected_titles.contains(title);

        if title.is_empty() || title.starts_with("（") {
            summary.ignored_placeholder_rows += 1;
            continue;
        }
        summary.candidate_switches += 1;
        if suspected_ad && state == "开" {
            summary.currently_open_suspected_ad_switches += 1;
        }

        match AndroidUiToggleIntent::from_source_label(title) {
            Some(AndroidUiToggleIntent::EnableProtection) => {
                if manually_selected {
                    summary.selected_protection_switches += 1;
                }
            }
            Some(AndroidUiToggleIntent::DisableFeature) => {
                if manually_selected {
                    let source_enabled = match state {
                        "开" => Some(true),
                        "关" => Some(false),
                        _ => None,
                    };
                    let key = (package.to_owned(), page.to_owned(), title.to_owned());
                    if collect_draft_rows {
                        if let Some((prior_state, prior_intent)) = selected_row_facts.get(&key) {
                            if *prior_state != source_enabled
                                || *prior_intent != AndroidUiToggleIntent::DisableFeature
                            {
                                return Err("相同 TSV 来源行的重复选择存在状态冲突；未生成草稿。"
                                    .to_owned());
                            }
                        } else {
                            selected_row_facts.insert(
                                key,
                                (source_enabled, AndroidUiToggleIntent::DisableFeature),
                            );
                        }
                    }
                    let inserted = record_selected_adaptation_row(
                        &mut summary,
                        &mut selected_action_keys,
                        package,
                        page,
                        title,
                        true,
                    );
                    if inserted && collect_draft_rows {
                        if selected_rows.len() == MAX_DRAFT_STEPS {
                            return Err("单份机型草稿最多包含 128 个 TSV 选择。".to_owned());
                        }
                        selected_rows.push(AndroidAdaptationTsvDraftRow {
                            line_number: line_index + 1,
                            title: title.to_owned(),
                            source_enabled,
                            intent: AndroidUiToggleIntent::DisableFeature,
                        });
                    }
                } else if suspected_ad {
                    summary.unselected_suspected_ad_switches += 1;
                }
            }
            None => {
                if manually_selected {
                    record_selected_adaptation_row(
                        &mut summary,
                        &mut selected_action_keys,
                        package,
                        page,
                        title,
                        false,
                    );
                } else if suspected_ad {
                    summary.unselected_suspected_ad_switches += 1;
                }
            }
        }
    }

    if summary.data_rows == 0 {
        return Err("探路 TSV 中没有可汇总的数据行；未显示或保存文件内容。".to_owned());
    }
    summary.unmatched_pick_titles = selected_titles
        .iter()
        .filter(|title| !known_titles.contains(**title))
        .count();
    Ok((summary, selected_rows))
}

fn record_selected_adaptation_row(
    summary: &mut AndroidAdaptationTsvSummary,
    selected_keys: &mut HashSet<(String, String, String)>,
    package: &str,
    page: &str,
    title: &str,
    supported: bool,
) -> bool {
    if selected_keys.insert((package.to_owned(), page.to_owned(), title.to_owned())) {
        if supported {
            summary.selected_action_switches += 1;
        } else {
            summary.selected_unsupported_switches += 1;
        }
        true
    } else {
        summary.duplicate_selected_switch_rows += 1;
        false
    }
}

fn is_adaptation_tsv_selection_mark(value: &str) -> bool {
    let normalized = value.to_lowercase();
    matches!(
        normalized.as_str(),
        "关" | "是" | "y" | "yes" | "1" | "√" | "✓" | "选中" | "true"
    )
}

#[cfg(test)]
mod adaptation_tsv_tests {
    use super::{
        parse_android_adaptation_pick_titles, prepare_android_adaptation_tsv_draft_input,
        summarize_android_adaptation_tsv, summarize_android_adaptation_tsv_with_picks,
        AndroidAdaptationTsvSummary, ANDROID_ADAPTATION_PICK_MAX_BYTES,
    };

    #[test]
    fn pick_file_uses_utf8_bom_trimming_and_comment_semantics() {
        let titles = parse_android_adaptation_pick_titles(
            "\u{feff} 关闭推荐内容 \r\n# 注释\r\n\r\n  关闭广告服务  \r\n".as_bytes(),
        )
        .unwrap();
        assert_eq!(titles, ["关闭推荐内容", "关闭广告服务"]);
    }

    #[test]
    fn pick_file_rejects_invalid_utf8_and_oversized_input() {
        assert!(parse_android_adaptation_pick_titles(&[0xFF]).is_err());
        assert!(parse_android_adaptation_pick_titles(&vec![
            b'a';
            ANDROID_ADAPTATION_PICK_MAX_BYTES + 1
        ])
        .is_err());
    }

    #[test]
    fn external_pick_titles_select_rows_and_keep_protection_semantics() {
        let tsv = "包名\t页面\t标题\t状态\t广告\t人工勾选\ncom.example\t设置\t广告内容推送\t开\t广告\t\ncom.example\t设置\t关闭广告追踪\t关\t\t\n";
        let picks = vec![
            "广告内容推送".to_owned(),
            "关闭广告追踪".to_owned(),
            "未知标题".to_owned(),
        ];
        let summary = summarize_android_adaptation_tsv_with_picks(tsv.as_bytes(), &picks).unwrap();
        assert_eq!(summary.selected_action_switches, 1);
        assert_eq!(summary.selected_protection_switches, 1);
        assert_eq!(summary.unselected_suspected_ad_switches, 0);
        assert_eq!(summary.unmatched_pick_titles, 1);
    }

    #[test]
    fn repeated_pick_titles_and_tsv_marks_do_not_duplicate_actions() {
        let tsv = "com.example\t设置\t广告内容推送\t开\t广告\t是\ncom.example\t设置\t广告内容推送\t开\t广告\t\n";
        let picks = vec!["广告内容推送".to_owned(), "广告内容推送".to_owned()];
        let summary = summarize_android_adaptation_tsv_with_picks(tsv.as_bytes(), &picks).unwrap();
        assert_eq!(summary.selected_action_switches, 1);
        assert_eq!(summary.duplicate_selected_switch_rows, 1);
    }

    #[test]
    fn existing_tsv_only_selection_semantics_remain_unchanged() {
        let tsv = "com.example\t设置\t广告内容推送\t开\t广告\t是\n";
        let summary = summarize_android_adaptation_tsv(tsv.as_bytes()).unwrap();
        assert_eq!(
            summary,
            AndroidAdaptationTsvSummary {
                data_rows: 1,
                candidate_switches: 1,
                currently_open_suspected_ad_switches: 1,
                selected_action_switches: 1,
                ..Default::default()
            }
        );
    }

    #[test]
    fn summary_mode_keeps_its_row_limit_independent_from_draft_step_limit() {
        let mut tsv = String::new();
        for index in 0..129 {
            tsv.push_str(&format!("com.example\t设置\t功能 {index}\t开\t\t是\n"));
        }

        let summary = summarize_android_adaptation_tsv(tsv.as_bytes()).unwrap();
        assert_eq!(summary.selected_action_switches, 129);
        assert!(prepare_android_adaptation_tsv_draft_input(tsv.as_bytes(), &[]).is_err());
    }
}

/// Privacy-reduced device exploration output. It intentionally contains no serial, UI text,
/// resource IDs, package inventory, notification text, or raw hierarchy XML.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidExplorationReport {
    pub schema_version: u32,
    pub snapshot_id: String,
    pub captured_at_unix_ms: u64,
    pub brand: String,
    pub model: String,
    pub android_release: String,
    pub build: String,
    pub vendor_os_version: String,
    pub screen_width: u32,
    pub screen_height: u32,
    pub toggles: Vec<AndroidExplorationToggle>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidExplorationToggle {
    /// Snapshot-local ordinal, not a persistent identifier for a UI element.
    pub target_id: String,
    pub checked: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidToggleSelection {
    pub target_id: String,
    pub page_labels: Vec<String>,
    /// Human-entered label for the target. This is not copied from the phone's UI dump.
    pub target_text: String,
    pub desired_enabled: bool,
    pub protected_terms: Vec<String>,
    pub explanation: String,
    pub confirmation_text: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeDraft {
    pub schema_version: u32,
    pub draft_id: String,
    pub source_snapshot_id: String,
    pub source_revision: String,
    pub brand_family: String,
    pub models: Vec<String>,
    pub build_constraints: Vec<AndroidBuildConstraint>,
    pub steps: Vec<AndroidRecipeDraftStep>,
    /// Drafts are never executable. A later reviewed promotion flow must create a catalog entry.
    pub executable: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeDraftStep {
    pub step_id: String,
    pub label: String,
    /// Links the manual choice to one toggle in the exact exploration snapshot.
    pub source_target_id: String,
    pub action: AndroidRecipeAction,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeDiagnosticSeverity {
    Warning,
    Error,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeDiagnostic {
    pub severity: AndroidRecipeDiagnosticSeverity,
    pub code: String,
    pub message: String,
}

impl AndroidExplorationReport {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != ANDROID_ADAPTATION_REPORT_SCHEMA_VERSION
            || !is_snapshot_id(&self.snapshot_id)
            || self.captured_at_unix_ms == 0
            || !valid_device_text(&self.brand, 64)
            || !valid_device_text(&self.model, 128)
            || self.model.trim().is_empty()
            || !valid_device_text(&self.android_release, 64)
            || !valid_device_text(&self.build, 256)
            || !valid_device_text(&self.vendor_os_version, 256)
            || self.screen_width == 0
            || self.screen_height == 0
            || self.screen_width > 16_384
            || self.screen_height > 16_384
            || self.toggles.len() > MAX_EXPLORATION_TOGGLES
        {
            return Err("Android 探路报告字段无效或超过安全限制。".to_owned());
        }
        let mut target_ids = HashSet::with_capacity(self.toggles.len());
        for toggle in &self.toggles {
            if !is_snapshot_toggle_id(&toggle.target_id)
                || !target_ids.insert(toggle.target_id.as_str())
            {
                return Err("Android 探路报告包含无效或重复的控件编号。".to_owned());
            }
        }
        Ok(())
    }
}

/// Turns only manually selected, visible toggles into a non-executable draft.
pub fn generate_android_recipe_draft(
    report: &AndroidExplorationReport,
    selections: &[AndroidToggleSelection],
) -> Result<AndroidRecipeDraft, String> {
    report.validate()?;
    if selections.is_empty() || selections.len() > MAX_DRAFT_STEPS {
        return Err("配方草稿来源或人工选择数量无效。".to_owned());
    }
    let brand_family = normalize_brand_family(&report.brand)
        .ok_or_else(|| "设备品牌不在已知机型配方系列中；只允许保留探路报告。".to_owned())?;
    let mut selected_targets = HashSet::with_capacity(selections.len());
    let mut steps = Vec::with_capacity(selections.len());
    for (index, selection) in selections.iter().enumerate() {
        if !selected_targets.insert(selection.target_id.as_str()) {
            return Err("配方草稿重复选择了同一个页面控件。".to_owned());
        }
        let Some(toggle) = report
            .toggles
            .iter()
            .find(|toggle| toggle.target_id == selection.target_id)
        else {
            return Err("人工选择不属于当前探路报告；未生成草稿。".to_owned());
        };
        if !toggle.enabled || toggle.checked == selection.desired_enabled {
            return Err("所选控件不可操作或目标状态无需变更；未生成草稿。".to_owned());
        }
        let intent = AndroidUiToggleIntent::from_source_label(&selection.target_text)
            .ok_or_else(|| "目标标签的反向开关语义不明确；未生成草稿。".to_owned())?;
        if intent.target_enabled() != selection.desired_enabled {
            return Err("所选目标状态与上游开关保护语义冲突；未生成草稿。".to_owned());
        }
        validate_labels(&selection.page_labels)?;
        validate_text(&selection.target_text, 128, false)?;
        validate_text(&selection.explanation, 1024, false)?;
        validate_text(&selection.confirmation_text, 256, false)?;
        if selection.protected_terms.len() > MAX_ANDROID_RECIPE_PROTECTED_TERMS {
            return Err("配方保护词数量超过限制。".to_owned());
        }
        for term in &selection.protected_terms {
            validate_text(term, 96, false)?;
        }

        let step_id = format!("draft-step-{:04}", index + 1);
        steps.push(AndroidRecipeDraftStep {
            step_id: step_id.clone(),
            label: selection.target_text.clone(),
            source_target_id: selection.target_id.clone(),
            action: AndroidRecipeAction::SetUiToggle {
                step_id,
                page: selection.page_labels.clone(),
                // Exploration reports deliberately omit Activity owners and page titles. A
                // separately reviewed recipe promotion must add fixed source evidence.
                page_identity: None,
                target_text: selection.target_text.clone(),
                intent,
                protected_terms: selection.protected_terms.clone(),
                impact: AndroidActionImpact {
                    target: selection.target_text.clone(),
                    explanation: selection.explanation.clone(),
                    confirmation_text: selection.confirmation_text.clone(),
                    recovery_data_type: AndroidRecoveryDataType::UiToggleState,
                },
            },
        });
    }

    Ok(AndroidRecipeDraft {
        schema_version: ANDROID_RECIPE_DRAFT_SCHEMA_VERSION,
        draft_id: format!("draft-{}", report.snapshot_id),
        source_snapshot_id: report.snapshot_id.clone(),
        source_revision: ANDROID_CLEANAD_SOURCE_REVISION.to_owned(),
        brand_family: brand_family.to_owned(),
        models: vec![report.model.clone()],
        build_constraints: build_constraints_for_report(report),
        steps,
        executable: false,
    })
}

/// Generates a non-executable draft from selected upstream TSV rows only when an explicit
/// binding file ties the exact TSV bytes and report snapshot to manually reviewed target IDs.
pub fn generate_android_recipe_draft_from_tsv(
    report: &AndroidExplorationReport,
    tsv_bytes: &[u8],
    pick_titles: &[String],
    bindings: &AndroidAdaptationTsvDraftBindings,
) -> Result<AndroidRecipeDraft, String> {
    report.validate()?;
    if bindings.schema_version != 1 || bindings.snapshot_id != report.snapshot_id {
        return Err("TSV 人工绑定与当前探路报告不匹配。".to_owned());
    }
    let input = prepare_android_adaptation_tsv_draft_input(tsv_bytes, pick_titles)?;
    if !bindings.tsv_sha256.eq_ignore_ascii_case(&input.sha256) {
        return Err("TSV 文件内容已变化；请重新核对摘要并更新人工绑定。".to_owned());
    }
    if input.summary.unmatched_pick_titles > 0 {
        return Err("TSV 勾选清单含未匹配标题；未生成机型草稿。".to_owned());
    }
    if input.summary.selected_unsupported_switches > 0 {
        return Err("TSV 中有已选但语义不明确的开关；未生成机型草稿。".to_owned());
    }
    if input.rows.is_empty()
        || bindings.bindings.len() > MAX_DRAFT_STEPS
        || bindings.bindings.len() != input.rows.len()
    {
        return Err("TSV 可生成项目与人工绑定数量不一致；未生成机型草稿。".to_owned());
    }

    let mut bindings_by_line = HashMap::with_capacity(bindings.bindings.len());
    for binding in &bindings.bindings {
        if bindings_by_line
            .insert(binding.line_number, binding)
            .is_some()
        {
            return Err("TSV 人工绑定包含重复来源行。".to_owned());
        }
    }

    let mut selections = Vec::with_capacity(input.rows.len());
    for row in &input.rows {
        let binding = bindings_by_line
            .remove(&row.line_number)
            .ok_or_else(|| "TSV 有已选项目缺少人工绑定。".to_owned())?;
        let selection = &binding.selection;
        if !binding.source_binding_confirmed
            || selection.target_text != row.title
            || selection.desired_enabled != row.intent.target_enabled()
        {
            return Err("TSV 来源控件绑定未确认，或标题/目标状态与人工绑定不一致。".to_owned());
        }
        let toggle = report
            .toggles
            .iter()
            .find(|toggle| toggle.target_id == selection.target_id)
            .ok_or_else(|| "人工绑定控件不属于当前探路报告。".to_owned())?;
        if row.source_enabled != Some(toggle.checked) {
            return Err("TSV 记录的开关状态与探路报告不一致。".to_owned());
        }
        selections.push(selection.clone());
    }
    if !bindings_by_line.is_empty() {
        return Err("TSV 人工绑定包含未选择或不存在的来源行。".to_owned());
    }

    generate_android_recipe_draft(report, &selections)
}

/// Produces self-check diagnostics. Draft status is always non-executable, even when no errors
/// remain; only a separately reviewed promotion step may create an executable recipe.
pub fn validate_android_recipe_draft(
    report: &AndroidExplorationReport,
    draft: &AndroidRecipeDraft,
) -> Vec<AndroidRecipeDiagnostic> {
    let mut diagnostics = Vec::new();
    let mut add = |severity, code: &str, message: &str| {
        diagnostics.push(AndroidRecipeDiagnostic {
            severity,
            code: code.to_owned(),
            message: message.to_owned(),
        });
    };
    if report.validate().is_err() {
        add(
            AndroidRecipeDiagnosticSeverity::Error,
            "invalid_source_report",
            "探路报告校验失败；草稿不能导出。",
        );
    }
    let expected_brand_family = normalize_brand_family(&report.brand);
    let expected_build_constraints = build_constraints_for_report(report);
    if draft.schema_version != ANDROID_RECIPE_DRAFT_SCHEMA_VERSION
        || draft.source_snapshot_id != report.snapshot_id
        || draft.draft_id != format!("draft-{}", report.snapshot_id)
        || draft.source_revision != ANDROID_CLEANAD_SOURCE_REVISION
        || expected_brand_family != Some(draft.brand_family.as_str())
        || draft.models.len() != 1
        || draft.models.first() != Some(&report.model)
        || draft.build_constraints != expected_build_constraints
        || draft.steps.is_empty()
        || draft.steps.len() > MAX_DRAFT_STEPS
        || draft.executable
    {
        add(
            AndroidRecipeDiagnosticSeverity::Error,
            "invalid_draft_metadata",
            "草稿元数据无效或错误地声明为可执行。",
        );
    }
    let source_targets = report
        .toggles
        .iter()
        .map(|toggle| (toggle.target_id.as_str(), toggle))
        .collect::<std::collections::HashMap<_, _>>();
    let mut seen_targets = HashSet::new();
    let mut seen_steps = HashSet::new();
    for (index, step) in draft.steps.iter().enumerate() {
        let Some(toggle) = source_targets.get(step.source_target_id.as_str()) else {
            add(
                AndroidRecipeDiagnosticSeverity::Error,
                "invalid_target_binding",
                "草稿步骤未绑定到当前报告中的控件；草稿不能导出。",
            );
            continue;
        };
        if !seen_targets.insert(step.source_target_id.as_str())
            || !seen_steps.insert(step.step_id.as_str())
            || step.step_id != format!("draft-step-{:04}", index + 1)
        {
            add(
                AndroidRecipeDiagnosticSeverity::Error,
                "invalid_target_binding",
                "草稿步骤未绑定到当前报告中的唯一控件；草稿不能导出。",
            );
            continue;
        }
        match &step.action {
            AndroidRecipeAction::SetUiToggle {
                step_id,
                page,
                target_text,
                intent,
                protected_terms,
                impact,
                ..
            } => {
                if step_id != &step.step_id
                    || step.label.as_str() != target_text.as_str()
                    || impact.target.as_str() != target_text.as_str()
                {
                    add(
                        AndroidRecipeDiagnosticSeverity::Error,
                        "action_binding_mismatch",
                        "草稿步骤标签与动作目标不一致；草稿不能导出。",
                    );
                }
                let intent_matches_label =
                    AndroidUiToggleIntent::from_source_label(target_text) == Some(*intent);
                let desired_enabled = intent.target_enabled();
                if !intent_matches_label {
                    add(
                        AndroidRecipeDiagnosticSeverity::Error,
                        "toggle_intent_mismatch",
                        "草稿开关方向与目标标签的上游保护语义不一致；草稿不能导出。",
                    );
                }
                if !toggle.enabled || toggle.checked == desired_enabled {
                    add(
                        AndroidRecipeDiagnosticSeverity::Error,
                        "observed_toggle_mismatch",
                        "所选控件不可操作，或目标状态与探路报告不一致；草稿不能导出。",
                    );
                }
                if validate_labels(page).is_err()
                    || validate_text(target_text, 128, false).is_err()
                    || validate_text(&impact.target, 256, false).is_err()
                    || validate_text(&impact.explanation, 1024, false).is_err()
                    || validate_text(&impact.confirmation_text, 256, false).is_err()
                {
                    add(
                        AndroidRecipeDiagnosticSeverity::Error,
                        "invalid_toggle_action",
                        "草稿包含字段无效的 UI 开关动作；草稿不能导出。",
                    );
                }
                if protected_terms.is_empty()
                    || protected_terms.len() > MAX_ANDROID_RECIPE_PROTECTED_TERMS
                    || protected_terms
                        .iter()
                        .any(|term| validate_text(term, 96, false).is_err())
                {
                    add(
                        AndroidRecipeDiagnosticSeverity::Error,
                        "missing_protected_terms",
                        "UI 开关保护词缺失、数量超限或含无效内容；草稿不能导出。",
                    );
                }
                if impact.recovery_data_type != AndroidRecoveryDataType::UiToggleState {
                    add(
                        AndroidRecipeDiagnosticSeverity::Error,
                        "missing_recovery_contract",
                        "UI 开关恢复类型不匹配；草稿不能导出。",
                    );
                }
            }
            _ => add(
                AndroidRecipeDiagnosticSeverity::Error,
                "unsupported_action",
                "草稿含未支持或危险动作；草稿不能导出为可执行配方。",
            ),
        }
    }
    if !draft.executable {
        add(
            AndroidRecipeDiagnosticSeverity::Warning,
            "draft_only",
            "自检结果不会启用动作；草稿须经人工复核和独立安全验证。",
        );
    }
    diagnostics
}

pub fn normalize_brand_family(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "oppo" | "oneplus" | "realme" => Some("oppo"),
        "honor" | "荣耀" => Some("honor"),
        "xiaomi" | "redmi" | "poco" | "小米" | "红米" => Some("xiaomi"),
        "vivo" | "iqoo" => Some("vivo"),
        "meizu" | "魅族" => Some("meizu"),
        _ => None,
    }
}

fn build_constraints_for_report(report: &AndroidExplorationReport) -> Vec<AndroidBuildConstraint> {
    let mut constraints = Vec::new();
    if !report.build.trim().is_empty() {
        constraints.push(AndroidBuildConstraint {
            property: AndroidBuildProperty::DisplayId,
            prefix: report.build.clone(),
        });
    }
    if !report.vendor_os_version.trim().is_empty() {
        constraints.push(AndroidBuildConstraint {
            property: AndroidBuildProperty::VendorOsVersion,
            prefix: report.vendor_os_version.clone(),
        });
    }
    constraints
}

fn validate_labels(labels: &[String]) -> Result<(), String> {
    if labels.is_empty() || labels.len() > 24 {
        return Err("配方页面路径标签数量无效。".to_owned());
    }
    for label in labels {
        validate_text(label, 128, false)?;
    }
    Ok(())
}

fn validate_text(value: &str, max_bytes: usize, allow_empty: bool) -> Result<(), String> {
    if value.len() > max_bytes
        || (!allow_empty && value.trim().is_empty())
        || value.chars().any(char::is_control)
    {
        Err("配方文本字段无效或超过长度限制。".to_owned())
    } else {
        Ok(())
    }
}

fn valid_device_text(value: &str, max_bytes: usize) -> bool {
    value.len() <= max_bytes && !value.chars().any(char::is_control)
}

fn is_snapshot_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

fn is_snapshot_toggle_id(value: &str) -> bool {
    value.strip_prefix("toggle-").is_some_and(|ordinal| {
        !ordinal.is_empty() && ordinal.bytes().all(|byte| byte.is_ascii_digit())
    })
}

#[cfg(test)]
mod adaptation_tsv_draft_tests {
    use super::{
        android_adaptation_tsv_sha256, generate_android_recipe_draft_from_tsv,
        validate_android_recipe_draft, AndroidAdaptationTsvDraftBinding,
        AndroidAdaptationTsvDraftBindings, AndroidExplorationReport, AndroidExplorationToggle,
        AndroidRecipeDiagnosticSeverity, AndroidToggleSelection,
    };

    const TSV: &str =
        "包名\t页面\t标题\t状态\t广告\t人工勾选\ncom.example\t设置\t个性化推荐\t开\t广告\t是\n";

    fn report() -> AndroidExplorationReport {
        AndroidExplorationReport {
            schema_version: 1,
            snapshot_id: "snapshot-1".to_owned(),
            captured_at_unix_ms: 1,
            brand: "Xiaomi".to_owned(),
            model: "Redmi Test".to_owned(),
            android_release: "14".to_owned(),
            build: "build-test".to_owned(),
            vendor_os_version: "vendor-test".to_owned(),
            screen_width: 1080,
            screen_height: 2400,
            toggles: vec![AndroidExplorationToggle {
                target_id: "toggle-1".to_owned(),
                checked: true,
                enabled: true,
            }],
        }
    }

    fn bindings(tsv: &str) -> AndroidAdaptationTsvDraftBindings {
        AndroidAdaptationTsvDraftBindings {
            schema_version: 1,
            snapshot_id: "snapshot-1".to_owned(),
            tsv_sha256: android_adaptation_tsv_sha256(tsv.as_bytes()),
            bindings: vec![AndroidAdaptationTsvDraftBinding {
                line_number: 2,
                source_binding_confirmed: true,
                selection: AndroidToggleSelection {
                    target_id: "toggle-1".to_owned(),
                    page_labels: vec!["设置".to_owned(), "个性化".to_owned()],
                    target_text: "个性化推荐".to_owned(),
                    desired_enabled: false,
                    protected_terms: vec!["隐私保护".to_owned()],
                    explanation: "关闭个性化推荐。".to_owned(),
                    confirmation_text: "我已确认关闭个性化推荐。".to_owned(),
                },
            }],
        }
    }

    #[test]
    fn generates_only_non_executable_draft_from_exact_bound_tsv_and_report() {
        let report = report();
        let draft =
            generate_android_recipe_draft_from_tsv(&report, TSV.as_bytes(), &[], &bindings(TSV))
                .unwrap();

        assert!(!draft.executable);
        assert_eq!(draft.source_snapshot_id, report.snapshot_id);
        assert_eq!(draft.steps.len(), 1);
        assert_eq!(draft.steps[0].source_target_id, "toggle-1");
        assert!(!validate_android_recipe_draft(&report, &draft)
            .iter()
            .any(|diagnostic| diagnostic.severity == AndroidRecipeDiagnosticSeverity::Error));
    }

    #[test]
    fn rejects_changed_tsv_wrong_snapshot_and_wrong_observed_state() {
        let report = report();
        let mut stale = bindings(TSV);
        stale.tsv_sha256 = "0".repeat(64);
        assert!(
            generate_android_recipe_draft_from_tsv(&report, TSV.as_bytes(), &[], &stale).is_err()
        );

        let mut wrong_snapshot = bindings(TSV);
        wrong_snapshot.snapshot_id = "snapshot-2".to_owned();
        assert!(generate_android_recipe_draft_from_tsv(
            &report,
            TSV.as_bytes(),
            &[],
            &wrong_snapshot
        )
        .is_err());

        let stale_state = TSV.replace("\t开\t", "\t关\t");
        let stale_state_binding = bindings(&stale_state);
        assert!(generate_android_recipe_draft_from_tsv(
            &report,
            stale_state.as_bytes(),
            &[],
            &stale_state_binding
        )
        .is_err());
    }

    #[test]
    fn rejects_missing_or_inaccurate_source_bindings() {
        let report = report();
        let mut missing = bindings(TSV);
        missing.bindings.clear();
        assert!(
            generate_android_recipe_draft_from_tsv(&report, TSV.as_bytes(), &[], &missing).is_err()
        );

        let mut inaccurate = bindings(TSV);
        inaccurate.bindings[0].line_number = 1;
        assert!(
            generate_android_recipe_draft_from_tsv(&report, TSV.as_bytes(), &[], &inaccurate)
                .is_err()
        );

        let mut wrong_label = bindings(TSV);
        wrong_label.bindings[0].selection.target_text = "广告内容".to_owned();
        assert!(
            generate_android_recipe_draft_from_tsv(&report, TSV.as_bytes(), &[], &wrong_label)
                .is_err()
        );
    }

    #[test]
    fn rejects_ambiguous_selected_rows_and_unmatched_pick_titles() {
        let report = report();
        let unsupported_tsv = "com.example\t设置\t关闭系统通知\t开\t\t是\n";
        let unsupported_bindings = bindings(unsupported_tsv);
        assert!(generate_android_recipe_draft_from_tsv(
            &report,
            unsupported_tsv.as_bytes(),
            &[],
            &unsupported_bindings
        )
        .is_err());

        let mut unconfirmed_source = bindings(TSV);
        unconfirmed_source.bindings[0].source_binding_confirmed = false;
        assert!(generate_android_recipe_draft_from_tsv(
            &report,
            TSV.as_bytes(),
            &[],
            &unconfirmed_source
        )
        .is_err());

        let normal_bindings = bindings(TSV);
        assert!(generate_android_recipe_draft_from_tsv(
            &report,
            TSV.as_bytes(),
            &["不存在的标题".to_owned()],
            &normal_bindings
        )
        .is_err());
    }

    #[test]
    fn deduplicates_equal_rows_but_rejects_conflicting_status_and_keeps_distinct_sources() {
        let header = "包名\t页面\t标题\t状态\t广告\t人工勾选\n";
        let row = "com.example\t设置\t个性化推荐\t开\t广告\t是\n";
        let repeated_same_state = format!("{header}{row}{row}");
        let draft = generate_android_recipe_draft_from_tsv(
            &report(),
            repeated_same_state.as_bytes(),
            &[],
            &bindings(&repeated_same_state),
        )
        .unwrap();
        assert_eq!(draft.steps.len(), 1);

        let repeated_conflicting_state =
            format!("{header}{row}com.example\t设置\t个性化推荐\t关\t广告\t是\n");
        assert!(generate_android_recipe_draft_from_tsv(
            &report(),
            repeated_conflicting_state.as_bytes(),
            &[],
            &bindings(&repeated_conflicting_state),
        )
        .is_err());

        let separate_sources = format!(
            "{header}{row}com.other\t设置\t个性化推荐\t开\t广告\t是\ncom.example\t隐私\t个性化推荐\t开\t广告\t是\n"
        );
        let mut report = report();
        report.toggles.extend([
            AndroidExplorationToggle {
                target_id: "toggle-2".to_owned(),
                checked: true,
                enabled: true,
            },
            AndroidExplorationToggle {
                target_id: "toggle-3".to_owned(),
                checked: true,
                enabled: true,
            },
        ]);
        let mut source_bindings = bindings(&separate_sources);
        for (line_number, target_id) in [(3, "toggle-2"), (4, "toggle-3")] {
            let mut binding = source_bindings.bindings[0].clone();
            binding.line_number = line_number;
            binding.selection.target_id = target_id.to_owned();
            source_bindings.bindings.push(binding);
        }
        let draft = generate_android_recipe_draft_from_tsv(
            &report,
            separate_sources.as_bytes(),
            &[],
            &source_bindings,
        )
        .unwrap();
        assert_eq!(draft.steps.len(), 3);
    }
}
