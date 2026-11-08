use crate::win11_debloat::Win11DebloatUiGroup;
use crate::win11_debloat_backup::{
    Win11DebloatRegistryKeySnapshot, Win11DebloatRegistryValueSnapshot,
};
use crate::win11_debloat_regfile::{
    Win11DebloatRegistryOperation, Win11DebloatRegistryOperationKind, Win11DebloatRegistryValue,
};
use std::collections::BTreeMap;

pub const WIN11_DEBLOAT_SPECIAL_FEATURE_IDS: [&str; 4] = [
    "DisableWidgets",
    "DisableStoreSearchSuggestions",
    "EnableWindowsSandbox",
    "EnableWindowsSubsystemForLinux",
];

/// Target scope for the special system-state probes whose frozen PowerShell
/// behavior depends on the selected deployment target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Win11DebloatSystemStateContext {
    CurrentUser,
    Sysprep,
}

/// A read-only detection result for one feature in the frozen Win11Debloat catalog.
/// `Unknown` is kept distinct from a confirmed not-applied state so callers can
/// preserve the user's saved selection when the platform query fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Win11DebloatSystemFeatureState {
    Applied,
    NotApplied,
    Unknown(String),
}

impl Win11DebloatSystemFeatureState {
    pub fn from_applied_result(result: Result<bool, String>) -> Self {
        match result {
            Ok(true) => Self::Applied,
            Ok(false) => Self::NotApplied,
            Err(error) => Self::Unknown(error),
        }
    }

    pub fn applied(&self) -> Option<bool> {
        match self {
            Self::Applied => Some(true),
            Self::NotApplied => Some(false),
            Self::Unknown(_) => None,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Unknown(error) => Some(error),
            Self::Applied | Self::NotApplied => None,
        }
    }
}

/// Combines required optional-feature probes using three-valued AND semantics.
/// Any unresolved component keeps the aggregate unknown so callers can surface
/// the query failure; once every component is known, a disabled feature makes
/// the aggregate false.
pub fn win11_debloat_all_features_enabled(
    states: &[Win11DebloatSystemFeatureState],
) -> Win11DebloatSystemFeatureState {
    if states.is_empty() {
        return Win11DebloatSystemFeatureState::Unknown(
            "未查询到任何必需的 Windows 可选功能状态。".to_owned(),
        );
    }
    let errors = states
        .iter()
        .filter_map(Win11DebloatSystemFeatureState::error)
        .collect::<Vec<_>>();
    if !errors.is_empty() {
        return Win11DebloatSystemFeatureState::Unknown(errors.join("；"));
    }
    if states
        .iter()
        .any(|state| matches!(state, Win11DebloatSystemFeatureState::NotApplied))
    {
        Win11DebloatSystemFeatureState::NotApplied
    } else {
        Win11DebloatSystemFeatureState::Applied
    }
}

/// Returns whether the captured registry state satisfies every operation in a feature's
/// apply .reg file, matching Win11Debloat's `Test-FeatureApplied` behavior for
/// registry-backed features.
pub fn is_win11_debloat_registry_feature_applied(
    operations: &[Win11DebloatRegistryOperation],
    snapshots: &[Win11DebloatRegistryKeySnapshot],
) -> bool {
    if operations.is_empty() {
        return false;
    }

    operations.iter().all(|operation| {
        // The frozen PowerShell state probe ignores key-creation operations; preserve its
        // behavior even when no registry snapshot for that path is available.
        if matches!(
            &operation.kind,
            &Win11DebloatRegistryOperationKind::CreateKey
        ) {
            return true;
        }
        let Some(key) = find_snapshot(snapshots, &operation.key_path) else {
            return false;
        };
        match &operation.kind {
            Win11DebloatRegistryOperationKind::CreateKey => key.exists,
            Win11DebloatRegistryOperationKind::DeleteKey => !key.exists,
            Win11DebloatRegistryOperationKind::DeleteValue => {
                if !key.exists {
                    return true;
                }
                find_value(key, operation.value_name.as_deref().unwrap_or_default())
                    .is_some_and(|value| !value.exists)
            }
            Win11DebloatRegistryOperationKind::SetValue(expected) => {
                if !key.exists {
                    return false;
                }
                find_value(key, operation.value_name.as_deref().unwrap_or_default())
                    .is_some_and(|actual| registry_value_matches(expected, actual))
            }
        }
    })
}

/// Returns the 1-based matching option index for a Win11Debloat UI group, or 0
/// when no option's complete feature set is known to be applied.
pub fn current_win11_debloat_group_active_index(
    group: &Win11DebloatUiGroup,
    feature_states: &BTreeMap<String, bool>,
) -> usize {
    group
        .values
        .iter()
        .position(|value| {
            value.feature_ids.iter().all(|feature_id| {
                feature_states.iter().any(|(known_id, applied)| {
                    known_id.eq_ignore_ascii_case(feature_id) && *applied
                })
            })
        })
        .map_or(0, |index| index + 1)
}

fn find_snapshot<'a>(
    roots: &'a [Win11DebloatRegistryKeySnapshot],
    path: &str,
) -> Option<&'a Win11DebloatRegistryKeySnapshot> {
    let mut pending = roots.iter().collect::<Vec<_>>();
    while let Some(snapshot) = pending.pop() {
        if snapshot.path.eq_ignore_ascii_case(path) {
            return Some(snapshot);
        }
        pending.extend(snapshot.sub_keys.iter());
    }
    None
}

fn find_value<'a>(
    key: &'a Win11DebloatRegistryKeySnapshot,
    name: &str,
) -> Option<&'a Win11DebloatRegistryValueSnapshot> {
    key.values
        .iter()
        .find(|value| value.name.eq_ignore_ascii_case(name))
}

fn registry_value_matches(
    expected: &Win11DebloatRegistryValue,
    actual: &Win11DebloatRegistryValueSnapshot,
) -> bool {
    if !actual.exists {
        return false;
    }
    match expected {
        Win11DebloatRegistryValue::String(expected) => {
            actual
                .kind
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("String"))
                && actual
                    .data
                    .as_ref()
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| value.eq_ignore_ascii_case(expected))
        }
        Win11DebloatRegistryValue::DWord(expected) => {
            actual
                .kind
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("DWord"))
                && actual.data.as_ref().and_then(serde_json::Value::as_u64)
                    == Some(u64::from(*expected))
        }
        Win11DebloatRegistryValue::Binary(expected) => {
            actual
                .kind
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("Binary"))
                && actual
                    .data
                    .as_ref()
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|value| {
                        value.len() == expected.len()
                            && value.iter().zip(expected).all(|(actual, expected)| {
                                actual.as_u64() == Some(u64::from(*expected))
                            })
                    })
        }
    }
}

#[cfg(test)]
mod special_feature_state_tests {
    use super::{
        win11_debloat_all_features_enabled, Win11DebloatSystemFeatureState as State,
        WIN11_DEBLOAT_SPECIAL_FEATURE_IDS,
    };

    #[test]
    fn special_feature_ids_match_the_frozen_catalog() {
        assert_eq!(
            WIN11_DEBLOAT_SPECIAL_FEATURE_IDS,
            [
                "DisableWidgets",
                "DisableStoreSearchSuggestions",
                "EnableWindowsSandbox",
                "EnableWindowsSubsystemForLinux",
            ]
        );
    }

    #[test]
    fn detected_state_keeps_unknown_separate_from_false() {
        assert_eq!(State::from_applied_result(Ok(true)), State::Applied);
        assert_eq!(State::from_applied_result(Ok(false)), State::NotApplied);
        let unknown = State::from_applied_result(Err("access denied".to_owned()));
        assert_eq!(unknown.applied(), None);
        assert_eq!(unknown.error(), Some("access denied"));
    }

    #[test]
    fn required_feature_aggregate_preserves_any_unknown_component() {
        assert_eq!(
            win11_debloat_all_features_enabled(&[State::Applied, State::Applied]),
            State::Applied
        );
        assert_eq!(
            win11_debloat_all_features_enabled(&[
                State::Applied,
                State::NotApplied,
                State::Unknown("query failed".to_owned()),
            ]),
            State::Unknown("query failed".to_owned())
        );
        assert_eq!(
            win11_debloat_all_features_enabled(&[
                State::Applied,
                State::Unknown("WSL query failed".to_owned()),
            ]),
            State::Unknown("WSL query failed".to_owned())
        );
        assert!(matches!(
            win11_debloat_all_features_enabled(&[]),
            State::Unknown(_)
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        current_win11_debloat_group_active_index, is_win11_debloat_registry_feature_applied,
    };
    use crate::win11_debloat::{Win11DebloatUiGroup, Win11DebloatUiGroupValue};
    use crate::win11_debloat_backup::{
        Win11DebloatRegistryKeySnapshot, Win11DebloatRegistryValueSnapshot,
    };
    use crate::win11_debloat_regfile::{
        Win11DebloatRegistryOperation, Win11DebloatRegistryOperationKind, Win11DebloatRegistryValue,
    };
    use std::collections::BTreeMap;

    fn key_snapshot(
        path: &str,
        exists: bool,
        values: Vec<Win11DebloatRegistryValueSnapshot>,
    ) -> Win11DebloatRegistryKeySnapshot {
        Win11DebloatRegistryKeySnapshot {
            path: path.to_owned(),
            exists,
            values,
            sub_keys: Vec::new(),
        }
    }

    fn value_snapshot(
        name: &str,
        exists: bool,
        kind: Option<&str>,
        data: Option<serde_json::Value>,
    ) -> Win11DebloatRegistryValueSnapshot {
        Win11DebloatRegistryValueSnapshot {
            name: name.to_owned(),
            exists,
            kind: kind.map(str::to_owned),
            data,
        }
    }

    fn operation(
        path: &str,
        value_name: Option<&str>,
        kind: Win11DebloatRegistryOperationKind,
    ) -> Win11DebloatRegistryOperation {
        Win11DebloatRegistryOperation {
            key_path: path.to_owned(),
            value_name: value_name.map(str::to_owned),
            kind,
        }
    }

    #[test]
    fn feature_state_matches_create_delete_and_value_operations() {
        let path = r"HKEY_CURRENT_USER\Software\Example";
        let mut root = key_snapshot(r"HKEY_CURRENT_USER\Software", true, Vec::new());
        root.sub_keys.push(key_snapshot(
            path,
            true,
            vec![
                value_snapshot("Enabled", true, Some("DWord"), Some(serde_json::json!(1))),
                value_snapshot("Title", true, Some("String"), Some(serde_json::json!("on"))),
                value_snapshot(
                    "Bytes",
                    true,
                    Some("Binary"),
                    Some(serde_json::json!([1, 2, 255])),
                ),
                value_snapshot("Removed", false, None, None),
            ],
        ));
        root.sub_keys.push(key_snapshot(
            r"HKEY_CURRENT_USER\Software\Deleted",
            false,
            Vec::new(),
        ));
        let snapshots = [root];
        let operations = [
            operation(path, None, Win11DebloatRegistryOperationKind::CreateKey),
            operation(
                path,
                Some("enabled"),
                Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::DWord(1)),
            ),
            operation(
                path,
                Some("TITLE"),
                Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::String(
                    "ON".to_owned(),
                )),
            ),
            operation(
                path,
                Some("Bytes"),
                Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::Binary(
                    vec![1, 2, 255],
                )),
            ),
            operation(
                path,
                Some("Removed"),
                Win11DebloatRegistryOperationKind::DeleteValue,
            ),
            operation(
                r"HKEY_CURRENT_USER\Software\Deleted",
                None,
                Win11DebloatRegistryOperationKind::DeleteKey,
            ),
        ];
        assert!(is_win11_debloat_registry_feature_applied(
            &operations,
            &snapshots
        ));
        assert!(is_win11_debloat_registry_feature_applied(
            &[operation(
                path,
                None,
                Win11DebloatRegistryOperationKind::CreateKey
            )],
            &[]
        ));

        let wrong_data = [key_snapshot(
            path,
            true,
            vec![value_snapshot(
                "Enabled",
                true,
                Some("DWord"),
                Some(serde_json::json!(0)),
            )],
        )];
        assert!(!is_win11_debloat_registry_feature_applied(
            &[operation(
                path,
                Some("Enabled"),
                Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::DWord(1))
            )],
            &wrong_data
        ));
    }

    #[test]
    fn deleted_value_in_absent_key_matches_but_unavailable_snapshot_does_not() {
        let path = r"HKEY_CURRENT_USER\Software\Missing";
        let deletion = operation(
            path,
            Some("Value"),
            Win11DebloatRegistryOperationKind::DeleteValue,
        );
        assert!(is_win11_debloat_registry_feature_applied(
            std::slice::from_ref(&deletion),
            &[key_snapshot(path, false, Vec::new())]
        ));
        assert!(!is_win11_debloat_registry_feature_applied(&[deletion], &[]));
        assert!(!is_win11_debloat_registry_feature_applied(&[], &[]));
    }

    #[test]
    fn group_index_is_one_based_and_requires_every_feature() {
        let group = Win11DebloatUiGroup {
            id: "Taskbar".to_owned(),
            label: "Taskbar".to_owned(),
            tooltip: String::new(),
            category: "Personalization".to_owned(),
            priority: None,
            values: vec![
                Win11DebloatUiGroupValue {
                    label: "Default".to_owned(),
                    feature_ids: vec!["KeepA".to_owned()],
                },
                Win11DebloatUiGroupValue {
                    label: "Compact".to_owned(),
                    feature_ids: vec!["HideSearch".to_owned(), "AlignLeft".to_owned()],
                },
            ],
        };
        assert_eq!(
            current_win11_debloat_group_active_index(
                &group,
                &BTreeMap::from([
                    ("HideSearch".to_owned(), true),
                    ("AlignLeft".to_owned(), true),
                ])
            ),
            2
        );
        assert_eq!(
            current_win11_debloat_group_active_index(
                &group,
                &BTreeMap::from([("HideSearch".to_owned(), true)])
            ),
            0
        );
    }
}
