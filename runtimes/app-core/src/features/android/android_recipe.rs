use std::collections::{HashMap, HashSet};
use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Serialize};

use crate::android_device::AndroidDeviceInfo;
use crate::android_page_identity::AndroidPageIdentityExpectation;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidBuildProperty {
    DisplayId,
    VendorOsVersion,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidBuildConstraint {
    pub property: AndroidBuildProperty,
    pub prefix: String,
}

/// Fixed owner and exact title evidence for a page used by a reviewed recipe action.
///
/// This metadata is reviewed with the pinned recipe source. It is never populated from captured
/// device text. Wait/toggle actions bind one page; navigation actions bind source and target pages.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipePageIdentity {
    pub owner_package: String,
    pub owner_component: String,
    pub title: String,
}

impl AndroidRecipePageIdentity {
    pub fn expectation(&self) -> Result<AndroidPageIdentityExpectation, String> {
        AndroidPageIdentityExpectation::new(
            self.owner_package.clone(),
            self.owner_component.clone(),
            self.title.clone(),
        )
        .map_err(str::to_owned)
    }
}

/// Coarse UI surface derived from a fixed upstream step label. It is display metadata only and
/// never authorizes navigation or a setting change.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeFeatureSurface {
    AdvertisingPrivacy,
    AssistantRecommendations,
    Search,
    Launcher,
    AppMarket,
    Browser,
    ThemeStore,
    Video,
    DeviceManager,
    Music,
    Reading,
    LockScreenContent,
    WeatherCalendar,
    DownloadManager,
    GameCenter,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeStepMetadataStatus {
    SurfaceLabelOnly,
    SemanticsReviewed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeStepExecutionStatus {
    Unsupported,
    Executable,
}

/// Coverage of statically extracted source facts. `Partial` never means an action was migrated.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeSourceEvidenceStatus {
    Partial,
    #[default]
    Unsupported,
    Complete,
}

/// Source metadata fields that remain incomplete or are not safe to interpret as an action.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeSourceEvidenceGap {
    PageLabelsIncomplete,
    NavigationLabelsIncomplete,
    PageTitlesUnverified,
    ActivityOwnerUnverified,
    TargetSetIncomplete,
    ProtectionSetIncomplete,
    BranchSemanticsUnmapped,
    MatchModeUnverified,
    DiagnosticSemanticsUnmapped,
    ControlRowBindingUnverified,
    ProtectionSnapshotNotImplemented,
    MutationSemanticsUnmapped,
    RollbackNotImplemented,
    PostWriteReadbackNotImplemented,
}

/// Text matching explicitly observed in a fixed source step. This is descriptive metadata only.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeSourceMatchMode {
    Exact,
    Substring,
    Prefix,
    Dynamic,
    Unknown,
}

/// Bounded, non-executable evidence copied from one pinned upstream step's source text.
///
/// The line range is relative to `AndroidRecipeMetadata::source_file`. Captured conditions and
/// labels are provenance for review only; they do not prove a device page, authorize a control,
/// or replace the upstream branch/action semantics.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeSourceEvidence {
    #[serde(default)]
    pub status: AndroidRecipeSourceEvidenceStatus,
    #[serde(default)]
    pub source_line_start: usize,
    #[serde(default)]
    pub source_line_end: usize,
    #[serde(default)]
    pub page_labels: Vec<String>,
    #[serde(default)]
    pub navigation_labels: Vec<String>,
    #[serde(default)]
    pub page_titles: Vec<String>,
    #[serde(default)]
    pub activity_owners: Vec<String>,
    #[serde(default)]
    pub only_labels: Vec<String>,
    #[serde(default)]
    pub target_labels: Vec<String>,
    #[serde(default)]
    pub protected_labels: Vec<String>,
    #[serde(default)]
    pub condition_branches: Vec<String>,
    #[serde(default)]
    pub match_modes: Vec<AndroidRecipeSourceMatchMode>,
    #[serde(default)]
    pub diagnostic_rules: Vec<String>,
    #[serde(default)]
    pub unsupported: Vec<AndroidRecipeSourceEvidenceGap>,
}

impl AndroidRecipeSourceEvidence {
    fn has_source_facts(&self) -> bool {
        !self.page_labels.is_empty()
            || !self.navigation_labels.is_empty()
            || !self.page_titles.is_empty()
            || !self.activity_owners.is_empty()
            || !self.only_labels.is_empty()
            || !self.target_labels.is_empty()
            || !self.protected_labels.is_empty()
            || !self.condition_branches.is_empty()
            || self
                .match_modes
                .iter()
                .any(|mode| *mode != AndroidRecipeSourceMatchMode::Unknown)
            || !self.diagnostic_rules.is_empty()
    }
}

/// Static source-label coverage. A mapped surface is not an executable action or an assertion
/// about the current OEM page.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeStepSemantics {
    pub source_step: String,
    pub surface: AndroidRecipeFeatureSurface,
    pub metadata_status: AndroidRecipeStepMetadataStatus,
    pub execution_status: AndroidRecipeStepExecutionStatus,
    /// Additive for schema v2: older catalogs deserialize to empty/unsupported evidence.
    #[serde(default)]
    pub source_evidence: AndroidRecipeSourceEvidence,
}

/// Catalog and recipe migration gates. Catalog gates cover shared executor safety; recipe gates
/// cover source-specific semantics that can be reviewed independently.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeMigrationGate {
    SourceActionBodyNotTranslated,
    ConditionalBranchesNotMapped,
    ActivityOwnerUnverified,
    ControlRowBindingUnverified,
    ProtectionSnapshotNotImplemented,
    #[serde(alias = "reverse_toggle_semantics_not_mapped")]
    PerRecipeToggleSemanticsNotMapped,
    SingleSelectionSemanticsNotMapped,
    PerStepRollbackNotImplemented,
    PostWriteReadbackNotImplemented,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeMetadata {
    pub id: String,
    pub brand_family: String,
    #[serde(default)]
    pub models: Vec<String>,
    /// Constraints are alternatives: matching any source prefix is compatible.
    #[serde(default)]
    pub build_constraints: Vec<AndroidBuildConstraint>,
    pub source_revision: String,
    /// Used only to preserve the upstream preference for a broad, fixed reference recipe.
    #[serde(default)]
    pub reference_priority: Option<u16>,
    /// Count of top-level recipe steps, used when selecting a same-version reference.
    #[serde(default)]
    pub step_count: usize,
    /// Relative upstream path is provenance only; Rust never loads or executes this file.
    pub source_file: String,
    /// Upstream step labels retained for migration coverage and diagnostics.
    #[serde(default)]
    pub source_steps: Vec<String>,
    /// One safe, typed metadata mapping for each source label, in source order.
    #[serde(default)]
    pub source_step_semantics: Vec<AndroidRecipeStepSemantics>,
    #[serde(default)]
    pub implementation_status: AndroidRecipeImplementationStatus,
    /// Source-specific blockers. Shared executor blockers remain on the catalog.
    #[serde(default)]
    pub migration_gates: Vec<AndroidRecipeMigrationGate>,
    /// Closed Rust action data. Diagnostic-only entries must keep this empty.
    #[serde(default)]
    pub actions: Vec<AndroidRecipeAction>,
}

impl AndroidRecipeMetadata {
    pub(crate) fn validate_for_execution(
        &self,
        shared_migration_gates: &[AndroidRecipeMigrationGate],
    ) -> Result<(), String> {
        validate_recipe_metadata(
            self,
            &self.source_revision,
            ANDROID_RECIPE_CATALOG_SCHEMA_VERSION,
            shared_migration_gates,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecipeImplementationStatus {
    #[default]
    DiagnosticOnly,
    PartiallyMigrated,
    Executable,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidRecipeCatalog {
    pub schema_version: u32,
    pub source_revision: String,
    #[serde(default)]
    pub migration_gates: Vec<AndroidRecipeMigrationGate>,
    pub recipes: Vec<AndroidRecipeMetadata>,
}

impl AndroidRecipeCatalog {
    pub fn parse(json: &str) -> Result<Self, String> {
        if json.len() > MAX_RECIPE_CATALOG_BYTES {
            return Err("Android 机型配方目录超过大小限制。".to_owned());
        }
        let catalog: Self =
            serde_json::from_str(json).map_err(|_| "Android 机型配方目录格式无效。".to_owned())?;
        catalog.validate()?;
        Ok(catalog)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.schema_version,
            LEGACY_ANDROID_RECIPE_CATALOG_SCHEMA_VERSION
                | ANDROID_RECIPE_CATALOG_SCHEMA_VERSION_V2
                | PREVIOUS_ANDROID_RECIPE_CATALOG_SCHEMA_VERSION
                | ANDROID_RECIPE_CATALOG_SCHEMA_VERSION
        ) || !is_git_revision(&self.source_revision)
            || self.recipes.is_empty()
            || self.recipes.len() > MAX_ANDROID_RECIPES
        {
            return Err("Android 机型配方目录版本或来源无效。".to_owned());
        }

        if self.schema_version >= ANDROID_RECIPE_CATALOG_SCHEMA_VERSION {
            let gates: HashSet<AndroidRecipeMigrationGate> =
                self.migration_gates.iter().copied().collect();
            if gates.len() != self.migration_gates.len()
                || gates.len() != SHARED_ANDROID_RECIPE_EXECUTION_GATES.len()
                || self
                    .migration_gates
                    .iter()
                    .any(|gate| !SHARED_ANDROID_RECIPE_EXECUTION_GATES.contains(gate))
                || SHARED_ANDROID_RECIPE_EXECUTION_GATES
                    .iter()
                    .any(|required| !gates.contains(required))
            {
                return Err("Android 配方目录包含无效或重复的共享执行门槛。".to_owned());
            }
        } else if self.schema_version >= ANDROID_RECIPE_CATALOG_SCHEMA_VERSION_V2 {
            let gates: HashSet<AndroidRecipeMigrationGate> =
                self.migration_gates.iter().copied().collect();
            if gates.len() != self.migration_gates.len()
                || gates.len() != REQUIRED_ANDROID_RECIPE_MIGRATION_GATES.len()
                || REQUIRED_ANDROID_RECIPE_MIGRATION_GATES
                    .iter()
                    .any(|required| !gates.contains(required))
                || self.recipes.iter().any(|recipe| {
                    recipe.implementation_status
                        != AndroidRecipeImplementationStatus::DiagnosticOnly
                        || !recipe.actions.is_empty()
                        || !recipe.migration_gates.is_empty()
                })
            {
                return Err(
                    "Android 配方语义映射仍有未满足的全局门槛；目录必须保持诊断态。".to_owned(),
                );
            }
        } else if !self.migration_gates.is_empty() {
            return Err("旧版 Android 配方目录不能声明新的迁移门槛。".to_owned());
        }

        let mut ids = HashSet::new();
        let mut source_files = HashSet::new();
        for recipe in &self.recipes {
            validate_recipe_metadata(
                recipe,
                &self.source_revision,
                self.schema_version,
                &self.migration_gates,
            )?;
            if !ids.insert(recipe.id.to_ascii_lowercase()) {
                return Err("Android 机型配方目录包含重复 ID。".to_owned());
            }
            if !source_files.insert(recipe.source_file.to_ascii_lowercase()) {
                return Err("Android 机型配方目录包含重复来源文件。".to_owned());
            }
        }
        Ok(())
    }
}

pub const ANDROID_RECIPE_CATALOG_SCHEMA_VERSION: u32 = 4;
pub(crate) const MAX_ANDROID_RECIPE_PROTECTED_TERMS: usize = 32;
const PREVIOUS_ANDROID_RECIPE_CATALOG_SCHEMA_VERSION: u32 = 3;
const ANDROID_RECIPE_CATALOG_SCHEMA_VERSION_V2: u32 = 2;
const LEGACY_ANDROID_RECIPE_CATALOG_SCHEMA_VERSION: u32 = 1;
const MAX_RECIPE_CATALOG_BYTES: usize = 2 * 1024 * 1024;
const MAX_ANDROID_RECIPES: usize = 64;
const MAX_RECIPE_SOURCE_STEPS: usize = 32;
const MAX_RECIPE_ACTIONS: usize = 256;
// One pinned source currently defines 36 exact service labels; retain bounded headroom for it.
const MAX_RECIPE_EVIDENCE_VALUES: usize = 64;
const MAX_RECIPE_EVIDENCE_TEXT_BYTES: usize = 512;
const MAX_RECIPE_SOURCE_LINE: usize = 100_000;
const REQUIRED_ANDROID_RECIPE_MIGRATION_GATES: [AndroidRecipeMigrationGate; 9] = [
    AndroidRecipeMigrationGate::SourceActionBodyNotTranslated,
    AndroidRecipeMigrationGate::ConditionalBranchesNotMapped,
    AndroidRecipeMigrationGate::ActivityOwnerUnverified,
    AndroidRecipeMigrationGate::ControlRowBindingUnverified,
    AndroidRecipeMigrationGate::ProtectionSnapshotNotImplemented,
    AndroidRecipeMigrationGate::PerRecipeToggleSemanticsNotMapped,
    AndroidRecipeMigrationGate::SingleSelectionSemanticsNotMapped,
    AndroidRecipeMigrationGate::PerStepRollbackNotImplemented,
    AndroidRecipeMigrationGate::PostWriteReadbackNotImplemented,
];
const SHARED_ANDROID_RECIPE_EXECUTION_GATES: [AndroidRecipeMigrationGate; 3] = [
    AndroidRecipeMigrationGate::ProtectionSnapshotNotImplemented,
    AndroidRecipeMigrationGate::PerStepRollbackNotImplemented,
    AndroidRecipeMigrationGate::PostWriteReadbackNotImplemented,
];
const PER_RECIPE_ANDROID_RECIPE_MIGRATION_GATES: [AndroidRecipeMigrationGate; 6] = [
    AndroidRecipeMigrationGate::SourceActionBodyNotTranslated,
    AndroidRecipeMigrationGate::ConditionalBranchesNotMapped,
    AndroidRecipeMigrationGate::ActivityOwnerUnverified,
    AndroidRecipeMigrationGate::ControlRowBindingUnverified,
    AndroidRecipeMigrationGate::PerRecipeToggleSemanticsNotMapped,
    AndroidRecipeMigrationGate::SingleSelectionSemanticsNotMapped,
];

fn validate_recipe_metadata(
    recipe: &AndroidRecipeMetadata,
    catalog_revision: &str,
    schema_version: u32,
    shared_migration_gates: &[AndroidRecipeMigrationGate],
) -> Result<(), String> {
    if schema_version >= ANDROID_RECIPE_CATALOG_SCHEMA_VERSION {
        let shared_gates: HashSet<AndroidRecipeMigrationGate> =
            shared_migration_gates.iter().copied().collect();
        if shared_gates.len() != SHARED_ANDROID_RECIPE_EXECUTION_GATES.len()
            || shared_migration_gates.len() != SHARED_ANDROID_RECIPE_EXECUTION_GATES.len()
            || SHARED_ANDROID_RECIPE_EXECUTION_GATES
                .iter()
                .any(|required| !shared_gates.contains(required))
        {
            return Err("Android 配方 v4 必须保留全部共享执行门槛。".to_owned());
        }
    }
    if recipe.id.is_empty()
        || recipe.id.len() > 128
        || !recipe
            .id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        || !matches!(
            recipe.brand_family.as_str(),
            "oppo" | "honor" | "xiaomi" | "vivo" | "meizu"
        )
        || recipe.source_revision != catalog_revision
        || !is_git_revision(&recipe.source_revision)
        || !is_safe_source_file(&recipe.source_file)
        || recipe.models.len() > 16
        || recipe.build_constraints.len() > 4
        || recipe.source_steps.len() > MAX_RECIPE_SOURCE_STEPS
        || (schema_version >= ANDROID_RECIPE_CATALOG_SCHEMA_VERSION_V2
            && recipe.source_step_semantics.len() != recipe.source_steps.len())
        || (schema_version == LEGACY_ANDROID_RECIPE_CATALOG_SCHEMA_VERSION
            && !recipe.source_step_semantics.is_empty())
        || recipe.step_count != recipe.source_steps.len()
        || recipe.actions.len() > MAX_RECIPE_ACTIONS
    {
        return Err("Android 机型配方元数据无效。".to_owned());
    }

    if schema_version >= ANDROID_RECIPE_CATALOG_SCHEMA_VERSION {
        let gates: HashSet<AndroidRecipeMigrationGate> =
            recipe.migration_gates.iter().copied().collect();
        if gates.len() != recipe.migration_gates.len()
            || recipe
                .migration_gates
                .iter()
                .any(|gate| !PER_RECIPE_ANDROID_RECIPE_MIGRATION_GATES.contains(gate))
        {
            return Err("Android 机型配方包含无效或重复的逐配方门槛。".to_owned());
        }
    } else if !recipe.migration_gates.is_empty() {
        return Err("旧版 Android 配方目录不能声明逐配方迁移门槛。".to_owned());
    }

    for model in &recipe.models {
        if model.trim().is_empty() || model.len() > 80 || has_line_break_or_nul(model) {
            return Err("Android 机型配方型号字段无效。".to_owned());
        }
    }
    for constraint in &recipe.build_constraints {
        if constraint.prefix.trim().is_empty()
            || constraint.prefix.len() > 256
            || has_line_break_or_nul(&constraint.prefix)
        {
            return Err("Android 机型配方版本条件无效。".to_owned());
        }
    }
    let mut step_names = HashSet::new();
    for step in &recipe.source_steps {
        if step.trim().is_empty()
            || step.len() > 96
            || has_line_break_or_nul(step)
            || !step_names.insert(step.to_lowercase())
        {
            return Err("Android 机型配方步骤清单无效。".to_owned());
        }
    }
    for (source_step, semantics) in recipe
        .source_steps
        .iter()
        .zip(&recipe.source_step_semantics)
    {
        if semantics.source_step != *source_step
            || (schema_version < ANDROID_RECIPE_CATALOG_SCHEMA_VERSION
                && (semantics.metadata_status != AndroidRecipeStepMetadataStatus::SurfaceLabelOnly
                    || semantics.execution_status != AndroidRecipeStepExecutionStatus::Unsupported))
            || (semantics.execution_status == AndroidRecipeStepExecutionStatus::Executable
                && semantics.metadata_status != AndroidRecipeStepMetadataStatus::SemanticsReviewed)
        {
            return Err("Android 配方步骤语义顺序或审核状态无效。".to_owned());
        }
        validate_source_evidence(&semantics.source_evidence)?;
    }
    let step_execution: HashMap<String, &AndroidRecipeStepSemantics> = recipe
        .source_step_semantics
        .iter()
        .map(|semantics| (semantics.source_step.to_lowercase(), semantics))
        .collect();
    let mut action_steps = HashSet::new();
    for action in &recipe.actions {
        validate_recipe_action(action, &step_names)?;
        let source_step = recipe_action_source_step(action);
        let semantics = step_execution
            .get(&source_step.to_lowercase())
            .ok_or_else(|| "Android 配方动作缺少对应的步骤语义。".to_owned())?;
        if semantics.execution_status != AndroidRecipeStepExecutionStatus::Executable
            || semantics.source_evidence.status != AndroidRecipeSourceEvidenceStatus::Complete
            || !semantics.source_evidence.unsupported.is_empty()
        {
            return Err("Android 配方动作必须对应完整审查且明确可执行的来源步骤。".to_owned());
        }
        match action {
            AndroidRecipeAction::StartActivity { page_identity, .. } => {
                if !navigation_page_identity_matches_source_evidence(
                    page_identity,
                    &semantics.source_evidence,
                ) {
                    return Err(
                        "Android Activity 启动目标必须与固定来源中的 Activity 和精确标题证据一致。"
                            .to_owned(),
                    );
                }
            }
            AndroidRecipeAction::SetUiToggle {
                page_identity: Some(identity),
                ..
            } => {
                if !page_identity_matches_source_evidence(identity, &semantics.source_evidence) {
                    return Err(
                        "Android UI 开关页面身份必须与固定来源中的 Activity 和精确标题证据一致。"
                            .to_owned(),
                    );
                }
            }
            AndroidRecipeAction::NavigateToPage {
                labels,
                source_page_identity,
                target_page_identity,
                ..
            } => {
                if labels.len() != 1
                    || semantics
                        .source_evidence
                        .navigation_labels
                        .iter()
                        .filter(|evidence_label| evidence_label.as_str() == labels[0])
                        .count()
                        != 1
                    || !navigation_page_identity_matches_source_evidence(
                        source_page_identity,
                        &semantics.source_evidence,
                    )
                    || !navigation_page_identity_matches_source_evidence(
                        target_page_identity,
                        &semantics.source_evidence,
                    )
                {
                    return Err(
                        "Android 导航源/目标页面身份必须与固定来源中的 Activity 和精确标题证据一致。"
                            .to_owned(),
                    );
                }
            }
            _ => {}
        }
        action_steps.insert(source_step.to_lowercase());
    }
    for semantics in &recipe.source_step_semantics {
        let has_action = action_steps.contains(&semantics.source_step.to_lowercase());
        if (semantics.execution_status == AndroidRecipeStepExecutionStatus::Executable)
            != has_action
        {
            return Err("Android 配方可执行步骤与受限 Rust 动作映射不一致。".to_owned());
        }
    }
    if recipe.implementation_status == AndroidRecipeImplementationStatus::DiagnosticOnly
        && (!recipe.actions.is_empty()
            || recipe.source_step_semantics.iter().any(|semantics| {
                semantics.metadata_status != AndroidRecipeStepMetadataStatus::SurfaceLabelOnly
                    || semantics.execution_status != AndroidRecipeStepExecutionStatus::Unsupported
            }))
    {
        return Err("仅诊断配方不能包含可执行动作。".to_owned());
    }
    if recipe.implementation_status != AndroidRecipeImplementationStatus::DiagnosticOnly
        && recipe.actions.is_empty()
    {
        return Err("部分迁移或可执行配方必须包含受限 Rust 动作。".to_owned());
    }
    if recipe.implementation_status == AndroidRecipeImplementationStatus::Executable
        && (!recipe.migration_gates.is_empty()
            || !shared_migration_gates.is_empty()
            || recipe.build_constraints.is_empty()
            || recipe.source_steps.len() != action_steps.len()
            || recipe.actions.iter().any(|action| {
                matches!(
                    action,
                    AndroidRecipeAction::SetUiToggle {
                        page_identity: None,
                        ..
                    }
                )
            })
            || recipe.source_step_semantics.iter().any(|semantics| {
                semantics.execution_status != AndroidRecipeStepExecutionStatus::Executable
                    || semantics.source_evidence.status
                        != AndroidRecipeSourceEvidenceStatus::Complete
                    || !semantics.source_evidence.unsupported.is_empty()
            }))
    {
        return Err(
            "可执行 Android 配方必须解除所有门槛、匹配明确版本并完整映射来源步骤。".to_owned(),
        );
    }
    if recipe.implementation_status == AndroidRecipeImplementationStatus::PartiallyMigrated
        && recipe.migration_gates.is_empty()
        && recipe.source_step_semantics.iter().all(|semantics| {
            semantics.execution_status == AndroidRecipeStepExecutionStatus::Executable
                && semantics.source_evidence.status == AndroidRecipeSourceEvidenceStatus::Complete
                && semantics.source_evidence.unsupported.is_empty()
        })
    {
        return Err("全量来源步骤均已完成映射时，配方不能标记为部分迁移。".to_owned());
    }
    Ok(())
}

fn page_identity_matches_source_evidence(
    identity: &AndroidRecipePageIdentity,
    evidence: &AndroidRecipeSourceEvidence,
) -> bool {
    let owners = &evidence.activity_owners;
    let page_title_matches = evidence
        .page_titles
        .iter()
        .filter(|title| title.as_str() == identity.title)
        .count();
    owners.len() == 2
        && owners[0].as_str() == identity.owner_package
        && owners[1].as_str() == identity.owner_component
        && page_title_matches == 1
}

fn navigation_page_identity_matches_source_evidence(
    identity: &AndroidRecipePageIdentity,
    evidence: &AndroidRecipeSourceEvidence,
) -> bool {
    let owner_matches = evidence
        .activity_owners
        .chunks_exact(2)
        .filter(|owner| {
            owner[0].as_str() == identity.owner_package
                && owner[1].as_str() == identity.owner_component
        })
        .count()
        == 1;
    let title_matches = evidence
        .page_titles
        .iter()
        .filter(|title| title.as_str() == identity.title)
        .count()
        == 1;
    evidence.activity_owners.len() % 2 == 0 && owner_matches && title_matches
}

fn activity_component_belongs_to_package(package: &str, component: &str) -> bool {
    (component.starts_with('.') && component.len() > 1)
        || component
            .strip_prefix(package)
            .is_some_and(|suffix| suffix.starts_with('.') && suffix.len() > 1)
}

fn recipe_action_source_step(action: &AndroidRecipeAction) -> &str {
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

fn validate_source_evidence(evidence: &AndroidRecipeSourceEvidence) -> Result<(), String> {
    if (evidence.source_line_start == 0) != (evidence.source_line_end == 0)
        || evidence.source_line_start > evidence.source_line_end
        || evidence.source_line_end > MAX_RECIPE_SOURCE_LINE
        || evidence.unsupported.len() > 16
    {
        return Err("Android 配方来源证据行号或未映射项无效。".to_owned());
    }

    let mut gaps = HashSet::new();
    if evidence.unsupported.iter().any(|gap| !gaps.insert(*gap)) {
        return Err("Android 配方来源证据包含重复未映射项。".to_owned());
    }

    let fields = [
        &evidence.page_labels,
        &evidence.navigation_labels,
        &evidence.page_titles,
        &evidence.activity_owners,
        &evidence.only_labels,
        &evidence.target_labels,
        &evidence.protected_labels,
        &evidence.condition_branches,
        &evidence.diagnostic_rules,
    ];
    for values in fields {
        if values.len() > MAX_RECIPE_EVIDENCE_VALUES {
            return Err("Android 配方来源证据条目超过限制。".to_owned());
        }
        for value in values {
            validate_bounded_text(value, MAX_RECIPE_EVIDENCE_TEXT_BYTES, false)?;
        }
    }
    if evidence.match_modes.len() > MAX_RECIPE_EVIDENCE_VALUES {
        return Err("Android 配方来源匹配类型超过限制。".to_owned());
    }

    match evidence.status {
        AndroidRecipeSourceEvidenceStatus::Unsupported if evidence.has_source_facts() => {
            Err("含有来源事实的 Android 配方步骤不能标记为完全不支持。".to_owned())
        }
        AndroidRecipeSourceEvidenceStatus::Complete
            if !evidence.has_source_facts() || !evidence.unsupported.is_empty() =>
        {
            Err("完整来源证据必须包含审核事实且没有未解决缺口。".to_owned())
        }
        AndroidRecipeSourceEvidenceStatus::Partial
            if !evidence.has_source_facts()
                || evidence.unsupported.len() < 5
                || ![
                    AndroidRecipeSourceEvidenceGap::BranchSemanticsUnmapped,
                    AndroidRecipeSourceEvidenceGap::ControlRowBindingUnverified,
                    AndroidRecipeSourceEvidenceGap::ProtectionSnapshotNotImplemented,
                    AndroidRecipeSourceEvidenceGap::MutationSemanticsUnmapped,
                    AndroidRecipeSourceEvidenceGap::RollbackNotImplemented,
                    AndroidRecipeSourceEvidenceGap::PostWriteReadbackNotImplemented,
                ]
                .iter()
                .all(|required| gaps.contains(required)) =>
        {
            Err("Android 配方来源证据必须保留未解锁的控制流和写入安全门槛。".to_owned())
        }
        _ => Ok(()),
    }
}

fn validate_recipe_action(
    action: &AndroidRecipeAction,
    source_steps: &HashSet<String>,
) -> Result<(), String> {
    let step_id = match action {
        AndroidRecipeAction::StartActivity { step_id, .. }
        | AndroidRecipeAction::NavigateToPage { step_id, .. }
        | AndroidRecipeAction::WaitForPage { step_id, .. }
        | AndroidRecipeAction::SetUiToggle { step_id, .. }
        | AndroidRecipeAction::SetNotificationChannel { step_id, .. }
        | AndroidRecipeAction::SetPackageSuspended { step_id, .. }
        | AndroidRecipeAction::SetQuickAppService { step_id, .. }
        | AndroidRecipeAction::ReturnHome { step_id } => step_id,
    };
    if !source_steps.contains(&step_id.to_lowercase()) {
        return Err("Android 配方动作引用了未知来源步骤。".to_owned());
    }

    match action {
        AndroidRecipeAction::StartActivity { page_identity, .. } => {
            page_identity.expectation()?;
            if !activity_component_belongs_to_package(
                &page_identity.owner_package,
                &page_identity.owner_component,
            ) {
                return Err("Android Activity 启动组件必须属于固定目标包。".to_owned());
            }
            Ok(())
        }
        AndroidRecipeAction::NavigateToPage {
            labels,
            source_page_identity,
            target_page_identity,
            ..
        } => {
            validate_labels(labels)?;
            if labels.len() != 1 {
                return Err("当前只支持单跳 Android 页面导航。".to_owned());
            }
            source_page_identity.expectation()?;
            target_page_identity.expectation()?;
            if source_page_identity.owner_package != target_page_identity.owner_package
                || source_page_identity == target_page_identity
            {
                return Err("Android 单跳导航必须绑定同一应用内不同的固定源/目标页面。".to_owned());
            }
            Ok(())
        }
        AndroidRecipeAction::WaitForPage {
            expected_titles,
            timeout_seconds,
            page_identity,
            ..
        } => {
            validate_labels(expected_titles)?;
            if *timeout_seconds == 0 || *timeout_seconds > 120 {
                return Err("Android 配方页面等待时限无效。".to_owned());
            }
            if let Some(identity) = page_identity {
                identity.expectation()?;
                if expected_titles.len() != 1 || expected_titles[0] != identity.title {
                    return Err(
                        "Android 配方页面等待必须使用与固定页面身份相同的唯一标题。".to_owned()
                    );
                }
            }
            Ok(())
        }
        AndroidRecipeAction::SetUiToggle {
            intent,
            page,
            page_identity,
            target_text,
            protected_terms,
            impact,
            ..
        } => {
            validate_labels(page)?;
            if let Some(page_identity) = page_identity {
                page_identity.expectation()?;
            }
            validate_bounded_text(target_text, 128, false)?;
            if AndroidUiToggleIntent::from_source_label(target_text) != Some(*intent) {
                return Err(
                    "Android 配方 UI 开关方向与上游保护规则不一致；该步骤必须保持诊断态。"
                        .to_owned(),
                );
            }
            if protected_terms.len() > MAX_ANDROID_RECIPE_PROTECTED_TERMS {
                return Err("Android 配方保护词数量超过限制。".to_owned());
            }
            for term in protected_terms {
                validate_bounded_text(term, 96, false)?;
            }
            validate_action_impact(impact)
        }
        AndroidRecipeAction::SetNotificationChannel {
            package_name,
            channel_id,
            impact,
            ..
        } => {
            if !is_android_package_name(package_name) {
                return Err("Android 配方通知渠道包名无效。".to_owned());
            }
            validate_bounded_text(channel_id, 128, false)?;
            validate_action_impact(impact)
        }
        AndroidRecipeAction::SetPackageSuspended {
            package_name,
            impact,
            ..
        } => {
            if !is_android_package_name(package_name) {
                return Err("Android 配方挂起包名无效。".to_owned());
            }
            validate_action_impact(impact)
        }
        AndroidRecipeAction::SetQuickAppService {
            setting_key,
            impact,
            ..
        } => {
            if setting_key != "switch_quick_app_service" {
                return Err("Android 配方快应用设置键无效。".to_owned());
            }
            validate_action_impact(impact)
        }
        AndroidRecipeAction::ReturnHome { .. } => Ok(()),
    }
}

fn validate_labels(labels: &[String]) -> Result<(), String> {
    if labels.is_empty() || labels.len() > 24 {
        return Err("Android 配方页面标签数量无效。".to_owned());
    }
    for label in labels {
        validate_bounded_text(label, 128, false)?;
    }
    Ok(())
}

fn validate_action_impact(impact: &AndroidActionImpact) -> Result<(), String> {
    validate_bounded_text(&impact.target, 256, false)?;
    validate_bounded_text(&impact.explanation, 1024, false)?;
    validate_bounded_text(&impact.confirmation_text, 256, false)
}

fn validate_bounded_text(value: &str, max_bytes: usize, allow_empty: bool) -> Result<(), String> {
    if value.len() > max_bytes
        || (!allow_empty && value.trim().is_empty())
        || has_line_break_or_nul(value)
    {
        return Err("Android 配方文本字段无效或超过长度限制。".to_owned());
    }
    Ok(())
}

fn is_android_package_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn is_git_revision(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn has_line_break_or_nul(value: &str) -> bool {
    value
        .chars()
        .any(|character| matches!(character, '\r' | '\n' | '\0'))
}

fn is_safe_source_file(value: &str) -> bool {
    if value.len() > 240
        || value
            .chars()
            .any(|character| matches!(character, '\\' | ':' | '\0'))
        || has_line_break_or_nul(value)
        || value.starts_with('/')
    {
        return false;
    }
    let mut parts = value.split('/');
    let (Some(root), Some(directory), Some(file), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    root == "recipes"
        && !directory.is_empty()
        && directory != "."
        && directory != ".."
        && (file == "recipe.py" || (file.starts_with("recipe_") && file.ends_with(".py")))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidBuildMatch {
    Unspecified,
    Matched,
    Mismatch,
    DeviceVersionUnavailable,
}

impl AndroidBuildMatch {
    pub fn is_compatible(self) -> bool {
        self == Self::Matched
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidRecipeMatchKind {
    ExactModel,
    SameBrandFallback,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidRecipeSelection {
    pub match_kind: AndroidRecipeMatchKind,
    pub recipe: Option<AndroidRecipeMetadata>,
    pub build_match: AndroidBuildMatch,
    /// Shared execution blockers copied from the validated catalog into the selected plan.
    pub shared_migration_gates: Vec<AndroidRecipeMigrationGate>,
    /// Same-brand or build-mismatched recipes must run in safe mode.
    pub safe_mode: bool,
    pub explanation: String,
}

impl AndroidRecipeSelection {
    fn unsupported(explanation: impl Into<String>) -> Self {
        Self {
            match_kind: AndroidRecipeMatchKind::Unsupported,
            recipe: None,
            build_match: AndroidBuildMatch::DeviceVersionUnavailable,
            shared_migration_gates: Vec::new(),
            safe_mode: true,
            explanation: explanation.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidRecoveryDataType {
    None,
    UiToggleState,
    NotificationChannelState,
    PackageSuspensionState,
    QuickAppServiceSetting,
    ManualRecoveryRequired,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidActionImpact {
    pub target: String,
    pub explanation: String,
    pub confirmation_text: String,
    pub recovery_data_type: AndroidRecoveryDataType,
}

/// Direction of an upstream UI toggle, derived from its fixed label semantics.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidUiToggleIntent {
    DisableFeature,
    EnableProtection,
}

impl AndroidUiToggleIntent {
    /// Mirrors the pinned upstream `want_state`: negative-prefixed ad/privacy protections are
    /// enabled, ordinary features are disabled, and ambiguous negative labels are unsupported.
    pub fn from_source_label(label: &str) -> Option<Self> {
        const NEGATIVE_PREFIXES: [&str; 13] = [
            "防止",
            "限制",
            "阻止",
            "禁止",
            "拒绝",
            "不允许",
            "屏蔽",
            "关闭",
            "停用",
            "不接收",
            "不显示",
            "不推送",
            "停止",
        ];
        const AD_OR_RECOMMENDATION_WORDS: [&str; 11] = [
            "广告",
            "跟踪",
            "追踪",
            "推荐",
            "个性化",
            "营销",
            "资讯",
            "热搜",
            "热点",
            "定向",
            "画像",
        ];

        if NEGATIVE_PREFIXES
            .iter()
            .any(|prefix| label.starts_with(prefix))
        {
            return AD_OR_RECOMMENDATION_WORDS
                .iter()
                .any(|word| label.contains(word))
                .then_some(Self::EnableProtection);
        }
        Some(Self::DisableFeature)
    }

    pub fn target_enabled(self) -> bool {
        matches!(self, Self::EnableProtection)
    }
}

fn deserialize_ui_toggle_intent<'de, D>(deserializer: D) -> Result<AndroidUiToggleIntent, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct IntentVisitor;

    impl<'de> Visitor<'de> for IntentVisitor {
        type Value = AndroidUiToggleIntent;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a typed toggle intent or a legacy boolean state")
        }

        fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(if value {
                AndroidUiToggleIntent::EnableProtection
            } else {
                AndroidUiToggleIntent::DisableFeature
            })
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            match value {
                "disable_feature" => Ok(AndroidUiToggleIntent::DisableFeature),
                "enable_protection" => Ok(AndroidUiToggleIntent::EnableProtection),
                _ => Err(E::custom("unknown Android UI toggle intent")),
            }
        }
    }

    deserializer.deserialize_any(IntentVisitor)
}

/// Closed, data-only action vocabulary. Recipe data cannot supply shell commands or code.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, tag = "action", rename_all = "snake_case")]
pub enum AndroidRecipeAction {
    StartActivity {
        step_id: String,
        page_identity: AndroidRecipePageIdentity,
    },
    NavigateToPage {
        step_id: String,
        labels: Vec<String>,
        source_page_identity: AndroidRecipePageIdentity,
        target_page_identity: AndroidRecipePageIdentity,
    },
    WaitForPage {
        step_id: String,
        expected_titles: Vec<String>,
        timeout_seconds: u8,
        /// Optional only for older, non-executable drafts. Missing identity can never succeed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page_identity: Option<AndroidRecipePageIdentity>,
    },
    SetUiToggle {
        step_id: String,
        page: Vec<String>,
        /// Absent only in non-executable drafts; executable recipes require exact owner/title.
        #[serde(default)]
        page_identity: Option<AndroidRecipePageIdentity>,
        target_text: String,
        #[serde(
            alias = "desiredEnabled",
            deserialize_with = "deserialize_ui_toggle_intent"
        )]
        intent: AndroidUiToggleIntent,
        protected_terms: Vec<String>,
        impact: AndroidActionImpact,
    },
    SetNotificationChannel {
        step_id: String,
        package_name: String,
        channel_id: String,
        desired_enabled: bool,
        impact: AndroidActionImpact,
    },
    SetPackageSuspended {
        step_id: String,
        package_name: String,
        desired_suspended: bool,
        impact: AndroidActionImpact,
    },
    SetQuickAppService {
        step_id: String,
        setting_key: String,
        desired_enabled: bool,
        impact: AndroidActionImpact,
    },
    ReturnHome {
        step_id: String,
    },
}

impl AndroidRecipeAction {
    pub fn mutates_device(&self) -> bool {
        matches!(
            self,
            Self::SetUiToggle { .. }
                | Self::SetNotificationChannel { .. }
                | Self::SetPackageSuspended { .. }
                | Self::SetQuickAppService { .. }
        )
    }

    pub fn impact(&self) -> Option<&AndroidActionImpact> {
        match self {
            Self::SetUiToggle { impact, .. }
            | Self::SetNotificationChannel { impact, .. }
            | Self::SetPackageSuspended { impact, .. }
            | Self::SetQuickAppService { impact, .. } => Some(impact),
            Self::StartActivity { .. }
            | Self::NavigateToPage { .. }
            | Self::WaitForPage { .. }
            | Self::ReturnHome { .. } => None,
        }
    }
}

/// A preview bound to a selected device and one immutable recipe selection.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidActionPlan {
    pub device_serial: String,
    pub recipe_id: String,
    pub selection: AndroidRecipeSelection,
    pub actions: Vec<AndroidRecipeAction>,
    pub backup_required: bool,
}

impl fmt::Debug for AndroidActionPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidActionPlan")
            .field("device_serial", &"<redacted>")
            .field("recipe_id", &self.recipe_id)
            .field("selection", &self.selection)
            .field("actions", &self.actions)
            .field("backup_required", &self.backup_required)
            .finish()
    }
}

impl AndroidActionPlan {
    pub fn requires_confirmation(&self) -> bool {
        self.actions.iter().any(AndroidRecipeAction::mutates_device)
    }

    pub fn changed_targets(&self) -> impl Iterator<Item = &AndroidActionImpact> {
        self.actions.iter().filter_map(AndroidRecipeAction::impact)
    }
}

/// Selects a device-specific recipe without I/O. Build prefixes mirror the upstream matching
/// rules; same-brand fallback always remains safe-mode-only.
pub fn select_android_recipe(
    device: &AndroidDeviceInfo,
    catalog: &AndroidRecipeCatalog,
) -> AndroidRecipeSelection {
    let recipes = &catalog.recipes;
    if device.connection_state != crate::android_device::AndroidConnectionState::Device {
        return AndroidRecipeSelection::unsupported(
            "设备尚未处于可用连接状态；当前仅允许查看连接诊断。",
        );
    }
    let model = device.model.trim();
    if model.is_empty() {
        return AndroidRecipeSelection::unsupported("设备型号未读取到，不能选择机型配方。");
    }

    let mut exact: Vec<&AndroidRecipeMetadata> = recipes
        .iter()
        .filter(|recipe| recipe_matches_model(recipe, model))
        .collect();
    exact.sort_by(|left, right| {
        build_match_for(right, device)
            .is_compatible()
            .cmp(&build_match_for(left, device).is_compatible())
            .then_with(|| right.step_count.cmp(&left.step_count))
            .then_with(|| left.id.cmp(&right.id))
    });

    if let Some(recipe) = exact.first() {
        let build_match = build_match_for(recipe, device);
        return AndroidRecipeSelection {
            match_kind: AndroidRecipeMatchKind::ExactModel,
            recipe: Some((*recipe).clone()),
            build_match,
            shared_migration_gates: catalog.migration_gates.clone(),
            safe_mode: build_match != AndroidBuildMatch::Matched,
            explanation: if build_match == AndroidBuildMatch::Matched {
                "找到本型号配方；执行前仍需逐项预览并确认。".to_owned()
            } else {
                "找到本型号配方，但缺少明确匹配的系统版本；仅允许安全模式。".to_owned()
            },
        };
    }

    let family = normalize_brand_family(&device.brand);
    if family.is_empty() {
        return AndroidRecipeSelection::unsupported("没有匹配的机型配方，也无法识别设备品牌系列。");
    }

    let mut family_recipes: Vec<&AndroidRecipeMetadata> = recipes
        .iter()
        .filter(|recipe| normalize_brand_family(&recipe.brand_family) == family)
        .collect();
    if family_recipes.is_empty() {
        return AndroidRecipeSelection::unsupported("没有本型号或同品牌参考配方；只允许只读检查。");
    }
    family_recipes.sort_by(|left, right| {
        left.reference_priority
            .unwrap_or(u16::MAX)
            .cmp(&right.reference_priority.unwrap_or(u16::MAX))
            .then_with(|| left.id.cmp(&right.id))
    });

    let preferred = family_recipes
        .iter()
        .copied()
        .find(|recipe| recipe.reference_priority == Some(0))
        .unwrap_or(family_recipes[0]);
    let selected = if version_matches(preferred, device, &family) {
        preferred
    } else {
        let preferred_steps = preferred.step_count;
        family_recipes
            .iter()
            .copied()
            .filter(|recipe| {
                recipe.step_count >= preferred_steps && version_matches(recipe, device, &family)
            })
            .max_by(|left, right| {
                version_specificity(left, &family)
                    .cmp(&version_specificity(right, &family))
                    .then_with(|| right.id.cmp(&left.id))
            })
            .unwrap_or(preferred)
    };
    let build_match = build_match_for(selected, device);
    AndroidRecipeSelection {
        match_kind: AndroidRecipeMatchKind::SameBrandFallback,
        recipe: Some(selected.clone()),
        build_match,
        shared_migration_gates: catalog.migration_gates.clone(),
        safe_mode: true,
        explanation: if version_matches(selected, device, &family) {
            "没有本型号配方；找到同品牌参考配方，按安全模式运行并跳过不确定的步骤。".to_owned()
        } else {
            "没有本型号配方；同品牌参考配方版本不匹配，必须保持安全模式。".to_owned()
        },
    }
}

fn recipe_matches_model(recipe: &AndroidRecipeMetadata, model: &str) -> bool {
    recipe
        .models
        .iter()
        .any(|value| value.eq_ignore_ascii_case(model))
        || recipe
            .id
            .to_ascii_lowercase()
            .ends_with(&format!("-{}", model.to_ascii_lowercase()))
}

fn build_match_for(
    recipe: &AndroidRecipeMetadata,
    device: &AndroidDeviceInfo,
) -> AndroidBuildMatch {
    if recipe.build_constraints.is_empty() {
        return AndroidBuildMatch::Unspecified;
    }
    let mut observed = false;
    for constraint in &recipe.build_constraints {
        let value = match constraint.property {
            AndroidBuildProperty::DisplayId => &device.build,
            AndroidBuildProperty::VendorOsVersion => &device.vendor_os_version,
        };
        if !value.trim().is_empty() {
            observed = true;
            if value.starts_with(&constraint.prefix) {
                return AndroidBuildMatch::Matched;
            }
        }
    }
    if observed {
        AndroidBuildMatch::Mismatch
    } else {
        AndroidBuildMatch::DeviceVersionUnavailable
    }
}

fn version_matches(
    recipe: &AndroidRecipeMetadata,
    device: &AndroidDeviceInfo,
    family: &str,
) -> bool {
    let Some(recorded) = recipe
        .build_constraints
        .first()
        .map(|constraint| &constraint.prefix)
    else {
        return false;
    };
    let core = version_core(recorded, family);
    if core.is_empty() {
        return false;
    }
    [&device.build, &device.vendor_os_version]
        .iter()
        .any(|candidate| {
            !candidate.trim().is_empty() && version_core(candidate, family).starts_with(&core)
        })
}

fn version_specificity(recipe: &AndroidRecipeMetadata, family: &str) -> usize {
    recipe
        .build_constraints
        .first()
        .map(|constraint| version_core(&constraint.prefix, family).len())
        .unwrap_or_default()
}

fn version_core(value: &str, family: &str) -> String {
    let marker = match family {
        "oppo" => Some(VersionMarker::Character('_')),
        "vivo" => Some(VersionMarker::Sequence("_A_")),
        "honor" => Some(VersionMarker::Character(' ')),
        "meizu" => Some(VersionMarker::Sequence("Flyme")),
        _ => None,
    };
    let mut core = value.trim();
    match marker {
        Some(VersionMarker::Character(character)) => {
            let Some((_, suffix)) = core.split_once(character) else {
                return String::new();
            };
            core = suffix;
        }
        Some(VersionMarker::Sequence(sequence)) => {
            let Some((_, suffix)) = core.split_once(sequence) else {
                return String::new();
            };
            core = suffix;
        }
        None => {}
    }
    core.split_once('(')
        .map_or(core, |(prefix, _)| prefix)
        .trim()
        .to_owned()
}

enum VersionMarker {
    Character(char),
    Sequence(&'static str),
}

fn normalize_brand_family(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "oppo" | "oneplus" | "realme" => "oppo".to_owned(),
        "honor" | "荣耀" => "honor".to_owned(),
        "xiaomi" | "redmi" | "poco" | "小米" | "红米" => "xiaomi".to_owned(),
        "vivo" | "iqoo" => "vivo".to_owned(),
        "meizu" | "魅族" => "meizu".to_owned(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod page_identity_tests {
    use super::{page_identity_matches_source_evidence, AndroidRecipePageIdentity};
    use crate::android_recipe::AndroidRecipeSourceEvidence;

    fn identity() -> AndroidRecipePageIdentity {
        AndroidRecipePageIdentity {
            owner_package: "com.android.settings".to_owned(),
            owner_component: "com.android.settings.Settings$PrivacySettingsActivity".to_owned(),
            title: "隐私".to_owned(),
        }
    }

    #[test]
    fn recipe_page_identity_builds_an_exact_expectation() {
        let identity = identity();

        let expectation = identity.expectation().expect("valid fixed page identity");

        assert_eq!(expectation.owner_package(), "com.android.settings");
        assert_eq!(
            expectation.owner_component(),
            "com.android.settings.Settings$PrivacySettingsActivity"
        );
        assert_eq!(expectation.title(), "隐私");
    }

    #[test]
    fn recipe_page_identity_rejects_untrusted_activity_names() {
        let identity = AndroidRecipePageIdentity {
            owner_package: "com.android.settings".to_owned(),
            owner_component: "com.android.settings/.Settings; input keyevent 3".to_owned(),
            title: "隐私".to_owned(),
        };

        assert!(identity.expectation().is_err());
    }

    #[test]
    fn source_evidence_requires_one_ordered_owner_pair_and_unique_title() {
        let identity = identity();
        let valid = AndroidRecipeSourceEvidence {
            activity_owners: vec![
                "com.android.settings".to_owned(),
                "com.android.settings.Settings$PrivacySettingsActivity".to_owned(),
            ],
            page_titles: vec!["隐私".to_owned()],
            ..AndroidRecipeSourceEvidence::default()
        };
        assert!(page_identity_matches_source_evidence(&identity, &valid));

        let mismatched_owner_pair = AndroidRecipeSourceEvidence {
            activity_owners: vec![
                "com.android.settings".to_owned(),
                "com.android.settings.Settings$SecuritySettingsActivity".to_owned(),
                "com.android.systemui".to_owned(),
                "com.android.systemui.SettingsActivity".to_owned(),
            ],
            page_titles: vec!["隐私".to_owned()],
            ..AndroidRecipeSourceEvidence::default()
        };
        assert!(!page_identity_matches_source_evidence(
            &identity,
            &mismatched_owner_pair
        ));

        let ambiguous_title = AndroidRecipeSourceEvidence {
            activity_owners: valid.activity_owners.clone(),
            page_titles: vec!["隐私".to_owned(), "隐私".to_owned()],
            ..AndroidRecipeSourceEvidence::default()
        };
        assert!(!page_identity_matches_source_evidence(
            &identity,
            &ambiguous_title
        ));
    }
}

#[cfg(test)]
mod source_evidence_tests {
    use super::{
        validate_source_evidence, AndroidRecipeSourceEvidence, AndroidRecipeSourceEvidenceGap,
        AndroidRecipeSourceEvidenceStatus, MAX_RECIPE_EVIDENCE_VALUES,
    };

    fn partial_evidence_with_target_count(count: usize) -> AndroidRecipeSourceEvidence {
        AndroidRecipeSourceEvidence {
            status: AndroidRecipeSourceEvidenceStatus::Partial,
            target_labels: (0..count).map(|index| format!("service-{index}")).collect(),
            unsupported: vec![
                AndroidRecipeSourceEvidenceGap::BranchSemanticsUnmapped,
                AndroidRecipeSourceEvidenceGap::ControlRowBindingUnverified,
                AndroidRecipeSourceEvidenceGap::ProtectionSnapshotNotImplemented,
                AndroidRecipeSourceEvidenceGap::MutationSemanticsUnmapped,
                AndroidRecipeSourceEvidenceGap::RollbackNotImplemented,
                AndroidRecipeSourceEvidenceGap::PostWriteReadbackNotImplemented,
            ],
            ..AndroidRecipeSourceEvidence::default()
        }
    }

    #[test]
    fn accepts_bounded_source_lists_above_the_previous_limit() {
        assert!(validate_source_evidence(&partial_evidence_with_target_count(36)).is_ok());
    }

    #[test]
    fn rejects_source_lists_above_the_configured_limit() {
        assert!(
            validate_source_evidence(&partial_evidence_with_target_count(
                MAX_RECIPE_EVIDENCE_VALUES + 1
            ))
            .is_err()
        );
    }
}
