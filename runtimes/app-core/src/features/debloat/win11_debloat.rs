use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::AppError;
use crate::win11_debloat_regfile::Win11DebloatRegistryOperation;
use crate::win11_debloat_state::Win11DebloatSystemFeatureState;

pub const MAX_WIN11_DEBLOAT_CONFIG_BYTES: usize = 4 * 1024 * 1024;
pub const WIN11_DEBLOAT_BACKUP_CONFIRMATION: &str = "BACKUP-WIN11-DEBLOAT";
pub const WIN11_DEBLOAT_BACKUP_DELETE_CONFIRMATION: &str = "DELETE-WIN11-DEBLOAT-BACKUP";
pub const WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION: &str = "REMOVE-WIN11-DEBLOAT-APP";
pub const WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION: &str = "REMOVE-WIN11-DEBLOAT-WIDGETS";
pub const WIN11_DEBLOAT_WIDGET_APP_IDS: [&str; 3] = [
    "Microsoft.StartExperiencesApp",
    "MicrosoftWindows.Client.WebExperience",
    "Microsoft.WidgetsPlatformRuntime",
];
pub const WIN11_DEBLOAT_EDGE_APP_IDS: [&str; 2] = ["Microsoft.Edge", "XPFFTQ037JWMHS"];
pub const WIN11_DEBLOAT_GAMING_APP_IDS: [&str; 3] = [
    "Microsoft.GamingApp",
    "Microsoft.XboxGameOverlay",
    "Microsoft.XboxGamingOverlay",
];
pub const WIN11_DEBLOAT_HP_APP_IDS: [&str; 20] = [
    "AD2F1837.HPAIExperienceCenter",
    "AD2F1837.HPJumpStarts",
    "AD2F1837.HPPCHardwareDiagnosticsWindows",
    "AD2F1837.HPPowerManager",
    "AD2F1837.HPPrivacySettings",
    "AD2F1837.HPSupportAssistant",
    "AD2F1837.HPSureShieldAI",
    "AD2F1837.HPSystemInformation",
    "AD2F1837.HPQuickDrop",
    "AD2F1837.HPWorkWell",
    "AD2F1837.myHP",
    "AD2F1837.HPDesktopSupportUtilities",
    "AD2F1837.HPQuickTouch",
    "AD2F1837.HPEasyClean",
    "AD2F1837.HPConnectedMusic",
    "AD2F1837.HPFileViewer",
    "AD2F1837.HPRegistration",
    "AD2F1837.HPWelcome",
    "AD2F1837.HPConnectedPhotopoweredbySnapfish",
    "AD2F1837.HPPrinterControl",
];
pub const WIN11_DEBLOAT_RESTORE_CONFIRMATION: &str = "RESTORE-WIN11-DEBLOAT";

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Win11DebloatAppRemovalScope {
    #[default]
    AllUsers,
    CurrentUser,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win11DebloatAppRemovalStatus {
    Removed,
    AlreadyAbsent,
    Failed,
    Cancelled,
}

impl Win11DebloatAppRemovalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Removed => "已移除",
            Self::AlreadyAbsent => "未安装",
            Self::Failed => "失败",
            Self::Cancelled => "已取消",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatAppRemovalResult {
    pub app_id: String,
    pub removed_packages: usize,
    pub status: Win11DebloatAppRemovalStatus,
    pub message: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatCatalog {
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "Categories")]
    pub categories: Vec<Win11DebloatCategory>,
    #[serde(rename = "UiGroups")]
    pub ui_groups: Vec<Win11DebloatUiGroup>,
    #[serde(rename = "Features")]
    pub features: Vec<Win11DebloatFeature>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatCategory {
    #[serde(rename = "CategoryId")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Icon", default)]
    pub icon: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatUiGroup {
    #[serde(rename = "GroupId")]
    pub id: String,
    #[serde(rename = "Label")]
    pub label: String,
    #[serde(
        rename = "ToolTip",
        default,
        deserialize_with = "deserialize_nullable_string"
    )]
    pub tooltip: String,
    #[serde(
        rename = "Category",
        default,
        deserialize_with = "deserialize_nullable_string"
    )]
    pub category: String,
    #[serde(rename = "Priority")]
    pub priority: Option<i32>,
    #[serde(rename = "Values", default)]
    pub values: Vec<Win11DebloatUiGroupValue>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatUiGroupValue {
    #[serde(rename = "Label")]
    pub label: String,
    #[serde(rename = "FeatureIds", default)]
    pub feature_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatFeature {
    #[serde(rename = "FeatureId")]
    pub id: String,
    #[serde(rename = "Label")]
    pub label: String,
    #[serde(
        rename = "ToolTip",
        default,
        deserialize_with = "deserialize_nullable_string"
    )]
    pub tooltip: String,
    #[serde(
        rename = "Category",
        default,
        deserialize_with = "deserialize_nullable_string"
    )]
    pub category: String,
    #[serde(rename = "RegistryKey")]
    pub registry_key: Option<String>,
    #[serde(
        rename = "ApplyText",
        default,
        deserialize_with = "deserialize_nullable_string"
    )]
    pub apply_text: String,
    #[serde(rename = "UndoLabel")]
    pub undo_label: Option<String>,
    #[serde(rename = "ApplyUndoText")]
    pub apply_undo_text: Option<String>,
    #[serde(rename = "RegistryUndoKey")]
    pub registry_undo_key: Option<String>,
    #[serde(rename = "RequiresReboot", default)]
    pub requires_reboot: bool,
    #[serde(rename = "MinVersion")]
    pub min_version: Option<u32>,
    #[serde(rename = "MaxVersion")]
    pub max_version: Option<u32>,
    #[serde(rename = "DisableWhenApplied", default)]
    pub disable_when_applied: bool,
    #[serde(rename = "Priority")]
    pub priority: Option<i32>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatAppCatalog {
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "Apps")]
    pub apps: Vec<Win11DebloatApp>,
    #[serde(rename = "Presets", default)]
    pub presets: Vec<Win11DebloatAppPreset>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatApp {
    #[serde(rename = "FriendlyName")]
    pub friendly_name: String,
    #[serde(rename = "AppId", deserialize_with = "deserialize_app_ids")]
    pub app_ids: Vec<String>,
    #[serde(rename = "Description", default)]
    pub description: String,
    #[serde(rename = "SelectedByDefault", default)]
    pub selected_by_default: bool,
    #[serde(rename = "Recommendation", default)]
    pub recommendation: String,
    #[serde(rename = "RemovalMethod")]
    pub removal_method: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatAppPreset {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "AppIds", default)]
    pub app_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatResources {
    pub catalog: Win11DebloatCatalog,
    pub apps: Win11DebloatAppCatalog,
    pub defaults: Win11DebloatDefaultSettings,
    pub registry_files: BTreeMap<String, Vec<Win11DebloatRegistryOperation>>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Win11DebloatSystemStateSnapshot {
    pub registry_feature_states: BTreeMap<String, Win11DebloatSystemFeatureState>,
    pub special_feature_states: BTreeMap<String, Win11DebloatSystemFeatureState>,
}

pub trait Win11DebloatCatalogProvider: Send + Sync {
    fn load_resources(&self) -> Result<Win11DebloatResources, AppError>;
    fn read_system_state(
        &self,
        resources: &Win11DebloatResources,
        context: crate::win11_debloat_state::Win11DebloatSystemStateContext,
    ) -> Result<Win11DebloatSystemStateSnapshot, AppError>;
    fn last_used_settings_path(&self) -> Result<PathBuf, AppError>;
    fn save_last_used_settings(
        &self,
        json: &str,
        resources: &Win11DebloatResources,
    ) -> Result<PathBuf, AppError>;
}

pub fn apply_win11_debloat_detected_system_state(
    profile: &Win11DebloatProfile,
    catalog: &Win11DebloatCatalog,
    snapshot: &Win11DebloatSystemStateSnapshot,
) -> Win11DebloatProfile {
    let mut updated = profile.clone();
    let grouped_ids = catalog
        .ui_groups
        .iter()
        .flat_map(|group| group.values.iter())
        .flat_map(|value| value.feature_ids.iter())
        .map(|id| id.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();

    for feature in &catalog.features {
        if grouped_ids.contains(&feature.id.to_ascii_lowercase()) {
            continue;
        }
        let Some(applied) = detected_feature_state(feature, snapshot) else {
            continue;
        };
        if let Some(profile_id) = updated
            .feature_states
            .keys()
            .find(|known_id| known_id.eq_ignore_ascii_case(&feature.id))
            .cloned()
        {
            updated.feature_states.insert(profile_id, applied);
        }
    }

    for group in &catalog.ui_groups {
        let mut all_states_known = true;
        let mut active_value = None;
        let mut multiple_values_active = false;
        for (index, value) in group.values.iter().enumerate() {
            if value.feature_ids.is_empty() {
                all_states_known = false;
                continue;
            }
            let mut value_enabled = true;
            for feature_id in &value.feature_ids {
                match catalog
                    .features
                    .iter()
                    .find(|feature| feature.id.eq_ignore_ascii_case(feature_id))
                    .and_then(|feature| detected_feature_state(feature, snapshot))
                {
                    Some(true) => {}
                    Some(false) => value_enabled = false,
                    None => all_states_known = false,
                }
            }
            if value_enabled {
                multiple_values_active |= active_value.is_some();
                active_value = Some(index);
            }
        }
        if !all_states_known || multiple_values_active {
            continue;
        }
        for feature_id in group.values.iter().flat_map(|value| &value.feature_ids) {
            if let Some(profile_id) = updated
                .feature_states
                .keys()
                .find(|known_id| known_id.eq_ignore_ascii_case(feature_id))
                .cloned()
            {
                updated.feature_states.insert(profile_id, false);
            }
        }
        if let Some(index) = active_value {
            for feature_id in &group.values[index].feature_ids {
                if let Some(profile_id) = updated
                    .feature_states
                    .keys()
                    .find(|known_id| known_id.eq_ignore_ascii_case(feature_id))
                    .cloned()
                {
                    updated.feature_states.insert(profile_id, true);
                }
            }
        }
    }
    updated
}

fn detected_feature_state(
    feature: &Win11DebloatFeature,
    snapshot: &Win11DebloatSystemStateSnapshot,
) -> Option<bool> {
    let states = if crate::win11_debloat_state::WIN11_DEBLOAT_SPECIAL_FEATURE_IDS
        .iter()
        .any(|id| id.eq_ignore_ascii_case(&feature.id))
    {
        &snapshot.special_feature_states
    } else if feature.registry_key.is_some() {
        &snapshot.registry_feature_states
    } else {
        return None;
    };
    states
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(&feature.id))
        .and_then(|(_, state)| state.applied())
}

pub fn installed_win11_debloat_app_indices(
    apps: &Win11DebloatAppCatalog,
    appx_names: &BTreeSet<String>,
    winget_ids: &BTreeSet<String>,
) -> BTreeSet<usize> {
    let appx_names = appx_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let winget_ids = winget_ids
        .iter()
        .map(|id| id.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    apps.apps
        .iter()
        .enumerate()
        .filter_map(|(index, app)| {
            let installed = app.app_ids.iter().any(|app_id| {
                let app_id = app_id.to_ascii_lowercase();
                appx_names.contains(&app_id)
                    || winget_ids
                        .iter()
                        .any(|installed_id| contains_ascii_word_bounded(installed_id, &app_id))
            });
            installed.then_some(index)
        })
        .collect()
}

pub fn win11_debloat_app_matches_search(app: &Win11DebloatApp, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || app.friendly_name.to_lowercase().contains(&query)
        || app.description.to_lowercase().contains(&query)
        || app
            .app_ids
            .iter()
            .any(|app_id| app_id.to_lowercase().contains(&query))
}

pub fn search_win11_debloat_app_indices(apps: &Win11DebloatAppCatalog, query: &str) -> Vec<usize> {
    apps.apps
        .iter()
        .enumerate()
        .filter_map(|(index, app)| win11_debloat_app_matches_search(app, query).then_some(index))
        .collect()
}

fn contains_ascii_word_bounded(value: &str, needle: &str) -> bool {
    value.match_indices(needle).any(|(start, _)| {
        let end = start + needle.len();
        let starts_at_boundary = value[..start]
            .chars()
            .next_back()
            .map_or(true, |character| !character.is_ascii_alphanumeric());
        let ends_at_boundary = value[end..]
            .chars()
            .next()
            .map_or(true, |character| !character.is_ascii_alphanumeric());
        starts_at_boundary && ends_at_boundary
    })
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Win11DebloatDefaultSettings {
    #[serde(rename = "Version")]
    pub version: String,
    #[serde(rename = "Settings", default)]
    pub settings: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Win11DebloatProfile {
    pub schema_version: u32,
    pub feature_states: BTreeMap<String, bool>,
    pub selected_app_ids: BTreeSet<String>,
    #[serde(default)]
    pub app_removal_scope: Win11DebloatAppRemovalScope,
    #[serde(default)]
    pub restart_explorer: bool,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Win11DebloatConfigCategory {
    Applications,
    SystemTweaks,
    DeploymentSettings,
}

impl Win11DebloatConfigCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Applications => "Applications",
            Self::SystemTweaks => "System Tweaks",
            Self::DeploymentSettings => "Deployment Settings",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatConfigCategorySummary {
    pub category: Win11DebloatConfigCategory,
    pub detail: String,
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyWin11DebloatConfig {
    version: String,
    #[serde(default)]
    tweaks: Option<Vec<LegacyWin11DebloatSetting>>,
    #[serde(default)]
    settings: Option<Vec<LegacyWin11DebloatSetting>>,
    #[serde(default)]
    apps: Option<Vec<String>>,
    #[serde(default)]
    deployment: Option<Vec<LegacyWin11DebloatSetting>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyWin11DebloatSetting {
    name: String,
    value: serde_json::Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatPlannedRegistryOperation {
    pub feature_id: String,
    pub operation: Win11DebloatRegistryOperation,
}

pub fn build_win11_debloat_registry_preview(
    profile: &Win11DebloatProfile,
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
    registry_files: &BTreeMap<String, Vec<Win11DebloatRegistryOperation>>,
) -> Result<Vec<Win11DebloatPlannedRegistryOperation>, AppError> {
    let json = serde_json::to_string(profile)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 选择失败：{error}")))?;
    let profile = parse_win11_debloat_profile(&json, catalog, apps)?;
    let mut operations = Vec::new();
    for feature in &catalog.features {
        if !profile
            .feature_states
            .get(&feature.id)
            .copied()
            .unwrap_or(false)
        {
            continue;
        }
        let Some(filename) = &feature.registry_key else {
            continue;
        };
        let (_, registry_operations) = registry_files
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(filename))
            .ok_or_else(|| {
                AppError::new(format!(
                    "Win11Debloat 功能 {} 缺少注册表文件 {}。",
                    feature.id, filename
                ))
            })?;
        operations.extend(registry_operations.iter().cloned().map(|operation| {
            Win11DebloatPlannedRegistryOperation {
                feature_id: feature.id.clone(),
                operation,
            }
        }));
    }
    Ok(operations)
}

pub fn default_win11_debloat_profile(
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
    defaults: &Win11DebloatDefaultSettings,
) -> Win11DebloatProfile {
    let feature_states = catalog
        .features
        .iter()
        .map(|feature| {
            (
                feature.id.clone(),
                defaults.settings.get(&feature.id).copied().unwrap_or(false),
            )
        })
        .collect();
    let selected_app_ids = apps
        .apps
        .iter()
        .filter(|app| app.selected_by_default)
        .flat_map(|app| app.app_ids.iter().cloned())
        .collect();
    Win11DebloatProfile {
        schema_version: 1,
        feature_states,
        selected_app_ids,
        app_removal_scope: Win11DebloatAppRemovalScope::AllUsers,
        restart_explorer: false,
    }
}

pub fn selected_win11_debloat_app_ids_for_removal(
    profile: &Win11DebloatProfile,
    catalog: &Win11DebloatAppCatalog,
) -> Result<BTreeSet<String>, AppError> {
    let known_app_ids = catalog
        .apps
        .iter()
        .flat_map(|app| app.app_ids.iter().cloned())
        .collect::<BTreeSet<_>>();
    if profile
        .selected_app_ids
        .iter()
        .any(|app_id| !known_app_ids.contains(app_id))
    {
        return Err(AppError::new(
            "Win11Debloat 应用移除选择包含目录中不存在的 AppId。",
        ));
    }
    let mut selected = profile.selected_app_ids.clone();
    for (feature_id, app_ids) in [
        ("RemoveGamingApps", WIN11_DEBLOAT_GAMING_APP_IDS.as_slice()),
        ("RemoveHPApps", WIN11_DEBLOAT_HP_APP_IDS.as_slice()),
    ] {
        if profile
            .feature_states
            .get(feature_id)
            .copied()
            .unwrap_or(false)
        {
            for app_id in app_ids {
                if !known_app_ids.contains(*app_id) {
                    return Err(AppError::new(format!(
                        "Win11Debloat {feature_id} 的固定 AppId 不在应用目录中：{app_id}。"
                    )));
                }
                selected.insert((*app_id).to_owned());
            }
        }
    }
    Ok(selected)
}

pub fn profile_with_win11_debloat_app_selection(
    profile: &Win11DebloatProfile,
    selected_app_ids: &[String],
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
) -> Result<Win11DebloatProfile, AppError> {
    if selected_app_ids.is_empty() {
        return Err(AppError::new("Win11Debloat 至少需要选择一个应用。"));
    }
    let selected = selected_app_ids.iter().cloned().collect::<BTreeSet<_>>();
    if selected.len() != selected_app_ids.len() {
        return Err(AppError::new("Win11Debloat 应用选择包含重复项。"));
    }
    let mut profile = profile.clone();
    profile.selected_app_ids = selected;
    for feature_id in ["Apps", "RemoveApps", "RemoveGamingApps", "RemoveHPApps"] {
        if let Some(enabled) = profile.feature_states.get_mut(feature_id) {
            *enabled = false;
        }
    }
    let json = serde_json::to_string(&profile)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 应用选择失败：{error}")))?;
    parse_win11_debloat_profile(&json, catalog, apps)
}

pub fn win11_debloat_edge_force_remove_pending(results: &[Win11DebloatAppRemovalResult]) -> bool {
    results.iter().any(|result| {
        WIN11_DEBLOAT_EDGE_APP_IDS
            .iter()
            .any(|app_id| result.app_id.eq_ignore_ascii_case(app_id))
            && result.status == Win11DebloatAppRemovalStatus::Failed
            && result.message.starts_with("复核后应用仍安装。")
    })
}

pub fn parse_win11_debloat_profile(
    json: &str,
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
) -> Result<Win11DebloatProfile, AppError> {
    validate_payload_size(json)?;
    let profile: Win11DebloatProfile = serde_json::from_str(strip_utf8_bom(json))
        .map_err(|error| AppError::new(format!("Win11Debloat 配置选择无效：{error}")))?;
    if profile.schema_version != 1 {
        return Err(AppError::new("不支持的 Win11Debloat 配置选择版本。"));
    }
    let known_features = catalog
        .features
        .iter()
        .map(|feature| feature.id.as_str())
        .collect::<BTreeSet<_>>();
    if profile
        .feature_states
        .keys()
        .any(|feature_id| !known_features.contains(feature_id.as_str()))
        || profile.feature_states.len() != known_features.len()
    {
        return Err(AppError::new(
            "Win11Debloat 配置选择包含未知功能或未列出完整功能状态。",
        ));
    }
    for group in &catalog.ui_groups {
        let selected_values = group
            .values
            .iter()
            .filter(|value| {
                value
                    .feature_ids
                    .iter()
                    .any(|id| profile.feature_states.get(id).copied().unwrap_or(false))
            })
            .collect::<Vec<_>>();
        if selected_values.len() > 1
            || selected_values.iter().any(|value| {
                value
                    .feature_ids
                    .iter()
                    .any(|id| !profile.feature_states.get(id).copied().unwrap_or(false))
            })
        {
            return Err(AppError::new(format!(
                "Win11Debloat 配置选择违反互斥选项组 {} 的状态约束。",
                group.id
            )));
        }
    }
    let known_apps = apps
        .apps
        .iter()
        .flat_map(|app| app.app_ids.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    if profile
        .selected_app_ids
        .iter()
        .any(|app_id| !known_apps.contains(app_id.as_str()))
    {
        return Err(AppError::new("Win11Debloat 配置选择引用了未知应用。"));
    }
    if apps.apps.iter().any(|app| {
        app.app_ids
            .iter()
            .any(|app_id| profile.selected_app_ids.contains(app_id))
            && app
                .app_ids
                .iter()
                .any(|app_id| !profile.selected_app_ids.contains(app_id))
    }) {
        return Err(AppError::new("Win11Debloat 配置选择只包含了部分应用别名。"));
    }
    Ok(profile)
}

pub fn parse_win11_debloat_config_profile(
    json: &str,
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
) -> Result<Win11DebloatProfile, AppError> {
    validate_payload_size(json)?;
    let normalized_json = strip_utf8_bom(json);
    let shape: serde_json::Value = serde_json::from_str(normalized_json)
        .map_err(|error| AppError::new(format!("Win11Debloat 配置 JSON 无效：{error}")))?;
    if shape.get("schema_version").is_some() {
        return parse_win11_debloat_profile(normalized_json, catalog, apps);
    }
    let config: LegacyWin11DebloatConfig = serde_json::from_value(shape)
        .map_err(|error| AppError::new(format!("Win11Debloat 旧版配置无效：{error}")))?;
    if config.version != "1.0" {
        return Err(AppError::new(format!(
            "不支持的 Win11Debloat 旧版配置版本：{}。",
            config.version
        )));
    }
    if config.tweaks.is_some() && config.settings.is_some() {
        return Err(AppError::new(
            "Win11Debloat 旧版配置不能同时包含 Tweaks 和 Settings。",
        ));
    }
    let is_last_used_settings = config.settings.is_some()
        && config.tweaks.is_none()
        && config.apps.is_none()
        && config.deployment.is_none();
    let deployment_setting_count = config.deployment.as_ref().map_or(0, Vec::len);
    let tweaks = config.tweaks.or(config.settings);
    let deployment = parse_legacy_win11_debloat_deployment(config.deployment.as_deref())?;
    let known_features = catalog
        .features
        .iter()
        .map(|feature| feature.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut profile = Win11DebloatProfile {
        schema_version: 1,
        feature_states: catalog
            .features
            .iter()
            .map(|feature| (feature.id.clone(), false))
            .collect(),
        selected_app_ids: BTreeSet::new(),
        app_removal_scope: deployment.app_removal_scope,
        restart_explorer: deployment.restart_explorer,
    };
    let mut imported_count = deployment_setting_count;
    if deployment.create_restore_point {
        profile
            .feature_states
            .insert("CreateRestorePoint".to_owned(), true);
        imported_count += 1;
    }
    if deployment.restart_explorer {
        imported_count += 1;
    }
    if let Some(tweaks) = tweaks {
        for setting in tweaks {
            if setting.name.trim().is_empty() {
                return Err(AppError::new(
                    "Win11Debloat 旧版 Tweaks/Settings 中存在空功能名。",
                ));
            }
            if is_last_used_settings && setting.name.eq_ignore_ascii_case("Apps") {
                let value = setting
                    .value
                    .as_str()
                    .ok_or_else(|| AppError::new("旧版 Apps 设置必须是字符串。"))?;
                let selected_apps = parse_legacy_saved_app_selection(value, apps)?;
                profile.selected_app_ids.extend(selected_apps);
                if known_features.contains("RemoveApps") {
                    profile.feature_states.insert("RemoveApps".to_owned(), true);
                }
                imported_count += 1;
                continue;
            }
            if is_last_used_settings && setting.name.eq_ignore_ascii_case("RestartExplorer") {
                profile.restart_explorer = setting.value.as_bool().ok_or_else(|| {
                    AppError::new("旧版最近设置中的 RestartExplorer 必须是布尔值。")
                })?;
                imported_count += 1;
                continue;
            }
            if is_last_used_settings && setting.name.eq_ignore_ascii_case("AppRemovalTarget") {
                profile.app_removal_scope = match setting.value.as_str() {
                    Some(value) if value.eq_ignore_ascii_case("AllUsers") => {
                        Win11DebloatAppRemovalScope::AllUsers
                    }
                    Some(value) if value.eq_ignore_ascii_case("CurrentUser") => {
                        Win11DebloatAppRemovalScope::CurrentUser
                    }
                    _ => {
                        return Err(AppError::new(
                            "旧版最近设置中的 AppRemovalTarget 仅支持 AllUsers 或 CurrentUser。",
                        ));
                    }
                };
                imported_count += 1;
                continue;
            }
            let Some(enabled) = setting.value.as_bool() else {
                continue;
            };
            imported_count += 1;
            if !enabled {
                continue;
            }
            if !known_features.contains(setting.name.as_str()) {
                return Err(AppError::new(format!(
                    "Win11Debloat 旧版配置包含当前冻结目录未知的功能：{}。",
                    setting.name
                )));
            }
            profile.feature_states.insert(setting.name, true);
        }
    }
    if let Some(configured_apps) = config.apps {
        let mut app_groups = BTreeSet::new();
        for configured_app_id in configured_apps {
            let app_id = configured_app_id.trim().to_owned();
            if app_id.trim().is_empty() {
                return Err(AppError::new("Win11Debloat 旧版应用列表包含空 ID。"));
            }
            let Some((group_index, app)) = apps.apps.iter().enumerate().find(|(_, app)| {
                app.app_ids
                    .iter()
                    .any(|known_id| known_id.eq_ignore_ascii_case(&app_id))
            }) else {
                return Err(AppError::new(format!(
                    "Win11Debloat 旧版配置引用了冻结目录未知的应用 ID：{app_id}。"
                )));
            };
            app_groups.insert(group_index);
            let _ = app;
            imported_count += 1;
        }
        for group_index in app_groups {
            profile
                .selected_app_ids
                .extend(apps.apps[group_index].app_ids.iter().cloned());
        }
    }
    if imported_count == 0 {
        return Err(AppError::new(
            "Win11Debloat 旧版配置没有可导入的已启用功能或应用。",
        ));
    }
    if !profile.selected_app_ids.is_empty()
        && deployment
            .user_selection_index
            .is_some_and(|index| index != 0)
    {
        return Err(AppError::new(
            "当前 Rust Win11Debloat 暂不支持面向其他用户配置应用移除。",
        ));
    }
    let normalized_profile = serde_json::to_string(&profile)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 配置失败：{error}")))?;
    parse_win11_debloat_profile(&normalized_profile, catalog, apps)
}

pub fn serialize_win11_debloat_default_settings(
    profile: &Win11DebloatProfile,
    include_default_apps: bool,
) -> Result<String, AppError> {
    let mut settings = profile
        .feature_states
        .iter()
        .filter(|(name, enabled)| {
            **enabled
                && !name.eq_ignore_ascii_case("Apps")
                && !name.eq_ignore_ascii_case("RemoveApps")
        })
        .map(|(name, _)| serde_json::json!({ "Name": name, "Value": true }))
        .collect::<Vec<_>>();
    if include_default_apps {
        settings.push(serde_json::json!({ "Name": "RemoveApps", "Value": true }));
        settings.push(serde_json::json!({ "Name": "Apps", "Value": "Default" }));
    }
    settings.push(serde_json::json!({
        "Name": "AppRemovalTarget",
        "Value": match profile.app_removal_scope {
            Win11DebloatAppRemovalScope::AllUsers => "AllUsers",
            Win11DebloatAppRemovalScope::CurrentUser => "CurrentUser",
        }
    }));
    serde_json::to_string(&serde_json::json!({ "Version": "1.0", "Settings": settings }))
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 最近设置失败：{error}")))
}

pub fn summarize_win11_debloat_config_categories(
    json: &str,
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
) -> Result<Vec<Win11DebloatConfigCategorySummary>, AppError> {
    validate_payload_size(json)?;
    let normalized = strip_utf8_bom(json);
    let value: serde_json::Value = serde_json::from_str(normalized)
        .map_err(|error| AppError::new(format!("Win11Debloat 配置 JSON 无效：{error}")))?;
    if value.get("schema_version").is_some() {
        let profile = parse_win11_debloat_profile(normalized, catalog, apps)?;
        return Ok(summarize_win11_debloat_profile_categories(&profile));
    }
    let config: LegacyWin11DebloatConfig = serde_json::from_value(value.clone())
        .map_err(|error| AppError::new(format!("Win11Debloat 旧版配置无效：{error}")))?;
    if config.version != "1.0" {
        return Err(AppError::new(format!(
            "不支持的 Win11Debloat 旧版配置版本：{}。",
            config.version
        )));
    }
    if config.tweaks.is_some() && config.settings.is_some() {
        return Err(AppError::new(
            "Win11Debloat 旧版配置不能同时包含 Tweaks 和 Settings。",
        ));
    }
    if config.settings.is_some() {
        if config.apps.is_some() || config.deployment.is_some() {
            return Err(AppError::new(
                "Settings 类别导入仅支持独立的 Win11Debloat 1.0 Settings 文件。",
            ));
        }
        if value.as_object().is_some_and(|object| {
            object
                .keys()
                .any(|key| key != "Version" && key != "Settings")
        }) {
            return Err(AppError::new(
                "独立 Settings 文件包含不支持的顶层字段；类别导入已拒绝。",
            ));
        }
        let rows = validate_legacy_config_settings(
            value
                .get("Settings")
                .ok_or_else(|| AppError::new("Win11Debloat Settings 字段缺失。"))?,
            "Settings",
        )?;
        let profile = parse_win11_debloat_config_profile(normalized, catalog, apps)?;
        let known_features = catalog
            .features
            .iter()
            .map(|feature| feature.id.to_ascii_lowercase())
            .collect::<BTreeSet<_>>();
        let mut seen_names = BTreeSet::new();
        let mut has_app_selection = false;
        let mut has_tweak_selection = false;
        let mut has_deployment_selection = false;
        let mut enabled_tweaks = 0usize;
        for row in rows {
            let name = row
                .get("Name")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| AppError::new("Win11Debloat Settings 项名称无效。"))?;
            if !seen_names.insert(name.to_ascii_lowercase()) {
                return Err(AppError::new(
                    "Win11Debloat Settings 中存在重复名称；类别导入已拒绝。",
                ));
            }
            let setting_value = row
                .get("Value")
                .ok_or_else(|| AppError::new("Win11Debloat Settings 项值缺失。"))?;
            if name.eq_ignore_ascii_case("Apps") {
                if !setting_value.is_string() {
                    return Err(AppError::new(
                        "Win11Debloat Settings 中的 Apps 值必须是字符串。",
                    ));
                }
                has_app_selection = true;
            } else if name.eq_ignore_ascii_case("AppRemovalTarget")
                || name.eq_ignore_ascii_case("CreateRestorePoint")
                || name.eq_ignore_ascii_case("RestartExplorer")
            {
                if (name.eq_ignore_ascii_case("CreateRestorePoint")
                    || name.eq_ignore_ascii_case("RestartExplorer"))
                    && !setting_value.is_boolean()
                {
                    return Err(AppError::new(
                        "Win11Debloat Settings 中的部署选项值必须是布尔值。",
                    ));
                }
                has_deployment_selection = true;
            } else if known_features.contains(&name.to_ascii_lowercase()) {
                let Some(enabled) = setting_value.as_bool() else {
                    return Err(AppError::new(format!(
                        "Win11Debloat Settings 中的功能 {name} 值必须是布尔值。"
                    )));
                };
                has_tweak_selection = true;
                enabled_tweaks += usize::from(enabled);
            } else if setting_value.as_bool() != Some(false) {
                return Err(AppError::new(format!(
                    "Win11Debloat Settings 包含无法安全分类的项目：{name}。"
                )));
            }
        }

        let mut summaries = Vec::new();
        if has_app_selection || !profile.selected_app_ids.is_empty() {
            summaries.push(Win11DebloatConfigCategorySummary {
                category: Win11DebloatConfigCategory::Applications,
                detail: selected_count_detail(profile.selected_app_ids.len(), "app", "apps"),
                enabled: true,
            });
        }
        if has_tweak_selection {
            summaries.push(Win11DebloatConfigCategorySummary {
                category: Win11DebloatConfigCategory::SystemTweaks,
                detail: selected_count_detail(enabled_tweaks, "tweak", "tweaks"),
                enabled: true,
            });
        }
        if has_deployment_selection {
            let mut details = Vec::new();
            if seen_names.contains("appremovaltarget") {
                details.push(match profile.app_removal_scope {
                    Win11DebloatAppRemovalScope::AllUsers => "App Removal: All Users",
                    Win11DebloatAppRemovalScope::CurrentUser => "App Removal: Current User",
                });
            }
            if seen_names.contains("createrestorepoint") {
                let enabled = profile
                    .feature_states
                    .get("CreateRestorePoint")
                    .copied()
                    .unwrap_or(false);
                details.push(if enabled {
                    "Create Restore Point: Yes"
                } else {
                    "Create Restore Point: No"
                });
            }
            if seen_names.contains("restartexplorer") {
                details.push(if profile.restart_explorer {
                    "Restart Explorer: Yes"
                } else {
                    "Restart Explorer: No"
                });
            }
            summaries.push(Win11DebloatConfigCategorySummary {
                category: Win11DebloatConfigCategory::DeploymentSettings,
                detail: details.join("\n"),
                enabled: true,
            });
        }
        if summaries.is_empty() {
            return Err(AppError::new(
                "Win11Debloat Settings 没有可导入的已知类别。",
            ));
        }
        return Ok(summaries);
    }

    let mut summaries = Vec::new();
    if let Some(app_ids) = value.get("Apps") {
        let app_ids = app_ids
            .as_array()
            .ok_or_else(|| AppError::new("Win11Debloat Apps 必须是字符串数组。"))?;
        if app_ids.iter().any(|item| !item.is_string()) {
            return Err(AppError::new("Win11Debloat Apps 必须是字符串数组。"));
        }
        if !app_ids.is_empty() {
            let count = app_ids
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter(|app_id| !app_id.trim().is_empty())
                .count();
            summaries.push(Win11DebloatConfigCategorySummary {
                category: Win11DebloatConfigCategory::Applications,
                detail: selected_count_detail(count, "app", "apps"),
                enabled: true,
            });
        }
    }
    if let Some(tweak_values) = value.get("Tweaks").or_else(|| value.get("Settings")) {
        let rows = validate_legacy_config_settings(tweak_values, "Tweaks/Settings")?;
        if !rows.is_empty() {
            let count = rows
                .iter()
                .filter(|row| row.get("Value").and_then(serde_json::Value::as_bool) == Some(true))
                .count();
            summaries.push(Win11DebloatConfigCategorySummary {
                category: Win11DebloatConfigCategory::SystemTweaks,
                detail: selected_count_detail(count, "tweak", "tweaks"),
                enabled: true,
            });
        }
    }
    if let Some(deployment) = value.get("Deployment") {
        let rows = validate_legacy_config_settings(deployment, "Deployment")?;
        if !rows.is_empty() {
            summaries.push(Win11DebloatConfigCategorySummary {
                category: Win11DebloatConfigCategory::DeploymentSettings,
                detail: legacy_deployment_detail(rows),
                enabled: true,
            });
        }
    }
    if summaries.is_empty() {
        return Err(AppError::new("Win11Debloat 配置没有可导入的设置类别。"));
    }
    Ok(summaries)
}

pub fn summarize_win11_debloat_profile_categories(
    profile: &Win11DebloatProfile,
) -> Vec<Win11DebloatConfigCategorySummary> {
    let app_count = profile.selected_app_ids.len();
    let tweak_count = profile
        .feature_states
        .iter()
        .filter(|(id, enabled)| **enabled && !id.eq_ignore_ascii_case("CreateRestorePoint"))
        .count();
    let restore_point = profile
        .feature_states
        .get("CreateRestorePoint")
        .copied()
        .unwrap_or(false);
    let scope = match profile.app_removal_scope {
        Win11DebloatAppRemovalScope::AllUsers => "App Removal: All Users",
        Win11DebloatAppRemovalScope::CurrentUser => "App Removal: Current User",
    };
    let mut options = vec!["Registry Backup"];
    if restore_point {
        options.push("Restore Point");
    }
    if profile.restart_explorer {
        options.push("Restart Explorer");
    }
    vec![
        Win11DebloatConfigCategorySummary {
            category: Win11DebloatConfigCategory::Applications,
            detail: selected_count_detail(app_count, "app", "apps"),
            enabled: app_count > 0,
        },
        Win11DebloatConfigCategorySummary {
            category: Win11DebloatConfigCategory::SystemTweaks,
            detail: selected_count_detail(tweak_count, "tweak", "tweaks"),
            enabled: tweak_count > 0,
        },
        Win11DebloatConfigCategorySummary {
            category: Win11DebloatConfigCategory::DeploymentSettings,
            detail: format!("{scope}\nOptions: {}", options.join(", ")),
            enabled: true,
        },
    ]
}

pub fn import_win11_debloat_config_categories(
    json: &str,
    selected_categories: &[Win11DebloatConfigCategory],
    current: &Win11DebloatProfile,
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
) -> Result<Win11DebloatProfile, AppError> {
    if selected_categories.is_empty() {
        return Err(AppError::new("请至少选择一个 Win11Debloat 配置类别。"));
    }
    validate_payload_size(json)?;
    let normalized = strip_utf8_bom(json);
    let shape: serde_json::Value = serde_json::from_str(normalized)
        .map_err(|error| AppError::new(format!("Win11Debloat 配置 JSON 无效：{error}")))?;
    if shape.get("schema_version").is_some() {
        let imported = parse_win11_debloat_profile(normalized, catalog, apps)?;
        return merge_win11_debloat_profile_categories(
            current,
            &imported,
            selected_categories,
            catalog,
            apps,
        );
    }

    let available = summarize_win11_debloat_config_categories(normalized, catalog, apps)?;
    if selected_categories
        .iter()
        .any(|selected| !available.iter().any(|entry| entry.category == *selected))
    {
        return Err(AppError::new("所选 Win11Debloat 配置类别不在文件中。"));
    }
    if shape.get("Settings").is_some() {
        let settings = validate_legacy_config_settings(
            shape
                .get("Settings")
                .ok_or_else(|| AppError::new("Win11Debloat Settings 字段缺失。"))?,
            "Settings",
        )?;
        let has_setting = |name: &str| {
            settings.iter().any(|row| {
                row.get("Name")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
            })
        };
        let mut imported = parse_win11_debloat_config_profile(normalized, catalog, apps)?;
        if !has_setting("AppRemovalTarget") {
            imported.app_removal_scope = current.app_removal_scope;
        }
        if !has_setting("CreateRestorePoint") {
            if let (Some(imported_value), Some(current_value)) = (
                imported.feature_states.get_mut("CreateRestorePoint"),
                current.feature_states.get("CreateRestorePoint"),
            ) {
                *imported_value = *current_value;
            }
        }
        if !has_setting("RestartExplorer") {
            imported.restart_explorer = current.restart_explorer;
        }
        return merge_win11_debloat_profile_categories(
            current,
            &imported,
            selected_categories,
            catalog,
            apps,
        );
    }
    let mut subset = serde_json::Map::new();
    subset.insert(
        "Version".to_owned(),
        shape
            .get("Version")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    for category in selected_categories {
        let key = match category {
            Win11DebloatConfigCategory::Applications => "Apps",
            Win11DebloatConfigCategory::SystemTweaks => {
                if shape.get("Tweaks").is_some() {
                    "Tweaks"
                } else {
                    "Settings"
                }
            }
            Win11DebloatConfigCategory::DeploymentSettings => "Deployment",
        };
        if let Some(value) = shape.get(key) {
            subset.insert(key.to_owned(), value.clone());
        }
    }
    if selected_categories.contains(&Win11DebloatConfigCategory::DeploymentSettings) {
        let Some(rows) = subset
            .get_mut("Deployment")
            .and_then(serde_json::Value::as_array_mut)
        else {
            return Err(AppError::new("所选 Win11Debloat Deployment 类别无效。"));
        };
        let mut names = rows
            .iter()
            .filter_map(|row| row.get("Name").and_then(serde_json::Value::as_str))
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        let mut append_if_missing = |name: &str, value: serde_json::Value| {
            if names.insert(name.to_owned()) {
                rows.push(serde_json::json!({ "Name": name, "Value": value }));
            }
        };
        append_if_missing("UserSelectionIndex", serde_json::json!(0));
        append_if_missing(
            "AppRemovalScopeIndex",
            serde_json::json!(match current.app_removal_scope {
                Win11DebloatAppRemovalScope::AllUsers => 0,
                Win11DebloatAppRemovalScope::CurrentUser => 1,
            }),
        );
        append_if_missing(
            "CreateRestorePoint",
            serde_json::json!(current
                .feature_states
                .get("CreateRestorePoint")
                .copied()
                .unwrap_or(false)),
        );
        append_if_missing("SkipRegistryBackup", serde_json::json!(false));
        append_if_missing(
            "RestartExplorer",
            serde_json::json!(current.restart_explorer),
        );
    }
    let subset_json = serde_json::Value::Object(subset).to_string();
    let imported = parse_win11_debloat_config_profile(&subset_json, catalog, apps)?;
    merge_win11_debloat_profile_categories(current, &imported, selected_categories, catalog, apps)
}

pub fn serialize_win11_debloat_config_categories(
    profile: &Win11DebloatProfile,
    selected_categories: &[Win11DebloatConfigCategory],
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
) -> Result<String, AppError> {
    if selected_categories.is_empty() {
        return Err(AppError::new("请至少选择一个 Win11Debloat 导出类别。"));
    }
    let serialized = serde_json::to_string(profile)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 配置失败：{error}")))?;
    let profile = parse_win11_debloat_profile(&serialized, catalog, apps)?;
    let mut config = serde_json::Map::new();
    config.insert("Version".to_owned(), serde_json::json!("1.0"));
    if selected_categories.contains(&Win11DebloatConfigCategory::Applications) {
        config.insert(
            "Apps".to_owned(),
            serde_json::Value::Array(
                profile
                    .selected_app_ids
                    .iter()
                    .map(|app_id| serde_json::Value::String(app_id.clone()))
                    .collect(),
            ),
        );
    }
    if selected_categories.contains(&Win11DebloatConfigCategory::SystemTweaks) {
        config.insert(
            "Tweaks".to_owned(),
            serde_json::Value::Array(
                profile
                    .feature_states
                    .iter()
                    .filter(|(id, enabled)| {
                        **enabled && !id.eq_ignore_ascii_case("CreateRestorePoint")
                    })
                    .map(|(id, _)| serde_json::json!({ "Name": id, "Value": true }))
                    .collect(),
            ),
        );
    }
    if selected_categories.contains(&Win11DebloatConfigCategory::DeploymentSettings) {
        config.insert(
            "Deployment".to_owned(),
            serde_json::json!([
                { "Name": "UserSelectionIndex", "Value": 0 },
                {
                    "Name": "AppRemovalScopeIndex",
                    "Value": match profile.app_removal_scope {
                        Win11DebloatAppRemovalScope::AllUsers => 0,
                        Win11DebloatAppRemovalScope::CurrentUser => 1,
                    }
                },
                {
                    "Name": "CreateRestorePoint",
                    "Value": profile.feature_states.get("CreateRestorePoint").copied().unwrap_or(false)
                },
                { "Name": "SkipRegistryBackup", "Value": false },
                { "Name": "RestartExplorer", "Value": profile.restart_explorer }
            ]),
        );
    }
    serde_json::to_string_pretty(&serde_json::Value::Object(config))
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 配置失败：{error}")))
}

fn merge_win11_debloat_profile_categories(
    current: &Win11DebloatProfile,
    imported: &Win11DebloatProfile,
    categories: &[Win11DebloatConfigCategory],
    catalog: &Win11DebloatCatalog,
    apps: &Win11DebloatAppCatalog,
) -> Result<Win11DebloatProfile, AppError> {
    let mut merged = current.clone();
    if categories.contains(&Win11DebloatConfigCategory::Applications) {
        merged.selected_app_ids = imported.selected_app_ids.clone();
    }
    if categories.contains(&Win11DebloatConfigCategory::SystemTweaks) {
        for feature in &catalog.features {
            if !feature.id.eq_ignore_ascii_case("CreateRestorePoint") {
                merged.feature_states.insert(
                    feature.id.clone(),
                    imported
                        .feature_states
                        .get(&feature.id)
                        .copied()
                        .unwrap_or(false),
                );
            }
        }
    }
    if categories.contains(&Win11DebloatConfigCategory::DeploymentSettings) {
        merged.app_removal_scope = imported.app_removal_scope;
        merged.restart_explorer = imported.restart_explorer;
        if let (Some(imported_value), Some(current_value)) = (
            imported.feature_states.get("CreateRestorePoint"),
            merged.feature_states.get_mut("CreateRestorePoint"),
        ) {
            *current_value = *imported_value;
        }
    }
    let normalized = serde_json::to_string(&merged)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 配置失败：{error}")))?;
    parse_win11_debloat_profile(&normalized, catalog, apps)
}

fn selected_count_detail(count: usize, singular: &str, plural: &str) -> String {
    if count == 0 {
        return format!("No {plural} selected");
    }
    format!(
        "{count} {} selected",
        if count == 1 { singular } else { plural }
    )
}

fn validate_legacy_config_settings<'a>(
    value: &'a serde_json::Value,
    category: &str,
) -> Result<&'a [serde_json::Value], AppError> {
    let rows = value.as_array().ok_or_else(|| {
        AppError::new(format!(
            "Win11Debloat {category} 必须是 Name/Value 对象数组。"
        ))
    })?;
    for row in rows {
        let valid_name = row
            .get("Name")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|name| {
                !name.trim().is_empty() && name.len() <= 256 && !name.contains('\0')
            });
        if !valid_name || row.get("Value").is_none() {
            return Err(AppError::new(format!(
                "Win11Debloat {category} 项必须包含有效 Name 和 Value。"
            )));
        }
    }
    Ok(rows)
}

fn legacy_deployment_detail(settings: &[serde_json::Value]) -> String {
    let lookup = settings
        .iter()
        .filter_map(|setting| {
            Some((
                setting.get("Name")?.as_str()?.to_owned(),
                setting.get("Value")?.clone(),
            ))
        })
        .collect::<BTreeMap<_, _>>();
    let mut lines = Vec::new();
    if let Some(index) = lookup
        .get("UserSelectionIndex")
        .and_then(serde_json::Value::as_i64)
    {
        lines.push(match index {
            0 => "User: Current User".to_owned(),
            1 => format!(
                "User: {}",
                lookup
                    .get("OtherUsername")
                    .and_then(serde_json::Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or("Other User")
            ),
            2 => "User: Sysprep".to_owned(),
            _ => format!("User selection: {index}"),
        });
    }
    if let Some(index) = lookup
        .get("AppRemovalScopeIndex")
        .and_then(serde_json::Value::as_i64)
    {
        lines.push(match index {
            0 => "App Removal: All Users".to_owned(),
            1 => "App Removal: Current User".to_owned(),
            2 => format!(
                "App Removal: {}",
                lookup
                    .get("OtherUsername")
                    .and_then(serde_json::Value::as_str)
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or("Other User")
            ),
            _ => format!("App Removal scope: {index}"),
        });
    }
    let mut options = Vec::new();
    if lookup
        .get("CreateRestorePoint")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        options.push("Restore Point");
    }
    if lookup
        .get("SkipRegistryBackup")
        .and_then(serde_json::Value::as_bool)
        != Some(true)
    {
        options.push("Registry Backup");
    }
    if lookup
        .get("RestartExplorer")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        options.push("Restart Explorer");
    }
    if !options.is_empty() {
        lines.push(format!("Options: {}", options.join(", ")));
    }
    if lines.is_empty() {
        "Default deployment settings".to_owned()
    } else {
        lines.join("\n")
    }
}

fn parse_legacy_saved_app_selection(
    value: &str,
    apps: &Win11DebloatAppCatalog,
) -> Result<BTreeSet<String>, AppError> {
    let selection = value.trim();
    if selection.eq_ignore_ascii_case("Default") {
        return Ok(apps
            .apps
            .iter()
            .filter(|app| app.selected_by_default)
            .flat_map(|app| app.app_ids.iter().cloned())
            .collect());
    }
    if selection.is_empty() {
        return Err(AppError::new("旧版 Apps 设置不能为空。"));
    }
    let mut selected = BTreeSet::new();
    for app_id in selection.split(',').map(str::trim) {
        if app_id.is_empty() {
            return Err(AppError::new("旧版 Apps 设置包含空应用 ID。"));
        }
        let Some(app) = apps.apps.iter().find(|app| {
            app.app_ids
                .iter()
                .any(|known_id| known_id.eq_ignore_ascii_case(app_id))
        }) else {
            return Err(AppError::new(format!(
                "Win11Debloat 旧版 Apps 设置引用了冻结目录未知的应用 ID：{app_id}。"
            )));
        };
        selected.extend(app.app_ids.iter().cloned());
    }
    Ok(selected)
}

#[derive(Default)]
struct LegacyWin11DebloatDeployment {
    user_selection_index: Option<i64>,
    app_removal_scope: Win11DebloatAppRemovalScope,
    create_restore_point: bool,
    restart_explorer: bool,
}

fn parse_legacy_win11_debloat_deployment(
    deployment: Option<&[LegacyWin11DebloatSetting]>,
) -> Result<LegacyWin11DebloatDeployment, AppError> {
    let mut parsed = LegacyWin11DebloatDeployment::default();
    let mut seen = BTreeSet::new();
    for setting in deployment.unwrap_or_default() {
        if setting.name.trim().is_empty() || !seen.insert(setting.name.as_str()) {
            return Err(AppError::new(
                "Win11Debloat 旧版 Deployment 包含空名称或重复设置。",
            ));
        }
        match setting.name.as_str() {
            "UserSelectionIndex" => {
                let index = setting
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::new("旧版 UserSelectionIndex 必须是整数。"))?;
                if index != 0 {
                    return Err(AppError::new(
                        "Rust Win11Debloat 尚不支持旧版 Other User 或 Sysprep 部署目标。",
                    ));
                }
                parsed.user_selection_index = Some(index);
            }
            "AppRemovalScopeIndex" => {
                let index = setting
                    .value
                    .as_i64()
                    .ok_or_else(|| AppError::new("旧版 AppRemovalScopeIndex 必须是整数。"))?;
                if !matches!(index, 0..=2) {
                    return Err(AppError::new("旧版 AppRemovalScopeIndex 超出支持范围。"));
                }
                parsed.app_removal_scope = match index {
                    0 => Win11DebloatAppRemovalScope::AllUsers,
                    1 => Win11DebloatAppRemovalScope::CurrentUser,
                    _ => {
                        return Err(AppError::new(
                            "当前 Rust Win11Debloat 暂不支持指定单个其他用户范围。",
                        ));
                    }
                };
            }
            "CreateRestorePoint" => {
                parsed.create_restore_point = setting
                    .value
                    .as_bool()
                    .ok_or_else(|| AppError::new("旧版 CreateRestorePoint 必须是布尔值。"))?;
            }
            "RestartExplorer" => {
                parsed.restart_explorer = setting
                    .value
                    .as_bool()
                    .ok_or_else(|| AppError::new("旧版 RestartExplorer 必须是布尔值。"))?;
            }
            "SkipRegistryBackup" if setting.value.as_bool() == Some(true) => {
                return Err(AppError::new(
                    "旧版配置要求跳过注册表备份；Rust 强制保留备份门禁，因此拒绝该配置。",
                ));
            }
            "SkipRegistryBackup" => {
                if !setting.value.is_boolean() {
                    return Err(AppError::new(format!(
                        "旧版 Deployment 设置 {} 必须是布尔值。",
                        setting.name
                    )));
                }
            }
            "OtherUsername" => {
                if !setting.value.as_str().unwrap_or_default().trim().is_empty() {
                    return Err(AppError::new(
                        "Rust Win11Debloat 尚不支持旧版 OtherUsername 部署目标。",
                    ));
                }
            }
            other => {
                return Err(AppError::new(format!(
                    "Rust Win11Debloat 不支持旧版 Deployment 设置：{other}。"
                )));
            }
        }
    }
    Ok(parsed)
}

pub fn set_win11_debloat_feature(
    profile: &mut Win11DebloatProfile,
    catalog: &Win11DebloatCatalog,
    feature_id: &str,
    enabled: bool,
) -> Result<(), AppError> {
    if !catalog
        .features
        .iter()
        .any(|feature| feature.id == feature_id)
    {
        return Err(AppError::new("无法选择未知的 Win11Debloat 功能。"));
    }
    for group in &catalog.ui_groups {
        for value in &group.values {
            if value.feature_ids.iter().any(|id| id == feature_id) {
                for other in &group.values {
                    for id in &other.feature_ids {
                        profile.feature_states.insert(id.clone(), false);
                    }
                }
                if enabled {
                    for id in &value.feature_ids {
                        profile.feature_states.insert(id.clone(), true);
                    }
                }
                return Ok(());
            }
        }
    }
    profile
        .feature_states
        .insert(feature_id.to_owned(), enabled);
    Ok(())
}

pub fn parse_win11_debloat_catalog(json: &str) -> Result<Win11DebloatCatalog, AppError> {
    validate_payload_size(json)?;
    let catalog: Win11DebloatCatalog = serde_json::from_str(strip_utf8_bom(json))
        .map_err(|error| AppError::new(format!("Win11Debloat 功能目录无效：{error}")))?;
    validate_catalog(&catalog)?;
    Ok(catalog)
}

pub fn parse_win11_debloat_app_catalog(json: &str) -> Result<Win11DebloatAppCatalog, AppError> {
    validate_payload_size(json)?;
    let catalog: Win11DebloatAppCatalog = serde_json::from_str(strip_utf8_bom(json))
        .map_err(|error| AppError::new(format!("Win11Debloat 应用目录无效：{error}")))?;
    validate_app_catalog(&catalog)?;
    Ok(catalog)
}

pub fn parse_win11_debloat_default_settings(
    json: &str,
) -> Result<Win11DebloatDefaultSettings, AppError> {
    validate_payload_size(json)?;
    let payload: serde_json::Value = serde_json::from_str(strip_utf8_bom(json))
        .map_err(|error| AppError::new(format!("Win11Debloat 默认设置无效：{error}")))?;
    let version = payload
        .get("Version")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| AppError::new("Win11Debloat 默认设置缺少 Version。"))?
        .to_owned();
    let rows = payload
        .get("Settings")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| AppError::new("Win11Debloat 默认设置缺少 Settings 数组。"))?;
    let mut settings = BTreeMap::new();
    for row in rows {
        let name = row
            .get("Name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty() && value.len() <= 256 && !value.contains('\0'))
            .ok_or_else(|| AppError::new("Win11Debloat 设置名称无效。"))?;
        let value = row
            .get("Value")
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| AppError::new(format!("Win11Debloat 设置 {name} 必须是布尔值。")))?;
        if settings.insert(name.to_owned(), value).is_some() {
            return Err(AppError::new(format!("Win11Debloat 设置重复：{name}。")));
        }
    }
    Ok(Win11DebloatDefaultSettings { version, settings })
}

fn validate_payload_size(json: &str) -> Result<(), AppError> {
    if json.len() > MAX_WIN11_DEBLOAT_CONFIG_BYTES {
        return Err(AppError::new("Win11Debloat 配置超过 4 MiB 限制。"));
    }
    Ok(())
}

fn strip_utf8_bom(json: &str) -> &str {
    json.strip_prefix('\u{feff}').unwrap_or(json)
}

fn deserialize_nullable_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_app_ids<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum AppIdValue {
        One(String),
        Many(Vec<String>),
    }

    Ok(match AppIdValue::deserialize(deserializer)? {
        AppIdValue::One(app_id) => vec![app_id],
        AppIdValue::Many(app_ids) => app_ids,
    })
}

fn validate_catalog(catalog: &Win11DebloatCatalog) -> Result<(), AppError> {
    if catalog.version.trim().is_empty()
        || catalog.categories.is_empty()
        || catalog.features.is_empty()
    {
        return Err(AppError::new("Win11Debloat 功能目录缺少版本、分类或功能。"));
    }
    unique_names(
        catalog
            .categories
            .iter()
            .map(|category| category.id.as_str()),
        "分类 ID",
    )?;
    let category_names = unique_names(
        catalog
            .categories
            .iter()
            .map(|category| category.name.as_str()),
        "分类名称",
    )?;
    if catalog
        .categories
        .iter()
        .any(|category| category.id.trim().is_empty() || category.name.trim().is_empty())
    {
        return Err(AppError::new("Win11Debloat 分类名称或 ID 为空。"));
    }
    let feature_ids = unique_names(
        catalog.features.iter().map(|feature| feature.id.as_str()),
        "FeatureId",
    )?;
    for feature in &catalog.features {
        if feature.id.trim().is_empty()
            || feature.label.trim().is_empty()
            || (!feature.category.is_empty() && !category_names.contains(&feature.category))
            || feature
                .min_version
                .zip(feature.max_version)
                .is_some_and(|(minimum, maximum)| minimum > maximum)
        {
            return Err(AppError::new(format!(
                "Win11Debloat 功能字段或版本范围无效：{}。",
                feature.id
            )));
        }
        validate_regfile_name(feature.registry_key.as_deref())?;
        validate_regfile_name(feature.registry_undo_key.as_deref())?;
    }
    unique_names(
        catalog.ui_groups.iter().map(|group| group.id.as_str()),
        "UI 组 ID",
    )?;
    for group in &catalog.ui_groups {
        if group.id.trim().is_empty()
            || group.label.trim().is_empty()
            || (!group.category.is_empty() && !category_names.contains(&group.category))
        {
            return Err(AppError::new(format!(
                "Win11Debloat UI 组字段无效：{}。",
                group.id
            )));
        }
        for value in &group.values {
            if value.label.trim().is_empty()
                || value.feature_ids.is_empty()
                || value
                    .feature_ids
                    .iter()
                    .any(|feature_id| !feature_ids.contains(feature_id))
            {
                return Err(AppError::new(format!(
                    "Win11Debloat UI 组 {} 引用了无效功能。",
                    group.id
                )));
            }
        }
    }
    Ok(())
}

fn validate_app_catalog(catalog: &Win11DebloatAppCatalog) -> Result<(), AppError> {
    if catalog.version.trim().is_empty() || catalog.apps.is_empty() {
        return Err(AppError::new("Win11Debloat 应用目录缺少版本或应用。"));
    }
    let app_ids = unique_names(
        catalog
            .apps
            .iter()
            .flat_map(|app| app.app_ids.iter().map(String::as_str)),
        "AppId",
    )?;
    for app in &catalog.apps {
        if app.app_ids.is_empty()
            || app.app_ids.iter().any(|app_id| {
                app_id.trim().is_empty() || app_id.len() > 512 || app_id.contains('\0')
            })
            || app.friendly_name.trim().is_empty()
            || !matches!(app.removal_method.as_str(), "Appx" | "WinGet")
            || !matches!(app.recommendation.as_str(), "safe" | "optional" | "unsafe")
        {
            return Err(AppError::new(format!(
                "Win11Debloat 应用字段不受支持：{}。",
                app.friendly_name
            )));
        }
    }
    unique_names(
        catalog.presets.iter().map(|preset| preset.name.as_str()),
        "应用预设名称",
    )?;
    for preset in &catalog.presets {
        if preset.name.trim().is_empty()
            || preset
                .app_ids
                .iter()
                .any(|app_id| !app_ids.contains(app_id))
        {
            return Err(AppError::new(format!(
                "Win11Debloat 应用预设无效：{}。",
                preset.name
            )));
        }
    }
    Ok(())
}

fn unique_names<'a>(
    values: impl Iterator<Item = &'a str>,
    description: &str,
) -> Result<BTreeSet<String>, AppError> {
    let mut names = BTreeSet::new();
    for value in values {
        if value.trim().is_empty() || !names.insert(value.to_owned()) {
            return Err(AppError::new(format!(
                "Win11Debloat {description}为空或重复：{value}。"
            )));
        }
    }
    Ok(names)
}

fn validate_regfile_name(value: Option<&str>) -> Result<(), AppError> {
    let Some(value) = value else {
        return Ok(());
    };
    if value.len() > 160
        || !value.to_ascii_lowercase().ends_with(".reg")
        || value.chars().any(|character| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
        })
    {
        return Err(AppError::new(format!(
            "Win11Debloat 注册表文件名无效：{value}。"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        build_win11_debloat_registry_preview, default_win11_debloat_profile,
        import_win11_debloat_config_categories, installed_win11_debloat_app_indices,
        parse_win11_debloat_app_catalog, parse_win11_debloat_catalog,
        parse_win11_debloat_config_profile, parse_win11_debloat_default_settings,
        parse_win11_debloat_profile, profile_with_win11_debloat_app_selection,
        search_win11_debloat_app_indices, selected_win11_debloat_app_ids_for_removal,
        serialize_win11_debloat_config_categories, serialize_win11_debloat_default_settings,
        set_win11_debloat_feature, summarize_win11_debloat_config_categories,
        win11_debloat_edge_force_remove_pending, Win11DebloatApp, Win11DebloatAppCatalog,
        Win11DebloatAppRemovalResult, Win11DebloatAppRemovalScope, Win11DebloatAppRemovalStatus,
        Win11DebloatConfigCategory, Win11DebloatProfile, WIN11_DEBLOAT_GAMING_APP_IDS,
        WIN11_DEBLOAT_HP_APP_IDS,
    };
    use crate::win11_debloat_regfile::{
        Win11DebloatRegistryOperation, Win11DebloatRegistryOperationKind,
    };
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn installed_app_filter_matches_case_insensitive_method_specific_ids_and_aliases() {
        let catalog = parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"AppX alias","AppId":["Vendor.Package","Vendor.Package.Alias"],"Recommendation":"safe","RemovalMethod":"Appx"},{"FriendlyName":"WinGet app","AppId":"Vendor.Tool","Recommendation":"optional","RemovalMethod":"WinGet"},{"FriendlyName":"Uninstalled AppX","AppId":"Vendor.Other","Recommendation":"unsafe","RemovalMethod":"Appx"},{"FriendlyName":"Bounded prefix","AppId":"Vendor.Toolshed","Recommendation":"optional","RemovalMethod":"WinGet"}]}"#,
        )
        .expect("catalog parses");
        let installed = installed_win11_debloat_app_indices(
            &catalog,
            &BTreeSet::from(["vendor.package.alias".to_owned()]),
            &BTreeSet::from([
                "VENDOR.TOOL".to_owned(),
                "Vendor.Package".to_owned(),
                "Vendor.ToolshedInstaller".to_owned(),
            ]),
        );
        assert_eq!(installed, BTreeSet::from([0, 1]));
    }

    #[test]
    fn app_search_matches_friendly_name_app_ids_and_description_case_insensitively() {
        let catalog = parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"Clipchamp Editor","Description":"Video editing tools","AppId":["Microsoft.Clipchamp"],"Recommendation":"safe","RemovalMethod":"Appx"},{"FriendlyName":"Calculator","Description":"Basic math","AppId":["Microsoft.WindowsCalculator"],"Recommendation":"safe","RemovalMethod":"Appx"}]}"#,
        )
        .expect("catalog parses");
        assert_eq!(
            search_win11_debloat_app_indices(&catalog, "  CLIPCHAMP "),
            vec![0]
        );
        assert_eq!(
            search_win11_debloat_app_indices(&catalog, "windowscalculator"),
            vec![1]
        );
        assert_eq!(
            search_win11_debloat_app_indices(&catalog, "editing tools"),
            vec![0]
        );
        assert_eq!(search_win11_debloat_app_indices(&catalog, " "), vec![0, 1]);
        assert!(search_win11_debloat_app_indices(&catalog, "unmatched").is_empty());
    }

    #[test]
    fn parses_registry_and_non_registry_features_and_group_relationships() {
        let catalog = parse_win11_debloat_catalog(
            r#"{
                "Version":"1.0",
                "Categories":[{"CategoryId":"Privacy","Name":"Privacy","Icon":""}],
                "UiGroups":[{"GroupId":"Options","Label":"Options","Category":"Privacy","Values":[{"Label":"On","FeatureIds":["DisableTelemetry"]}]}],
                "Features":[
                    {"FeatureId":"DisableTelemetry","Label":"Disable telemetry","Category":"Privacy","RegistryKey":"Disable_Telemetry.reg","RegistryUndoKey":"Enable_Telemetry.reg"},
                    {"FeatureId":"CreateRestorePoint","Label":"Create restore point","Category":""}
                ]
            }"#,
        )
        .expect("valid feature catalog parses");
        assert_eq!(catalog.features.len(), 2);
        assert_eq!(
            catalog.features[0].registry_key.as_deref(),
            Some("Disable_Telemetry.reg")
        );
        assert!(catalog.features[1].registry_key.is_none());
        assert_eq!(
            catalog.ui_groups[0].values[0].feature_ids,
            ["DisableTelemetry"]
        );
    }

    #[test]
    fn rejects_duplicate_features_unknown_group_references_and_path_like_regfiles() {
        let base = r#"{"Version":"1","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[],"Features":[{"FeatureId":"F","Label":"Feature","Category":"A","RegistryKey":"../bad.reg"}]}"#;
        assert!(parse_win11_debloat_catalog(base).is_err());

        let duplicate = r#"{"Version":"1","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[],"Features":[{"FeatureId":"F","Label":"One","Category":"A"},{"FeatureId":"F","Label":"Two","Category":"A"}]}"#;
        assert!(parse_win11_debloat_catalog(duplicate).is_err());

        let reference = r#"{"Version":"1","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[{"GroupId":"G","Label":"Group","Category":"A","Values":[{"Label":"missing","FeatureIds":["unknown"]}]}],"Features":[{"FeatureId":"F","Label":"Feature","Category":"A"}]}"#;
        assert!(parse_win11_debloat_catalog(reference).is_err());
    }

    #[test]
    fn parses_default_settings_and_rejects_duplicate_or_non_boolean_values() {
        let settings = parse_win11_debloat_default_settings(
            r#"{"Version":"1.0","Settings":[{"Name":"DisableTelemetry","Value":true},{"Name":"CreateRestorePoint","Value":false}]}"#,
        )
        .expect("valid defaults parse");
        assert_eq!(settings.settings.len(), 2);
        assert!(settings.settings["DisableTelemetry"]);
        assert!(parse_win11_debloat_default_settings(
            r#"{"Version":"1.0","Settings":[{"Name":"A","Value":true},{"Name":"A","Value":false}]}"#
        )
        .is_err());
        assert!(parse_win11_debloat_default_settings(
            r#"{"Version":"1.0","Settings":[{"Name":"A","Value":"true"}]}"#
        )
        .is_err());
    }

    #[test]
    fn parses_supported_app_removal_methods_and_presets() {
        let catalog = parse_win11_debloat_app_catalog(
            r#"{"Version":"1.1","Apps":[{"FriendlyName":"Store app","AppId":"Microsoft.Test","Description":"test","SelectedByDefault":false,"Recommendation":"optional","RemovalMethod":"Appx"},{"FriendlyName":"WinGet app","AppId":["Vendor.Tool","Vendor.Tool.Alias"],"Description":"test","SelectedByDefault":true,"Recommendation":"safe","RemovalMethod":"WinGet"}],"Presets":[{"Name":"Test","AppIds":["Vendor.Tool"]}]}"#,
        )
        .expect("valid app catalog parses");
        assert_eq!(catalog.apps.len(), 2);
        assert_eq!(catalog.apps[1].app_ids.len(), 2);
        assert_eq!(catalog.presets[0].app_ids, ["Vendor.Tool"]);
        let invalid = r#"{"Version":"1.1","Apps":[{"FriendlyName":"Bad","AppId":"Bad","Recommendation":"unsafe","RemovalMethod":"Shell"}]}"#;
        assert!(parse_win11_debloat_app_catalog(invalid).is_err());
        assert!(parse_win11_debloat_app_catalog(
            "\u{feff}{\"Version\":\"1.1\",\"Apps\":[{\"FriendlyName\":\"Test\",\"AppId\":\"Vendor.Test\",\"Recommendation\":\"safe\",\"RemovalMethod\":\"Appx\"}]}"
        )
        .is_ok());
    }

    #[test]
    fn interactive_app_selection_replaces_profile_selection_and_validates_alias_groups() {
        let catalog = parse_win11_debloat_catalog(
            r#"{"Version":"1.0","Categories":[{"CategoryId":"General","Name":"General"}],"UiGroups":[],"Features":[{"FeatureId":"Dummy","Label":"Dummy","Category":"General"}]}"#,
        )
        .expect("empty feature catalog parses");
        let apps = parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"Alias app","AppId":["Vendor.App","Vendor.App.Alias"],"Recommendation":"optional","RemovalMethod":"WinGet"},{"FriendlyName":"Other app","AppId":"Vendor.Other","Recommendation":"safe","RemovalMethod":"Appx"}]}"#,
        )
        .expect("app catalog parses");
        let profile = Win11DebloatProfile {
            schema_version: 1,
            feature_states: BTreeMap::from([("Dummy".to_owned(), false)]),
            selected_app_ids: BTreeSet::from(["Vendor.Other".to_owned()]),
            app_removal_scope: Win11DebloatAppRemovalScope::AllUsers,
            restart_explorer: false,
        };
        let selected = profile_with_win11_debloat_app_selection(
            &profile,
            &["Vendor.App".to_owned(), "Vendor.App.Alias".to_owned()],
            &catalog,
            &apps,
        )
        .expect("complete alias group is accepted");
        assert_eq!(
            selected.selected_app_ids,
            BTreeSet::from(["Vendor.App".to_owned(), "Vendor.App.Alias".to_owned()])
        );
        assert!(profile_with_win11_debloat_app_selection(
            &profile,
            &["Vendor.App".to_owned()],
            &catalog,
            &apps,
        )
        .is_err());
        assert!(profile_with_win11_debloat_app_selection(
            &profile,
            &["Unknown.App".to_owned()],
            &catalog,
            &apps,
        )
        .is_err());
        assert!(profile_with_win11_debloat_app_selection(
            &profile,
            &["Vendor.Other".to_owned(), "Vendor.Other".to_owned()],
            &catalog,
            &apps,
        )
        .is_err());
    }

    #[test]
    fn gaming_and_hp_presets_expand_to_the_frozen_catalog_app_ids() {
        let apps = WIN11_DEBLOAT_GAMING_APP_IDS
            .iter()
            .chain(WIN11_DEBLOAT_HP_APP_IDS.iter())
            .map(|app_id| Win11DebloatApp {
                friendly_name: (*app_id).to_owned(),
                app_ids: vec![(*app_id).to_owned()],
                description: String::new(),
                selected_by_default: false,
                recommendation: "optional".to_owned(),
                removal_method: "Appx".to_owned(),
            })
            .collect::<Vec<_>>();
        let catalog = Win11DebloatAppCatalog {
            version: "test".to_owned(),
            apps,
            presets: Vec::new(),
        };
        let profile = Win11DebloatProfile {
            schema_version: 1,
            feature_states: BTreeMap::from([
                ("RemoveGamingApps".to_owned(), true),
                ("RemoveHPApps".to_owned(), true),
            ]),
            selected_app_ids: BTreeSet::new(),
            app_removal_scope: Win11DebloatAppRemovalScope::AllUsers,
            restart_explorer: false,
        };
        let selected = selected_win11_debloat_app_ids_for_removal(&profile, &catalog)
            .expect("fixed presets resolve in the catalog");
        assert_eq!(
            selected.len(),
            WIN11_DEBLOAT_GAMING_APP_IDS.len() + WIN11_DEBLOAT_HP_APP_IDS.len()
        );
        assert!(WIN11_DEBLOAT_GAMING_APP_IDS
            .iter()
            .chain(WIN11_DEBLOAT_HP_APP_IDS.iter())
            .all(|app_id| selected.contains(*app_id)));
    }

    #[test]
    fn selected_removal_ids_must_exist_in_the_catalog() {
        let profile = Win11DebloatProfile {
            schema_version: 1,
            feature_states: BTreeMap::new(),
            selected_app_ids: BTreeSet::from(["Unknown.App".to_owned()]),
            app_removal_scope: Win11DebloatAppRemovalScope::AllUsers,
            restart_explorer: false,
        };
        let catalog = Win11DebloatAppCatalog {
            version: "test".to_owned(),
            apps: Vec::new(),
            presets: Vec::new(),
        };
        assert!(selected_win11_debloat_app_ids_for_removal(&profile, &catalog).is_err());
    }

    #[test]
    fn edge_force_remove_prompt_requires_verified_edge_remains_installed() {
        let results = vec![Win11DebloatAppRemovalResult {
            app_id: "Microsoft.Edge".to_owned(),
            removed_packages: 0,
            status: Win11DebloatAppRemovalStatus::Failed,
            message: "复核后应用仍安装。WinGet 返回失败。".to_owned(),
        }];
        assert!(win11_debloat_edge_force_remove_pending(&results));
        let uncertain = vec![Win11DebloatAppRemovalResult {
            message: "卸载后无法可靠核实应用状态：WinGet 清单超时。".to_owned(),
            ..results[0].clone()
        }];
        assert!(!win11_debloat_edge_force_remove_pending(&uncertain));
        let non_edge = vec![Win11DebloatAppRemovalResult {
            app_id: "Vendor.App".to_owned(),
            ..results[0].clone()
        }];
        assert!(!win11_debloat_edge_force_remove_pending(&non_edge));
    }

    #[test]
    fn profile_defaults_round_trip_and_enforce_mutually_exclusive_choices() {
        let catalog = parse_win11_debloat_catalog(
            r#"{"Version":"1","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[{"GroupId":"G","Label":"Layout","Category":"A","Values":[{"Label":"Left","FeatureIds":["LeftA","LeftB"]},{"Label":"Right","FeatureIds":["Right"]}]}],"Features":[{"FeatureId":"LeftA","Label":"Left A","Category":"A"},{"FeatureId":"LeftB","Label":"Left B","Category":"A"},{"FeatureId":"Right","Label":"Right","Category":"A","RegistryKey":"Right.reg"},{"FeatureId":"Other","Label":"Other","Category":"A"}]}"#,
        )
        .expect("catalog parses");
        let apps = parse_win11_debloat_app_catalog(
            r#"{"Version":"1","Apps":[{"FriendlyName":"App","AppId":["Vendor.App","Vendor.AppAlias"],"SelectedByDefault":true,"Recommendation":"safe","RemovalMethod":"Appx"}]}"#,
        )
        .expect("app catalog parses");
        let old_profile: Win11DebloatProfile = serde_json::from_str(
            r#"{"schema_version":1,"feature_states":{},"selected_app_ids":[]}"#,
        )
        .expect("older Rust profile without Explorer setting remains readable");
        assert!(!old_profile.restart_explorer);
        let defaults = parse_win11_debloat_default_settings(
            r#"{"Version":"1","Settings":[{"Name":"Other","Value":true}]}"#,
        )
        .expect("defaults parse");
        let mut profile = default_win11_debloat_profile(&catalog, &apps, &defaults);
        assert!(profile.feature_states["Other"]);
        assert!(profile.selected_app_ids.contains("Vendor.App"));

        set_win11_debloat_feature(&mut profile, &catalog, "LeftA", true)
            .expect("select left option");
        assert!(profile.feature_states["LeftA"]);
        assert!(profile.feature_states["LeftB"]);
        assert!(!profile.feature_states["Right"]);
        set_win11_debloat_feature(&mut profile, &catalog, "Right", true)
            .expect("select right option");
        assert!(!profile.feature_states["LeftA"]);
        assert!(!profile.feature_states["LeftB"]);
        assert!(profile.feature_states["Right"]);

        let registry_files = BTreeMap::from([(
            "RIGHT.REG".to_owned(),
            vec![Win11DebloatRegistryOperation {
                key_path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::CreateKey,
            }],
        )]);
        let preview =
            build_win11_debloat_registry_preview(&profile, &catalog, &apps, &registry_files)
                .expect("build registry preview");
        assert_eq!(preview.len(), 1);
        assert_eq!(preview[0].feature_id, "Right");
        assert!(
            build_win11_debloat_registry_preview(&profile, &catalog, &apps, &BTreeMap::new())
                .is_err()
        );

        let json = serde_json::to_string(&profile).expect("serialize profile");
        assert_eq!(
            parse_win11_debloat_profile(&json, &catalog, &apps).expect("round trip"),
            profile
        );
        assert!(parse_win11_debloat_profile(
            r#"{"schema_version":1,"feature_states":{"Missing":true},"selected_app_ids":[]}"#,
            &catalog,
            &apps
        )
        .is_err());
        let conflicting = Win11DebloatProfile {
            schema_version: 1,
            feature_states: BTreeMap::from([
                ("LeftA".to_owned(), true),
                ("LeftB".to_owned(), true),
                ("Right".to_owned(), true),
                ("Other".to_owned(), true),
            ]),
            selected_app_ids: BTreeSet::from(["Vendor.App".to_owned()]),
            app_removal_scope: Win11DebloatAppRemovalScope::AllUsers,
            restart_explorer: false,
        };
        assert!(parse_win11_debloat_profile(
            &serde_json::to_string(&conflicting).expect("serialize conflicting profile"),
            &catalog,
            &apps
        )
        .is_err());
        let mut partial_alias = profile.clone();
        partial_alias.selected_app_ids.remove("Vendor.AppAlias");
        assert!(parse_win11_debloat_profile(
            &serde_json::to_string(&partial_alias).expect("serialize partial alias profile"),
            &catalog,
            &apps
        )
        .is_err());
    }

    #[test]
    fn legacy_config_import_preserves_only_known_current_user_selection() {
        let catalog = parse_win11_debloat_catalog(
            r#"{"Version":"1.0","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[],"Features":[{"FeatureId":"DisableTelemetry","Label":"Disable telemetry","Category":"A"},{"FeatureId":"Other","Label":"Other","Category":"A"},{"FeatureId":"RemoveApps","Label":"Remove apps","Category":"A"},{"FeatureId":"Apps","Label":"App selection","Category":"A"}]}"#,
        )
        .expect("parse catalog");
        let apps = parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"Test app","AppId":["Vendor.App","Vendor.AppAlias"],"SelectedByDefault":true,"Recommendation":"safe","RemovalMethod":"Appx"}]}"#,
        )
        .expect("parse apps");
        let config = r#"{
            "Version":"1.0",
            "Tweaks":[{"Name":"DisableTelemetry","Value":true},{"Name":"Other","Value":false}],
            "Apps":["vendor.app"],
            "Deployment":[
                {"Name":"UserSelectionIndex","Value":0},
                {"Name":"AppRemovalScopeIndex","Value":1},
                {"Name":"CreateRestorePoint","Value":false},
                {"Name":"SkipRegistryBackup","Value":false},
                {"Name":"RestartExplorer","Value":false}
            ]
        }"#;
        let profile = parse_win11_debloat_config_profile(config, &catalog, &apps)
            .expect("import compatible current-user config");
        assert_eq!(
            profile.app_removal_scope,
            Win11DebloatAppRemovalScope::CurrentUser
        );
        assert!(profile.feature_states["DisableTelemetry"]);
        assert!(!profile.feature_states["Other"]);
        assert_eq!(
            profile.selected_app_ids,
            BTreeSet::from(["Vendor.App".to_owned(), "Vendor.AppAlias".to_owned()])
        );

        let settings = r#"{"Version":"1.0","Settings":[{"Name":"Other","Value":true}]}"#;
        assert!(
            parse_win11_debloat_config_profile(settings, &catalog, &apps)
                .expect("import legacy saved settings")
                .feature_states["Other"]
        );

        let saved_apps = r#"{"Version":"1.0","Settings":[{"Name":"RemoveApps","Value":true},{"Name":"Apps","Value":"vendor.app"}]}"#;
        let profile = parse_win11_debloat_config_profile(saved_apps, &catalog, &apps)
            .expect("import saved app selection with the legacy default scope");
        assert_eq!(
            profile.app_removal_scope,
            Win11DebloatAppRemovalScope::AllUsers
        );
        assert!(profile.feature_states["RemoveApps"]);
        assert_eq!(
            profile.selected_app_ids,
            BTreeSet::from(["Vendor.App".to_owned(), "Vendor.AppAlias".to_owned()])
        );

        let saved_default_apps =
            r#"{"Version":"1.0","Settings":[{"Name":"Apps","Value":"Default"}]}"#;
        let profile = parse_win11_debloat_config_profile(saved_default_apps, &catalog, &apps)
            .expect("import saved default app selection");
        assert_eq!(
            profile.selected_app_ids,
            BTreeSet::from(["Vendor.App".to_owned(), "Vendor.AppAlias".to_owned()])
        );

        let unknown_saved_apps =
            r#"{"Version":"1.0","Settings":[{"Name":"Apps","Value":"Vendor.Unknown"}]}"#;
        assert!(
            parse_win11_debloat_config_profile(unknown_saved_apps, &catalog, &apps)
                .unwrap_err()
                .to_string()
                .contains("未知的应用 ID")
        );

        let profile = Win11DebloatProfile {
            schema_version: 1,
            feature_states: BTreeMap::from([
                ("DisableTelemetry".to_owned(), true),
                ("Other".to_owned(), false),
                ("RemoveApps".to_owned(), false),
                ("Apps".to_owned(), false),
            ]),
            selected_app_ids: BTreeSet::new(),
            app_removal_scope: Win11DebloatAppRemovalScope::AllUsers,
            restart_explorer: false,
        };
        let defaults_json = serialize_win11_debloat_default_settings(&profile, false)
            .expect("serialize default-lite settings");
        let defaults_profile = parse_win11_debloat_config_profile(&defaults_json, &catalog, &apps)
            .expect("round-trip default-lite settings");
        assert!(defaults_profile.feature_states["DisableTelemetry"]);
        assert!(defaults_profile.selected_app_ids.is_empty());

        let defaults_with_apps_json = serialize_win11_debloat_default_settings(&profile, true)
            .expect("serialize default settings with apps");
        let defaults_with_apps =
            parse_win11_debloat_config_profile(&defaults_with_apps_json, &catalog, &apps)
                .expect("round-trip default settings with apps");
        assert!(defaults_with_apps.feature_states["RemoveApps"]);
        assert_eq!(
            defaults_with_apps.selected_app_ids,
            BTreeSet::from(["Vendor.App".to_owned(), "Vendor.AppAlias".to_owned()])
        );
        let mut current_user_profile = profile.clone();
        current_user_profile.app_removal_scope = Win11DebloatAppRemovalScope::CurrentUser;
        let saved = serialize_win11_debloat_default_settings(&current_user_profile, true)
            .expect("serialize selected app scope");
        assert_eq!(
            parse_win11_debloat_config_profile(&saved, &catalog, &apps)
                .expect("restore selected app scope")
                .app_removal_scope,
            Win11DebloatAppRemovalScope::CurrentUser
        );
    }

    #[test]
    fn legacy_config_import_preserves_all_users_and_rejects_unsupported_targets_and_skip_backup() {
        let catalog = parse_win11_debloat_catalog(
            r#"{"Version":"1.0","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[],"Features":[{"FeatureId":"F","Label":"Feature","Category":"A"},{"FeatureId":"CreateRestorePoint","Label":"Create restore point","Category":"A"}]}"#,
        )
        .expect("parse catalog");
        let apps = parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"Test app","AppId":"Vendor.App","Recommendation":"safe","RemovalMethod":"Appx"}]}"#,
        )
        .expect("parse apps");
        let all_users = r#"{"Version":"1.0","Apps":["Vendor.App"],"Deployment":[{"Name":"UserSelectionIndex","Value":0},{"Name":"AppRemovalScopeIndex","Value":0}]}"#;
        assert_eq!(
            parse_win11_debloat_config_profile(all_users, &catalog, &apps)
                .expect("import AllUsers app scope")
                .app_removal_scope,
            Win11DebloatAppRemovalScope::AllUsers
        );
        let missing_scope = r#"{"Version":"1.0","Apps":["Vendor.App"]}"#;
        assert_eq!(
            parse_win11_debloat_config_profile(missing_scope, &catalog, &apps)
                .expect("legacy default scope is AllUsers")
                .app_removal_scope,
            Win11DebloatAppRemovalScope::AllUsers
        );
        let unsupported_scope = r#"{"Version":"1.0","Apps":["Vendor.App"],"Deployment":[{"Name":"AppRemovalScopeIndex","Value":2}]}"#;
        assert!(
            parse_win11_debloat_config_profile(unsupported_scope, &catalog, &apps)
                .unwrap_err()
                .to_string()
                .contains("指定单个其他用户")
        );
        let unsupported_user = r#"{"Version":"1.0","Apps":["Vendor.App"],"Deployment":[{"Name":"UserSelectionIndex","Value":1}]}"#;
        assert!(
            parse_win11_debloat_config_profile(unsupported_user, &catalog, &apps)
                .unwrap_err()
                .to_string()
                .contains("Other User 或 Sysprep")
        );
        let restore_point = r#"{"Version":"1.0","Tweaks":[{"Name":"F","Value":true}],"Deployment":[{"Name":"CreateRestorePoint","Value":true}]}"#;
        assert!(
            parse_win11_debloat_config_profile(restore_point, &catalog, &apps)
                .expect("restore-point action is imported")
                .feature_states["CreateRestorePoint"]
        );
        let restart_explorer = r#"{"Version":"1.0","Tweaks":[{"Name":"F","Value":true}],"Deployment":[{"Name":"RestartExplorer","Value":true}]}"#;
        assert!(
            parse_win11_debloat_config_profile(restart_explorer, &catalog, &apps)
                .expect("restart Explorer setting is imported")
                .restart_explorer
        );
        let skip_backup = r#"{"Version":"1.0","Tweaks":[{"Name":"F","Value":true}],"Deployment":[{"Name":"SkipRegistryBackup","Value":true}]}"#;
        assert!(
            parse_win11_debloat_config_profile(skip_backup, &catalog, &apps)
                .unwrap_err()
                .to_string()
                .contains("跳过注册表备份")
        );
    }

    #[test]
    fn config_categories_filter_merge_and_round_trip_without_touching_system_settings() {
        let catalog = parse_win11_debloat_catalog(
            r#"{"Version":"1.0","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[],"Features":[{"FeatureId":"A","Label":"A","Category":"A"},{"FeatureId":"B","Label":"B","Category":"A"},{"FeatureId":"CreateRestorePoint","Label":"Restore point","Category":"A"}]}"#,
        )
        .expect("parse catalog");
        let apps = parse_win11_debloat_app_catalog(
            r#"{"Version":"1.0","Apps":[{"FriendlyName":"Test app","AppId":["Vendor.App","Vendor.AppAlias"],"SelectedByDefault":true,"Recommendation":"safe","RemovalMethod":"Appx"}]}"#,
        )
        .expect("parse apps");
        let config = r#"{
            "Version":"1.0",
            "Apps":[" Vendor.App "],
            "Tweaks":[{"Name":"A","Value":true},{"Name":"B","Value":false}],
            "Deployment":[{"Name":"UserSelectionIndex","Value":0},{"Name":"AppRemovalScopeIndex","Value":0},{"Name":"CreateRestorePoint","Value":false},{"Name":"SkipRegistryBackup","Value":false},{"Name":"RestartExplorer","Value":false}]
        }"#;
        let summaries = summarize_win11_debloat_config_categories(config, &catalog, &apps)
            .expect("summarize legacy categories");
        assert_eq!(summaries.len(), 3);
        assert!(summaries.iter().any(|summary| {
            summary.category == Win11DebloatConfigCategory::Applications
                && summary.detail == "1 app selected"
        }));
        assert!(summaries.iter().any(|summary| {
            summary.category == Win11DebloatConfigCategory::SystemTweaks
                && summary.detail == "1 tweak selected"
        }));

        let current = super::Win11DebloatProfile {
            schema_version: 1,
            feature_states: BTreeMap::from([
                ("A".to_owned(), false),
                ("B".to_owned(), true),
                ("CreateRestorePoint".to_owned(), true),
            ]),
            selected_app_ids: BTreeSet::from([
                "Vendor.App".to_owned(),
                "Vendor.AppAlias".to_owned(),
            ]),
            app_removal_scope: Win11DebloatAppRemovalScope::CurrentUser,
            restart_explorer: true,
        };
        let imported_apps = import_win11_debloat_config_categories(
            config,
            &[Win11DebloatConfigCategory::Applications],
            &current,
            &catalog,
            &apps,
        )
        .expect("import applications only");
        assert_eq!(imported_apps, current);

        let imported_tweaks = import_win11_debloat_config_categories(
            config,
            &[Win11DebloatConfigCategory::SystemTweaks],
            &current,
            &catalog,
            &apps,
        )
        .expect("import tweaks only");
        assert!(imported_tweaks.feature_states["A"]);
        assert!(!imported_tweaks.feature_states["B"]);
        assert!(imported_tweaks.feature_states["CreateRestorePoint"]);
        assert_eq!(imported_tweaks.app_removal_scope, current.app_removal_scope);
        assert!(imported_tweaks.restart_explorer);

        let imported_deployment = import_win11_debloat_config_categories(
            config,
            &[Win11DebloatConfigCategory::DeploymentSettings],
            &current,
            &catalog,
            &apps,
        )
        .expect("import deployment only");
        assert_eq!(
            imported_deployment.app_removal_scope,
            Win11DebloatAppRemovalScope::AllUsers
        );
        assert!(!imported_deployment.feature_states["CreateRestorePoint"]);
        assert!(!imported_deployment.restart_explorer);
        assert!(imported_deployment.feature_states["B"]);

        let exported = serialize_win11_debloat_config_categories(
            &current,
            &[
                Win11DebloatConfigCategory::Applications,
                Win11DebloatConfigCategory::DeploymentSettings,
            ],
            &catalog,
            &apps,
        )
        .expect("serialize selected categories");
        let exported_value: serde_json::Value = serde_json::from_str(&exported).expect("json");
        assert!(exported_value.get("Apps").is_some());
        assert!(exported_value.get("Deployment").is_some());
        assert!(exported_value.get("Tweaks").is_none());
        let round_trip = import_win11_debloat_config_categories(
            &exported,
            &[
                Win11DebloatConfigCategory::Applications,
                Win11DebloatConfigCategory::DeploymentSettings,
            ],
            &super::default_win11_debloat_profile(
                &catalog,
                &apps,
                &parse_win11_debloat_default_settings(r#"{"Version":"1.0","Settings":[]}"#)
                    .expect("defaults"),
            ),
            &catalog,
            &apps,
        )
        .expect("round-trip legacy export");
        assert_eq!(round_trip.selected_app_ids, current.selected_app_ids);
        assert_eq!(round_trip.app_removal_scope, current.app_removal_scope);
        assert!(round_trip.feature_states["CreateRestorePoint"]);
        assert!(round_trip.restart_explorer);
    }
}
