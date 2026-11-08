use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::win11_debloat::{Win11DebloatCatalog, Win11DebloatFeature};
use crate::win11_debloat_regfile::{
    build_win11_debloat_capture_plan, Win11DebloatRegistryOperation,
};
use crate::win11_debloat_telemetry_tasks::{
    validate_win11_debloat_telemetry_task_snapshot, Win11DebloatTelemetryTaskSnapshot,
};

pub const MAX_WIN11_DEBLOAT_BACKUP_BYTES: usize = 32 * 1024 * 1024;
const MAX_BACKUP_NODES: usize = 50_000;
const MAX_BACKUP_DEPTH: usize = 64;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Win11DebloatRegistryBackup {
    pub version: String,
    pub backup_type: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub created_by: String,
    pub target: String,
    #[serde(default)]
    pub computer_name: String,
    pub selected_features: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected_undo_features: Vec<String>,
    pub registry_keys: Vec<Win11DebloatRegistryKeySnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry_task_states: Option<Vec<Win11DebloatTelemetryTaskSnapshot>>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Win11DebloatRegistryKeySnapshot {
    pub path: String,
    #[serde(default)]
    pub exists: bool,
    #[serde(default)]
    pub values: Vec<Win11DebloatRegistryValueSnapshot>,
    #[serde(default)]
    pub sub_keys: Vec<Win11DebloatRegistryKeySnapshot>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Win11DebloatRegistryValueSnapshot {
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_value_exists")]
    pub exists: bool,
    pub kind: Option<String>,
    pub data: Option<serde_json::Value>,
}

fn default_value_exists() -> bool {
    true
}

pub fn parse_win11_debloat_registry_backup(
    json: &str,
) -> Result<Win11DebloatRegistryBackup, AppError> {
    if json.len() > MAX_WIN11_DEBLOAT_BACKUP_BYTES {
        return Err(AppError::new("Win11Debloat 注册表备份超过 32 MiB 限制。"));
    }
    let backup: Win11DebloatRegistryBackup =
        serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json)).map_err(|error| {
            AppError::new(format!("Win11Debloat 注册表备份 JSON 无效：{error}"))
        })?;
    validate_backup(&backup)?;
    Ok(backup)
}

pub fn validate_win11_debloat_registry_backup(
    backup: &Win11DebloatRegistryBackup,
) -> Result<(), AppError> {
    validate_backup(backup)
}

pub fn build_win11_debloat_restore_rollback_capture_plan(
    snapshots: &[Win11DebloatRegistryKeySnapshot],
) -> Vec<crate::win11_debloat_regfile::Win11DebloatRegistryCapturePlan> {
    use crate::win11_debloat_regfile::Win11DebloatRegistryCapturePlan;
    use std::collections::HashMap;

    fn collect(
        snapshot: &Win11DebloatRegistryKeySnapshot,
        plans: &mut HashMap<String, Win11DebloatRegistryCapturePlan>,
    ) {
        let normalized_path = snapshot.path.to_lowercase();
        let plan =
            plans
                .entry(normalized_path)
                .or_insert_with(|| Win11DebloatRegistryCapturePlan {
                    key_path: snapshot.path.clone(),
                    include_subkeys: false,
                    capture_all_values: false,
                    value_names: BTreeSet::new(),
                });
        if !snapshot.exists {
            plan.include_subkeys = true;
            plan.capture_all_values = true;
            plan.value_names.clear();
        } else if !plan.capture_all_values {
            for value in &snapshot.values {
                if !plan
                    .value_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&value.name))
                {
                    plan.value_names.insert(value.name.clone());
                }
            }
        }
        for child in &snapshot.sub_keys {
            collect(child, plans);
        }
    }

    let mut plans = HashMap::new();
    for snapshot in snapshots {
        collect(snapshot, &mut plans);
    }
    let mut plans = plans.into_values().collect::<Vec<_>>();
    plans.sort_by(|left, right| {
        left.key_path
            .to_lowercase()
            .cmp(&right.key_path.to_lowercase())
    });
    let parent_plans = plans.clone();
    plans.retain(|candidate| {
        !parent_plans.iter().any(|parent| {
            parent.include_subkeys
                && !parent.key_path.eq_ignore_ascii_case(&candidate.key_path)
                && candidate
                    .key_path
                    .to_lowercase()
                    .strip_prefix(&format!("{}\\", parent.key_path.to_lowercase()))
                    .is_some()
        })
    });
    plans
}

pub fn validate_win11_debloat_backup_feature_allowlist(
    backup: &Win11DebloatRegistryBackup,
    catalog: &Win11DebloatCatalog,
    registry_files: &BTreeMap<String, Vec<Win11DebloatRegistryOperation>>,
) -> Result<(), AppError> {
    validate_backup(backup)?;
    if backup.selected_features.is_empty() && backup.selected_undo_features.is_empty() {
        return Err(AppError::new(
            "Win11Debloat 备份至少需要包含一个已选择的功能 ID。",
        ));
    }
    let use_sysprep_files =
        backup.target == "DefaultUserProfile" || backup.target.starts_with("User:");
    let mut operations = Vec::new();
    for feature_id in &backup.selected_features {
        let feature = find_feature(catalog, feature_id)?;
        if let Some(filename) = &feature.registry_key {
            let key = if use_sysprep_files {
                format!("Sysprep/{filename}")
            } else {
                filename.clone()
            };
            operations.extend(
                resolve_registry_file(registry_files, &[key])?
                    .iter()
                    .cloned(),
            );
        }
    }
    for feature_id in &backup.selected_undo_features {
        let feature = find_feature(catalog, feature_id)?;
        let Some(filename) = feature
            .registry_undo_key
            .as_deref()
            .or(feature.registry_key.as_deref())
        else {
            continue;
        };
        let mut candidates = Vec::new();
        if use_sysprep_files {
            candidates.push(format!("Sysprep/Undo/{filename}"));
        }
        candidates.push(format!("Undo/{filename}"));
        candidates.push(filename.to_owned());
        operations.extend(
            resolve_registry_file(registry_files, &candidates)?
                .iter()
                .cloned(),
        );
    }
    let plans = build_win11_debloat_capture_plan(&operations);
    let plan_map = plans
        .iter()
        .map(|plan| (normalize_registry_path(&plan.key_path), plan))
        .collect::<BTreeMap<_, _>>();
    let mut snapshot_paths = BTreeSet::new();
    for snapshot in &backup.registry_keys {
        validate_snapshot_against_plans(snapshot, &plan_map, false, &mut snapshot_paths)?;
    }
    for plan in &plans {
        if !snapshot_paths.contains(&normalize_registry_path(&plan.key_path)) {
            return Err(AppError::new(format!(
                "Win11Debloat 备份缺少所选功能要求的注册表快照：{}。",
                plan.key_path
            )));
        }
    }
    if plan_map.is_empty() && !backup.registry_keys.is_empty() {
        return Err(AppError::new(
            "Win11Debloat 备份包含快照，但已选功能没有允许的注册表路径。",
        ));
    }
    Ok(())
}

fn find_feature<'a>(
    catalog: &'a Win11DebloatCatalog,
    feature_id: &str,
) -> Result<&'a Win11DebloatFeature, AppError> {
    catalog
        .features
        .iter()
        .find(|feature| feature.id.eq_ignore_ascii_case(feature_id))
        .ok_or_else(|| {
            AppError::new(format!(
                "Win11Debloat 备份引用了当前功能目录中不存在的功能：{feature_id}。"
            ))
        })
}

fn resolve_registry_file<'a>(
    registry_files: &'a BTreeMap<String, Vec<Win11DebloatRegistryOperation>>,
    candidates: &[String],
) -> Result<&'a [Win11DebloatRegistryOperation], AppError> {
    for candidate in candidates {
        if let Some((_, operations)) = registry_files
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(candidate))
        {
            return Ok(operations);
        }
    }
    Err(AppError::new(format!(
        "Win11Debloat 备份验证缺少所选功能注册表资源：{}。",
        candidates.join(" 或 ")
    )))
}

fn validate_snapshot_against_plans(
    snapshot: &Win11DebloatRegistryKeySnapshot,
    plans: &BTreeMap<String, &crate::win11_debloat_regfile::Win11DebloatRegistryCapturePlan>,
    inherited_subtree_allowance: bool,
    snapshot_paths: &mut BTreeSet<String>,
) -> Result<(), AppError> {
    let path = normalize_registry_path(&snapshot.path);
    if !snapshot_paths.insert(path.clone()) {
        return Err(AppError::new(format!(
            "Win11Debloat 备份包含重复注册表快照：{}。",
            snapshot.path
        )));
    }
    let exact_plan = plans.get(&path).copied();
    let is_allowed_descendant = exact_plan.is_none()
        && (inherited_subtree_allowance
            || plans.iter().any(|(root, plan)| {
                plan.include_subkeys && path.starts_with(&format!("{root}\\"))
            }));
    if exact_plan.is_none() && !is_allowed_descendant {
        return Err(AppError::new(format!(
            "Win11Debloat 备份路径不在所选功能白名单内：{}。",
            snapshot.path
        )));
    }
    let allow_all_values =
        exact_plan.is_some_and(|plan| plan.capture_all_values) || is_allowed_descendant;
    if let Some(plan) = exact_plan {
        if !plan.include_subkeys && !snapshot.sub_keys.is_empty() {
            return Err(AppError::new(format!(
                "Win11Debloat 备份包含未授权的子键：{}。",
                snapshot.path
            )));
        }
        if snapshot.exists && !plan.capture_all_values {
            for expected_name in &plan.value_names {
                if !snapshot
                    .values
                    .iter()
                    .any(|value| value.name.eq_ignore_ascii_case(expected_name))
                {
                    return Err(AppError::new(format!(
                        "Win11Debloat 备份缺少所选功能要求的注册表值快照：{}\\{}。",
                        snapshot.path, expected_name
                    )));
                }
            }
        }
    }
    for value in &snapshot.values {
        let allowed = allow_all_values
            || exact_plan.is_some_and(|plan| {
                plan.value_names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&value.name))
            });
        if !allowed {
            return Err(AppError::new(format!(
                "Win11Debloat 备份包含未授权的注册表值：{}\\{}。",
                snapshot.path, value.name
            )));
        }
    }
    for child in &snapshot.sub_keys {
        validate_snapshot_against_plans(
            child,
            plans,
            is_allowed_descendant || exact_plan.is_some_and(|plan| plan.include_subkeys),
            snapshot_paths,
        )?;
    }
    Ok(())
}

fn normalize_registry_path(path: &str) -> String {
    path.to_lowercase()
}

fn validate_backup(backup: &Win11DebloatRegistryBackup) -> Result<(), AppError> {
    if !matches!(backup.version.as_str(), "1.0" | "1.1")
        || backup.backup_type != "RegistryState"
        || backup.created_at.len() > 128
        || (!backup.created_by.is_empty() && backup.created_by != "Win11Debloat")
        || backup.computer_name.len() > 256
        || !valid_target(&backup.target)
    {
        return Err(AppError::new("Win11Debloat 注册表备份元数据不受支持。"));
    }
    validate_unique_feature_ids(&backup.selected_features)?;
    validate_unique_feature_ids(&backup.selected_undo_features)?;
    if let Some(task_states) = &backup.telemetry_task_states {
        if !backup
            .selected_features
            .iter()
            .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry"))
        {
            return Err(AppError::new(
                "未选择 DisableTelemetry 的备份不能包含遥测计划任务状态。",
            ));
        }
        validate_win11_debloat_telemetry_task_snapshot(task_states)?;
    }
    let mut paths = BTreeSet::new();
    let mut node_count = 0;
    for snapshot in &backup.registry_keys {
        validate_snapshot(snapshot, 0, &mut node_count, &mut paths)?;
    }
    Ok(())
}

fn validate_unique_feature_ids(feature_ids: &[String]) -> Result<(), AppError> {
    let mut seen = BTreeSet::new();
    for feature_id in feature_ids {
        if feature_id.trim().is_empty()
            || feature_id.len() > 256
            || feature_id.contains('\0')
            || !seen.insert(feature_id.to_ascii_lowercase())
        {
            return Err(AppError::new("Win11Debloat 备份包含空或重复的功能 ID。"));
        }
    }
    Ok(())
}

fn valid_target(target: &str) -> bool {
    target == "DefaultUserProfile"
        || target
            .strip_prefix("CurrentUser:")
            .or_else(|| target.strip_prefix("User:"))
            .is_some_and(|user| {
                !user.trim().is_empty() && user.len() <= 512 && !user.chars().any(char::is_control)
            })
}

fn validate_snapshot(
    snapshot: &Win11DebloatRegistryKeySnapshot,
    depth: usize,
    node_count: &mut usize,
    paths: &mut BTreeSet<String>,
) -> Result<(), AppError> {
    *node_count += 1;
    if *node_count > MAX_BACKUP_NODES || depth > MAX_BACKUP_DEPTH {
        return Err(AppError::new("Win11Debloat 备份层级或节点数量超过限制。"));
    }
    validate_registry_path(&snapshot.path)?;
    if !paths.insert(snapshot.path.to_ascii_lowercase()) {
        return Err(AppError::new(format!(
            "Win11Debloat 备份包含重复注册表路径：{}。",
            snapshot.path
        )));
    }
    if !snapshot.exists && (!snapshot.values.is_empty() || !snapshot.sub_keys.is_empty()) {
        return Err(AppError::new(
            "不存在的 Win11Debloat 注册表键不能包含值或子键。",
        ));
    }
    let mut value_names = BTreeSet::new();
    for value in &snapshot.values {
        if value.name.len() > 16_384
            || value.name.contains('\0')
            || !value_names.insert(value.name.to_ascii_lowercase())
        {
            return Err(AppError::new(
                "Win11Debloat 备份包含重复或无效的注册表值名称。",
            ));
        }
        validate_value(value)?;
    }
    let mut child_names = BTreeSet::new();
    for child in &snapshot.sub_keys {
        let child_name = direct_child_name(&snapshot.path, &child.path)?;
        if !child_names.insert(child_name.to_ascii_lowercase()) {
            return Err(AppError::new("Win11Debloat 备份包含重复的直接子键。"));
        }
        validate_snapshot(child, depth + 1, node_count, paths)?;
    }
    Ok(())
}

fn validate_registry_path(path: &str) -> Result<(), AppError> {
    let (hive, subkey) = path
        .split_once('\\')
        .ok_or_else(|| AppError::new("Win11Debloat 备份注册表路径格式无效。"))?;
    if !matches!(
        hive.to_ascii_uppercase().as_str(),
        "HKEY_LOCAL_MACHINE" | "HKEY_CURRENT_USER" | "HKEY_CLASSES_ROOT" | "HKEY_USERS"
    ) || subkey.is_empty()
        || path.len() > 2048
        || path.contains('\0')
        || path.contains('/')
        || subkey
            .split('\\')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(AppError::new(format!(
            "Win11Debloat 备份包含不支持的注册表路径：{path}。"
        )));
    }
    Ok(())
}

fn direct_child_name<'a>(parent: &str, child: &'a str) -> Result<&'a str, AppError> {
    validate_registry_path(parent)?;
    validate_registry_path(child)?;
    let (parent_hive, parent_key) = parent.split_once('\\').expect("validated parent path");
    let (child_hive, child_key) = child.split_once('\\').expect("validated child path");
    if !parent_hive.eq_ignore_ascii_case(child_hive) {
        return Err(AppError::new("Win11Debloat 备份的子键跨越了注册表根键。"));
    }
    let prefix = format!("{parent_key}\\");
    let suffix = child_key
        .get(prefix.len()..)
        .filter(|_| child_key.len() > prefix.len())
        .ok_or_else(|| AppError::new("Win11Debloat 备份的子键不在父键路径内。"))?;
    if !child_key
        .get(..prefix.len())
        .is_some_and(|path_prefix| path_prefix.eq_ignore_ascii_case(&prefix))
        || suffix.contains('\\')
    {
        return Err(AppError::new("Win11Debloat 备份包含非直接子键路径。"));
    }
    Ok(suffix)
}

fn validate_value(value: &Win11DebloatRegistryValueSnapshot) -> Result<(), AppError> {
    if !value.exists {
        if value.kind.is_some() || value.data.is_some() {
            return Err(AppError::new(
                "不存在的 Win11Debloat 注册表值不能包含类型或数据。",
            ));
        }
        return Ok(());
    }
    let kind = value
        .kind
        .as_deref()
        .ok_or_else(|| AppError::new("Win11Debloat 备份值缺少注册表类型。"))?;
    let data = value
        .data
        .as_ref()
        .ok_or_else(|| AppError::new("Win11Debloat 备份值缺少数据。"))?;
    match kind.to_ascii_lowercase().as_str() {
        "string" | "expandstring" if data.is_string() => Ok(()),
        "multistring" => data
            .as_array()
            .filter(|items| items.iter().all(serde_json::Value::is_string))
            .map(|_| ())
            .ok_or_else(|| AppError::new("Win11Debloat REG_MULTI_SZ 数据格式无效。")),
        "binary" => data
            .as_array()
            .filter(|items| {
                items
                    .iter()
                    .all(|item| item.as_u64().is_some_and(|n| n <= 255))
            })
            .map(|_| ())
            .ok_or_else(|| AppError::new("Win11Debloat REG_BINARY 数据格式无效。")),
        "dword" => data
            .as_u64()
            .filter(|number| *number <= u32::MAX as u64)
            .map(|_| ())
            .ok_or_else(|| AppError::new("Win11Debloat REG_DWORD 数据格式无效。")),
        "qword" => data
            .as_u64()
            .map(|_| ())
            .ok_or_else(|| AppError::new("Win11Debloat REG_QWORD 数据格式无效。")),
        _ => Err(AppError::new(format!(
            "Win11Debloat 注册表备份值类型不受支持：{kind}。"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_win11_debloat_restore_rollback_capture_plan, parse_win11_debloat_registry_backup,
        validate_win11_debloat_backup_feature_allowlist, Win11DebloatRegistryBackup,
        Win11DebloatRegistryKeySnapshot, Win11DebloatRegistryValueSnapshot,
    };
    use crate::win11_debloat::{Win11DebloatCatalog, Win11DebloatFeature};
    use crate::win11_debloat_regfile::{
        Win11DebloatRegistryOperation, Win11DebloatRegistryOperationKind, Win11DebloatRegistryValue,
    };
    use crate::win11_debloat_telemetry_tasks::{
        Win11DebloatTelemetryTaskSnapshot, Win11DebloatTelemetryTaskStatus,
        WIN11_DEBLOAT_TELEMETRY_TASKS,
    };
    use std::collections::BTreeMap;

    fn feature_catalog() -> Win11DebloatCatalog {
        Win11DebloatCatalog {
            version: "1.0".to_owned(),
            categories: Vec::new(),
            ui_groups: Vec::new(),
            features: vec![Win11DebloatFeature {
                id: "ExampleFeature".to_owned(),
                label: "Example".to_owned(),
                tooltip: String::new(),
                category: String::new(),
                registry_key: Some("Example.reg".to_owned()),
                apply_text: String::new(),
                undo_label: None,
                apply_undo_text: None,
                registry_undo_key: Some("UndoExample.reg".to_owned()),
                requires_reboot: false,
                min_version: None,
                max_version: None,
                disable_when_applied: false,
                priority: None,
            }],
        }
    }

    fn registry_file(path: &str, value: &str) -> Vec<Win11DebloatRegistryOperation> {
        vec![Win11DebloatRegistryOperation {
            key_path: path.to_owned(),
            value_name: Some(value.to_owned()),
            kind: Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::DWord(1)),
        }]
    }

    fn registry_backup(path: &str, value_name: &str) -> Win11DebloatRegistryBackup {
        Win11DebloatRegistryBackup {
            version: "1.0".to_owned(),
            backup_type: "RegistryState".to_owned(),
            created_at: String::new(),
            created_by: String::new(),
            target: "CurrentUser:tester".to_owned(),
            computer_name: String::new(),
            selected_features: vec!["examplefeature".to_owned()],
            selected_undo_features: Vec::new(),
            registry_keys: vec![Win11DebloatRegistryKeySnapshot {
                path: path.to_owned(),
                exists: true,
                values: vec![Win11DebloatRegistryValueSnapshot {
                    name: value_name.to_owned(),
                    exists: true,
                    kind: Some("DWord".to_owned()),
                    data: Some(serde_json::json!(1)),
                }],
                sub_keys: Vec::new(),
            }],
            telemetry_task_states: None,
        }
    }

    #[test]
    fn parses_legacy_registry_state_backup_fixture() {
        let json = include_str!(
            "../../../../../scripts/thirdParty/win11Debloat/Tests/TestData/JsonFileLoading/RegistryBackup.RealStructure.json"
        );
        let backup = parse_win11_debloat_registry_backup(json).expect("legacy backup parses");
        assert_eq!(backup.backup_type, "RegistryState");
        assert_eq!(backup.selected_features.len(), 2);
        assert_eq!(backup.registry_keys.len(), 2);
        assert!(backup.telemetry_task_states.is_none());
        assert_eq!(
            backup.registry_keys[0].values[0].kind.as_deref(),
            Some("String")
        );
        let minimal = include_str!(
            "../../../../../scripts/thirdParty/win11Debloat/Tests/TestData/JsonFileLoading/RegistryBackup.Valid.json"
        );
        assert!(parse_win11_debloat_registry_backup(minimal).is_ok());
    }

    #[test]
    fn rejects_invalid_backup_paths_values_and_targets() {
        let valid = r#"{"Version":"1.0","BackupType":"RegistryState","CreatedAt":"now","CreatedBy":"Win11Debloat","Target":"CurrentUser:test","ComputerName":"TEST","SelectedFeatures":[],"RegistryKeys":[{"Path":"HKEY_CURRENT_USER\\Software\\Example","Exists":true,"Values":[],"SubKeys":[]}] }"#;
        assert!(parse_win11_debloat_registry_backup(valid).is_ok());
        for invalid in [
            valid.replace("CurrentUser:test", "UnknownTarget"),
            valid.replace("HKEY_CURRENT_USER\\\\Software", "HKEY_CURRENT_USER\\\\..\\\\Escape"),
            valid.replace("\"SubKeys\":[]", "\"SubKeys\":[{\"Path\":\"HKEY_CURRENT_USER\\\\Elsewhere\",\"Exists\":true,\"Values\":[],\"SubKeys\":[]}]") ,
        ] {
            assert!(parse_win11_debloat_registry_backup(&invalid).is_err());
        }
    }

    #[test]
    fn applies_legacy_snapshot_existence_defaults() {
        let json = r#"{"Version":"1.0","BackupType":"RegistryState","Target":"DefaultUserProfile","SelectedFeatures":["Example"],"RegistryKeys":[{"Path":"HKEY_CURRENT_USER\\Software\\Example","Exists":true,"Values":[{"Name":"Value","Kind":"String","Data":"old"}],"SubKeys":[]},{"Path":"HKEY_CURRENT_USER\\Software\\Missing","SubKeys":[]}] }"#;
        let backup = parse_win11_debloat_registry_backup(json).expect("legacy defaults parse");
        assert!(!backup.registry_keys[1].exists);
        assert!(backup.registry_keys[0].values[0].exists);
    }

    #[test]
    fn backup_telemetry_snapshot_requires_feature_and_full_fixed_allowlist() {
        let mut backup = registry_backup("HKEY_CURRENT_USER\\Software\\Allowed", "Enabled");
        backup.selected_features = vec!["DisableTelemetry".to_owned()];
        backup.telemetry_task_states = Some(
            WIN11_DEBLOAT_TELEMETRY_TASKS
                .iter()
                .map(|task| Win11DebloatTelemetryTaskSnapshot {
                    task_path: task.task_path.to_owned(),
                    task_name: task.task_name.to_owned(),
                    status: Win11DebloatTelemetryTaskStatus::Missing,
                })
                .collect(),
        );
        backup.version = "1.1".to_owned();
        let json = serde_json::to_string(&backup).expect("serialize telemetry backup");
        let parsed = parse_win11_debloat_registry_backup(&json).expect("valid telemetry backup");
        assert_eq!(parsed.version, "1.1");
        assert_eq!(parsed.telemetry_task_states.as_ref().unwrap().len(), 8);

        backup.selected_features.clear();
        assert!(serde_json::to_string(&backup)
            .ok()
            .and_then(|json| parse_win11_debloat_registry_backup(&json).ok())
            .is_none());

        backup.selected_features = vec!["DisableTelemetry".to_owned()];
        backup.telemetry_task_states.as_mut().unwrap()[0].task_name = "arbitrary".to_owned();
        assert!(serde_json::to_string(&backup)
            .ok()
            .and_then(|json| parse_win11_debloat_registry_backup(&json).ok())
            .is_none());
    }

    #[test]
    fn new_backup_version_without_optional_snapshot_remains_parseable() {
        let json = r#"{"Version":"1.1","BackupType":"RegistryState","Target":"CurrentUser:test","SelectedFeatures":["Example"],"RegistryKeys":[{"Path":"HKEY_CURRENT_USER\\Software\\Allowed","Exists":true,"Values":[{"Name":"Enabled","Exists":true,"Kind":"DWord","Data":1}],"SubKeys":[]}] }"#;
        let backup = parse_win11_debloat_registry_backup(json).expect("version 1.1 without tasks");
        assert!(backup.telemetry_task_states.is_none());
        let serialized = serde_json::to_string(&backup).expect("serialize optional field");
        assert!(!serialized.contains("TelemetryTaskStates"));
    }

    #[test]
    fn legacy_telemetry_backup_without_task_snapshot_remains_parseable() {
        let json = r#"{"Version":"1.0","BackupType":"RegistryState","Target":"CurrentUser:test","SelectedFeatures":["DisableTelemetry"],"RegistryKeys":[{"Path":"HKEY_CURRENT_USER\\Software\\Allowed","Exists":true,"Values":[{"Name":"Enabled","Exists":true,"Kind":"DWord","Data":1}],"SubKeys":[]}] }"#;
        let backup = parse_win11_debloat_registry_backup(json)
            .expect("legacy telemetry registry backup remains readable");

        assert!(backup.telemetry_task_states.is_none());
    }

    #[test]
    fn backup_allowlist_accepts_only_paths_and_values_from_selected_features() {
        let catalog = feature_catalog();
        let files = BTreeMap::from([(
            "Example.reg".to_owned(),
            registry_file("HKEY_CURRENT_USER\\Software\\Allowed", "Enabled"),
        )]);
        let matching = registry_backup("HKEY_CURRENT_USER\\Software\\Allowed", "Enabled");
        assert!(
            validate_win11_debloat_backup_feature_allowlist(&matching, &catalog, &files).is_ok()
        );

        let unexpected_path = registry_backup("HKEY_CURRENT_USER\\Software\\Other", "Enabled");
        assert!(validate_win11_debloat_backup_feature_allowlist(
            &unexpected_path,
            &catalog,
            &files
        )
        .is_err());

        let unexpected_value = registry_backup("HKEY_CURRENT_USER\\Software\\Allowed", "Other");
        assert!(validate_win11_debloat_backup_feature_allowlist(
            &unexpected_value,
            &catalog,
            &files
        )
        .is_err());

        let mut incomplete = registry_backup("HKEY_CURRENT_USER\\Software\\Allowed", "Enabled");
        incomplete.registry_keys[0].values.clear();
        assert!(
            validate_win11_debloat_backup_feature_allowlist(&incomplete, &catalog, &files).is_err()
        );
    }

    #[test]
    fn backup_allowlist_uses_sysprep_registry_resources_for_profile_targets() {
        let catalog = feature_catalog();
        let files = BTreeMap::from([(
            "Sysprep/Example.reg".to_owned(),
            registry_file("HKEY_USERS\\Default\\Software\\Allowed", "Enabled"),
        )]);
        let mut backup = registry_backup("HKEY_USERS\\Default\\Software\\Allowed", "Enabled");
        backup.target = "DefaultUserProfile".to_owned();
        assert!(validate_win11_debloat_backup_feature_allowlist(&backup, &catalog, &files).is_ok());
    }

    #[test]
    fn backup_allowlist_rejects_unknown_features_and_requires_every_capture_root() {
        let catalog = feature_catalog();
        let files = BTreeMap::from([(
            "Example.reg".to_owned(),
            registry_file("HKEY_CURRENT_USER\\Software\\Allowed", "Enabled"),
        )]);
        let mut unknown = registry_backup("HKEY_CURRENT_USER\\Software\\Allowed", "Enabled");
        unknown.selected_features = vec!["MissingFeature".to_owned()];
        assert!(
            validate_win11_debloat_backup_feature_allowlist(&unknown, &catalog, &files).is_err()
        );

        let mut missing = registry_backup("HKEY_CURRENT_USER\\Software\\Allowed", "Enabled");
        missing.registry_keys.clear();
        assert!(
            validate_win11_debloat_backup_feature_allowlist(&missing, &catalog, &files).is_err()
        );
    }

    #[test]
    fn backup_allowlist_recurses_only_below_selected_deleted_keys() {
        let catalog = feature_catalog();
        let root = "HKEY_CURRENT_USER\\Software\\Allowed";
        let files = BTreeMap::from([(
            "Example.reg".to_owned(),
            vec![Win11DebloatRegistryOperation {
                key_path: root.to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::DeleteKey,
            }],
        )]);
        let mut backup = registry_backup(root, "AnyValue");
        backup.registry_keys[0].values[0].kind = Some("String".to_owned());
        backup.registry_keys[0].values[0].data = Some(serde_json::json!("captured"));
        backup.registry_keys[0]
            .sub_keys
            .push(Win11DebloatRegistryKeySnapshot {
                path: format!("{root}\\Child"),
                exists: true,
                values: vec![Win11DebloatRegistryValueSnapshot {
                    name: "ChildValue".to_owned(),
                    exists: true,
                    kind: Some("QWord".to_owned()),
                    data: Some(serde_json::json!(42)),
                }],
                sub_keys: Vec::new(),
            });
        assert!(validate_win11_debloat_backup_feature_allowlist(&backup, &catalog, &files).is_ok());

        backup.registry_keys[0].sub_keys[0].path =
            "HKEY_CURRENT_USER\\Software\\Outside".to_owned();
        assert!(
            validate_win11_debloat_backup_feature_allowlist(&backup, &catalog, &files).is_err()
        );
    }

    #[test]
    fn restore_rollback_plan_captures_only_touched_values_and_deleted_subtrees() {
        let snapshots = vec![Win11DebloatRegistryKeySnapshot {
            path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
            exists: true,
            values: vec![Win11DebloatRegistryValueSnapshot {
                name: "Enabled".to_owned(),
                exists: true,
                kind: Some("DWord".to_owned()),
                data: Some(serde_json::json!(1)),
            }],
            sub_keys: vec![Win11DebloatRegistryKeySnapshot {
                path: "HKEY_CURRENT_USER\\Software\\Example\\Removed".to_owned(),
                exists: false,
                values: Vec::new(),
                sub_keys: Vec::new(),
            }],
        }];
        let plans = build_win11_debloat_restore_rollback_capture_plan(&snapshots);
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].key_path, "HKEY_CURRENT_USER\\Software\\Example");
        assert!(!plans[0].capture_all_values);
        assert!(!plans[0].include_subkeys);
        assert!(plans[0].value_names.contains("Enabled"));
        assert_eq!(
            plans[1].key_path,
            "HKEY_CURRENT_USER\\Software\\Example\\Removed"
        );
        assert!(plans[1].capture_all_values);
        assert!(plans[1].include_subkeys);
    }
}
