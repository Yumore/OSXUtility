use app_core::error::AppError;
use app_core::win11_debloat_backup::Win11DebloatRegistryKeySnapshot;
use app_core::win11_debloat_regfile::Win11DebloatRegistryCapturePlan;

pub const CCLEANER_ASSOCIATIONS_CONFIRMATION: &str = "RESTORE-EXPLORER-ASSOCIATIONS";

const ASSOCIATION_VALUES: &[(&str, &str, &str)] = &[
    (r"HKEY_CLASSES_ROOT\.exe", "", "exefile"),
    (
        r"HKEY_CLASSES_ROOT\.exe",
        "Content Type",
        "application/x-msdownload",
    ),
    (r"HKEY_CLASSES_ROOT\.bat", "", "batfile"),
    (r"HKEY_CLASSES_ROOT\.cmd", "", "cmdfile"),
    (r"HKEY_CLASSES_ROOT\.com", "", "comfile"),
    (r"HKEY_CLASSES_ROOT\.lnk", "", "lnkfile"),
    (
        r"HKEY_CLASSES_ROOT\exefile\shell\open\command",
        "",
        r#""%1" %*"#,
    ),
    (
        r"HKEY_CLASSES_ROOT\exefile\shell\runas\command",
        "",
        r#""%1" %*"#,
    ),
    (
        r"HKEY_CLASSES_ROOT\batfile\shell\open\command",
        "",
        r#""%1" %*"#,
    ),
    (
        r"HKEY_CLASSES_ROOT\cmdfile\shell\open\command",
        "",
        r#""%1" %*"#,
    ),
    (
        r"HKEY_CLASSES_ROOT\comfile\shell\open\command",
        "",
        r#""%1" %*"#,
    ),
    (r"HKEY_CLASSES_ROOT\lnkfile", "IsShortcut", ""),
    (r"HKEY_CLASSES_ROOT\Directory\shell", "", "none"),
    (r"HKEY_CLASSES_ROOT\Directory\shell\open", "", "none"),
    (
        r"HKEY_CLASSES_ROOT\Directory\shell\open\command",
        "",
        r#"explorer.exe "%1""#,
    ),
    (r"HKEY_CLASSES_ROOT\Folder\shell", "", "none"),
    (r"HKEY_CLASSES_ROOT\Folder\shell\open", "", "none"),
    (
        r"HKEY_CLASSES_ROOT\Folder\shell\open\command",
        "",
        r#"explorer.exe "%1""#,
    ),
    (r"HKEY_CLASSES_ROOT\Drive\shell", "", "none"),
    (r"HKEY_CLASSES_ROOT\Drive\shell\open", "", "none"),
    (
        r"HKEY_CLASSES_ROOT\Drive\shell\open\command",
        "",
        r#"explorer.exe "%1""#,
    ),
];

const USER_OVERRIDE_KEYS: &[&str] = &[
    r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.exe\UserChoice",
    r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.bat\UserChoice",
    r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.cmd\UserChoice",
    r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.com\UserChoice",
    r"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.lnk\UserChoice",
    r"HKEY_CURRENT_USER\Software\Classes\.exe",
    r"HKEY_CURRENT_USER\Software\Classes\.bat",
    r"HKEY_CURRENT_USER\Software\Classes\.cmd",
    r"HKEY_CURRENT_USER\Software\Classes\.com",
    r"HKEY_CURRENT_USER\Software\Classes\.lnk",
    r"HKEY_CURRENT_USER\Software\Classes\Directory\shell",
    r"HKEY_CURRENT_USER\Software\Classes\Folder\shell",
    r"HKEY_CURRENT_USER\Software\Classes\Drive\shell",
];

pub(crate) fn association_snapshot_paths() -> Vec<String> {
    let mut paths = Vec::new();
    for (path, _, _) in ASSOCIATION_VALUES {
        if !paths
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(path))
        {
            paths.push((*path).to_owned());
        }
    }
    paths.extend(USER_OVERRIDE_KEYS.iter().map(|path| (*path).to_owned()));
    paths
}

pub fn restore_default_explorer_associations(confirmation: &str) -> Result<String, AppError> {
    if confirmation != CCLEANER_ASSOCIATIONS_CONFIRMATION {
        return Err(AppError::new("恢复默认关联的确认短语不匹配。"));
    }
    #[cfg(windows)]
    {
        apply_default_associations()
    }
    #[cfg(not(windows))]
    {
        Err(AppError::new("恢复资源管理器默认关联仅支持 Windows。"))
    }
}

#[cfg(windows)]
fn apply_default_associations() -> Result<String, AppError> {
    let paths = association_snapshot_paths();
    let plans = paths
        .iter()
        .map(|path| Win11DebloatRegistryCapturePlan {
            key_path: path.clone(),
            capture_all_values: true,
            value_names: Default::default(),
            include_subkeys: true,
        })
        .collect::<Vec<_>>();
    let mut snapshots = crate::capture_win11_debloat_registry_snapshots(&plans)?;
    if snapshots.len() != paths.len() {
        return Err(AppError::new("关联快照数量与固定写入计划不一致。"));
    }
    for (path, name, value) in ASSOCIATION_VALUES {
        let snapshot = snapshots
            .iter_mut()
            .find(|snapshot| snapshot.path.eq_ignore_ascii_case(path))
            .ok_or_else(|| AppError::new("关联快照缺少固定写入目标。"))?;
        apply_string_value(snapshot, path, name, value)?;
    }
    for snapshot in &mut snapshots {
        if USER_OVERRIDE_KEYS
            .iter()
            .any(|path| snapshot.path.eq_ignore_ascii_case(path))
        {
            snapshot.exists = false;
            snapshot.values.clear();
            snapshot.sub_keys.clear();
        }
    }
    crate::restore_ccleaner_association_snapshots(&snapshots)?;
    let notify = notify_shell_association_change();
    Ok(match notify {
        Ok(()) => "资源管理器默认关联已恢复，并已广播刷新通知。".to_owned(),
        Err(error) => format!("资源管理器默认关联已恢复，但刷新通知失败：{error}"),
    })
}

#[cfg(not(windows))]
fn apply_default_associations() -> Result<String, AppError> {
    Err(AppError::new("恢复资源管理器默认关联仅支持 Windows。"))
}

fn apply_string_value(
    snapshot: &mut Win11DebloatRegistryKeySnapshot,
    path: &str,
    name: &str,
    value: &str,
) -> Result<(), AppError> {
    if !snapshot.path.eq_ignore_ascii_case(path) {
        return Err(AppError::new("关联快照路径与固定写入计划不匹配。"));
    }
    snapshot.exists = true;
    if let Some(existing) = snapshot
        .values
        .iter_mut()
        .find(|item| item.name.eq_ignore_ascii_case(name))
    {
        existing.exists = true;
        existing.kind = Some("String".to_owned());
        existing.data = Some(serde_json::Value::String(value.to_owned()));
    } else {
        snapshot.values.push(
            app_core::win11_debloat_backup::Win11DebloatRegistryValueSnapshot {
                name: name.to_owned(),
                exists: true,
                kind: Some("String".to_owned()),
                data: Some(serde_json::Value::String(value.to_owned())),
            },
        );
    }
    Ok(())
}

#[cfg(windows)]
fn notify_shell_association_change() -> Result<(), AppError> {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

#[cfg(not(windows))]
fn notify_shell_association_change() -> Result<(), AppError> {
    Err(AppError::new("资源管理器关联刷新仅支持 Windows。"))
}

#[cfg(test)]
mod tests {
    use super::{
        apply_string_value, association_snapshot_paths, ASSOCIATION_VALUES, USER_OVERRIDE_KEYS,
    };
    use app_core::win11_debloat_backup::{
        Win11DebloatRegistryKeySnapshot, Win11DebloatRegistryValueSnapshot,
    };

    #[test]
    fn fixed_association_plan_covers_expected_roots_and_is_unique() {
        let paths = association_snapshot_paths()
            .into_iter()
            .map(|path| path.to_ascii_lowercase())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(paths.len(), association_snapshot_paths().len());
        assert_eq!(ASSOCIATION_VALUES.len(), 21);
        assert_eq!(USER_OVERRIDE_KEYS.len(), 13);
        assert_eq!(association_snapshot_paths().len(), 33);
        assert!(ASSOCIATION_VALUES
            .iter()
            .all(|(path, _, _)| path.starts_with("HKEY_CLASSES_ROOT\\")));
        assert!(USER_OVERRIDE_KEYS
            .iter()
            .all(|path| path.starts_with("HKEY_CURRENT_USER\\")));
    }

    #[test]
    fn association_values_replace_existing_case_insensitively_and_preserve_other_values() {
        let mut snapshot = Win11DebloatRegistryKeySnapshot {
            path: r"HKEY_CLASSES_ROOT\.exe".to_owned(),
            exists: true,
            values: vec![
                Win11DebloatRegistryValueSnapshot {
                    name: "content type".to_owned(),
                    exists: true,
                    kind: Some("String".to_owned()),
                    data: Some(serde_json::Value::String("old".to_owned())),
                },
                Win11DebloatRegistryValueSnapshot {
                    name: "Custom".to_owned(),
                    exists: true,
                    kind: Some("String".to_owned()),
                    data: Some(serde_json::Value::String("keep".to_owned())),
                },
            ],
            sub_keys: Vec::new(),
        };
        apply_string_value(
            &mut snapshot,
            r"HKEY_CLASSES_ROOT\.exe",
            "Content Type",
            "application/x-msdownload",
        )
        .unwrap();
        assert_eq!(snapshot.values.len(), 2);
        assert_eq!(
            snapshot.values[0].data,
            Some(serde_json::Value::String(
                "application/x-msdownload".to_owned()
            ))
        );
        assert_eq!(
            snapshot.values[1].data,
            Some(serde_json::Value::String("keep".to_owned()))
        );
        assert!(
            apply_string_value(&mut snapshot, r"HKEY_CLASSES_ROOT\.bat", "", "batfile").is_err()
        );
    }

    #[test]
    fn missing_association_key_becomes_a_minimal_key_with_the_requested_default() {
        let mut snapshot = Win11DebloatRegistryKeySnapshot {
            path: r"HKEY_CLASSES_ROOT\Directory\shell".to_owned(),
            exists: false,
            values: Vec::new(),
            sub_keys: Vec::new(),
        };
        apply_string_value(
            &mut snapshot,
            r"HKEY_CLASSES_ROOT\Directory\shell",
            "",
            "none",
        )
        .unwrap();
        assert!(snapshot.exists);
        assert_eq!(snapshot.values.len(), 1);
        assert_eq!(snapshot.values[0].name, "");
        assert_eq!(
            snapshot.values[0].data,
            Some(serde_json::Value::String("none".to_owned()))
        );
    }

    #[test]
    fn association_restore_rejects_a_wrong_confirmation_before_platform_access() {
        assert!(super::restore_default_explorer_associations("wrong phrase").is_err());
    }
}
