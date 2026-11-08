use crate::error::AppError;
use std::collections::{BTreeSet, HashMap};

pub const MAX_WIN11_DEBLOAT_REGFILE_BYTES: usize = 1024 * 1024;
pub const MAX_WIN11_DEBLOAT_REG_OPERATIONS: usize = 20_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Win11DebloatRegistryValue {
    String(String),
    DWord(u32),
    Binary(Vec<u8>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Win11DebloatRegistryOperationKind {
    CreateKey,
    DeleteKey,
    DeleteValue,
    SetValue(Win11DebloatRegistryValue),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatRegistryOperation {
    pub key_path: String,
    pub value_name: Option<String>,
    pub kind: Win11DebloatRegistryOperationKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatRegistryCapturePlan {
    pub key_path: String,
    pub include_subkeys: bool,
    pub capture_all_values: bool,
    pub value_names: BTreeSet<String>,
}

pub fn build_win11_debloat_capture_plan(
    operations: &[Win11DebloatRegistryOperation],
) -> Vec<Win11DebloatRegistryCapturePlan> {
    let mut plans = HashMap::<String, Win11DebloatRegistryCapturePlan>::new();
    for operation in operations {
        let normalized_path = operation.key_path.to_lowercase();
        let plan =
            plans
                .entry(normalized_path)
                .or_insert_with(|| Win11DebloatRegistryCapturePlan {
                    key_path: operation.key_path.clone(),
                    include_subkeys: false,
                    capture_all_values: false,
                    value_names: BTreeSet::new(),
                });
        match &operation.kind {
            Win11DebloatRegistryOperationKind::DeleteKey => {
                plan.include_subkeys = true;
                plan.capture_all_values = true;
                plan.value_names.clear();
            }
            Win11DebloatRegistryOperationKind::DeleteValue
            | Win11DebloatRegistryOperationKind::SetValue(_) => {
                if !plan.capture_all_values {
                    let name = operation.value_name.clone().unwrap_or_default();
                    if !plan
                        .value_names
                        .iter()
                        .any(|existing| existing.to_lowercase() == name.to_lowercase())
                    {
                        plan.value_names.insert(name);
                    }
                }
            }
            Win11DebloatRegistryOperationKind::CreateKey => {}
        }
    }
    let mut plans = plans.into_values().collect::<Vec<_>>();
    plans.sort_by(|left, right| {
        left.key_path
            .to_ascii_lowercase()
            .cmp(&right.key_path.to_ascii_lowercase())
    });
    let parent_plans = plans.clone();
    plans.retain(|candidate| {
        !parent_plans.iter().any(|parent| {
            parent.include_subkeys
                && !parent.key_path.eq_ignore_ascii_case(&candidate.key_path)
                && is_registry_path_descendant(&candidate.key_path, &parent.key_path)
        })
    });
    plans
}

fn is_registry_path_descendant(path: &str, parent: &str) -> bool {
    path.to_lowercase()
        .strip_prefix(&format!("{}\\", parent.to_lowercase()))
        .is_some()
}

pub fn parse_win11_debloat_regfile(
    contents: &str,
) -> Result<Vec<Win11DebloatRegistryOperation>, AppError> {
    if contents.len() > MAX_WIN11_DEBLOAT_REGFILE_BYTES {
        return Err(AppError::new("Win11Debloat 注册表文件超过 1 MiB 限制。"));
    }
    let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let mut lines = Vec::new();
    let raw_lines = contents.lines().collect::<Vec<_>>();
    let mut index = 0;
    while index < raw_lines.len() {
        let mut line = raw_lines[index].trim().to_owned();
        while line.ends_with('\\') {
            line.pop();
            index += 1;
            let continuation = raw_lines
                .get(index)
                .ok_or_else(|| AppError::new("Win11Debloat 注册表文件存在截断的续行。"))?;
            line.push_str(continuation.trim());
        }
        lines.push(line);
        index += 1;
    }
    if !lines
        .iter()
        .any(|line| line.eq_ignore_ascii_case("Windows Registry Editor Version 5.00"))
    {
        return Err(AppError::new("Win11Debloat 注册表文件缺少有效版本头。"));
    }

    let mut current_key: Option<String> = None;
    let mut operations = Vec::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with(';')
            || line.starts_with('#')
            || line.eq_ignore_ascii_case("Windows Registry Editor Version 5.00")
        {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let section = &line[1..line.len() - 1];
            let (deleted, path) = section
                .strip_prefix('-')
                .map_or((false, section), |path| (true, path));
            let path = validate_registry_key_path(path)?;
            current_key = Some(path.to_owned());
            if deleted {
                operations.push(Win11DebloatRegistryOperation {
                    key_path: path.to_owned(),
                    value_name: None,
                    kind: Win11DebloatRegistryOperationKind::DeleteKey,
                });
            } else {
                operations.push(Win11DebloatRegistryOperation {
                    key_path: path.to_owned(),
                    value_name: None,
                    kind: Win11DebloatRegistryOperationKind::CreateKey,
                });
            }
            if operations.len() > MAX_WIN11_DEBLOAT_REG_OPERATIONS {
                return Err(AppError::new(
                    "Win11Debloat 注册表操作数超过 20,000 项限制。",
                ));
            }
            continue;
        }
        let key_path = current_key
            .as_deref()
            .ok_or_else(|| AppError::new("Win11Debloat 注册表值没有所属键。"))?;
        if line.starts_with('[') {
            return Err(AppError::new("Win11Debloat 注册表键区段格式无效。"));
        }
        let (name, value) = split_registry_assignment(line)?;
        let kind = parse_registry_value(value)?;
        operations.push(Win11DebloatRegistryOperation {
            key_path: key_path.to_owned(),
            value_name: name,
            kind,
        });
        if operations.len() > MAX_WIN11_DEBLOAT_REG_OPERATIONS {
            return Err(AppError::new(
                "Win11Debloat 注册表操作数超过 20,000 项限制。",
            ));
        }
    }
    if operations.is_empty() {
        return Err(AppError::new("Win11Debloat 注册表文件不包含有效操作。"));
    }
    Ok(operations)
}

fn validate_registry_key_path(path: &str) -> Result<&str, AppError> {
    let (root, subkey) = path
        .split_once('\\')
        .ok_or_else(|| AppError::new("Win11Debloat 注册表路径缺少根键或子路径。"))?;
    if !matches!(
        root.to_ascii_uppercase().as_str(),
        "HKEY_LOCAL_MACHINE" | "HKEY_CURRENT_USER" | "HKEY_CLASSES_ROOT" | "HKEY_USERS"
    ) || subkey.is_empty()
        || path.contains('\0')
        || subkey
            .split('\\')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(AppError::new(format!(
            "Win11Debloat 注册表路径不受支持：{path}。"
        )));
    }
    Ok(path)
}

fn split_registry_assignment(line: &str) -> Result<(Option<String>, &str), AppError> {
    if let Some(value) = line
        .strip_prefix('@')
        .and_then(|line| line.strip_prefix('='))
    {
        return Ok((None, value.trim()));
    }
    let rest = line
        .strip_prefix('"')
        .ok_or_else(|| AppError::new("Win11Debloat 注册表值名称格式无效。"))?;
    let mut escaped = false;
    for (offset, character) in rest.char_indices() {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == '"' {
            let name = &rest[..offset];
            let suffix = rest[offset + character.len_utf8()..].trim_start();
            let value = suffix
                .strip_prefix('=')
                .ok_or_else(|| AppError::new("Win11Debloat 注册表赋值缺少等号。"))?;
            return Ok((Some(unescape_registry_string(name)?), value.trim()));
        }
    }
    Err(AppError::new("Win11Debloat 注册表值名称未闭合。"))
}

fn parse_registry_value(value: &str) -> Result<Win11DebloatRegistryOperationKind, AppError> {
    if value == "-" {
        return Ok(Win11DebloatRegistryOperationKind::DeleteValue);
    }
    if let Some(hex) = value.strip_prefix("dword:") {
        if hex.is_empty() || hex.len() > 8 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(AppError::new("Win11Debloat REG_DWORD 格式无效。"));
        }
        let number = u32::from_str_radix(hex, 16)
            .map_err(|_| AppError::new("Win11Debloat REG_DWORD 值超出范围。"))?;
        return Ok(Win11DebloatRegistryOperationKind::SetValue(
            Win11DebloatRegistryValue::DWord(number),
        ));
    }
    if value.starts_with('"') && value.ends_with('"') && value.len() >= 2 {
        return Ok(Win11DebloatRegistryOperationKind::SetValue(
            Win11DebloatRegistryValue::String(unescape_registry_string(
                &value[1..value.len() - 1],
            )?),
        ));
    }
    if let Some(hex) = value.strip_prefix("hex:") {
        let bytes = parse_hex_bytes(hex)?;
        return Ok(Win11DebloatRegistryOperationKind::SetValue(
            Win11DebloatRegistryValue::Binary(bytes),
        ));
    }
    Err(AppError::new(format!(
        "Win11Debloat 注册表值类型暂不支持：{}。",
        value.split(':').next().unwrap_or(value)
    )))
}

fn parse_hex_bytes(value: &str) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::new();
    for chunk in value.split(',') {
        let chunk = chunk.trim();
        if chunk.is_empty()
            || chunk.len() > 2
            || !chunk.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(AppError::new("Win11Debloat REG_BINARY 数据格式无效。"));
        }
        bytes.push(
            u8::from_str_radix(chunk, 16)
                .map_err(|_| AppError::new("Win11Debloat REG_BINARY 字节格式无效。"))?,
        );
    }
    if bytes.is_empty() {
        return Err(AppError::new("Win11Debloat REG_BINARY 数据为空。"));
    }
    Ok(bytes)
}

fn unescape_registry_string(value: &str) -> Result<String, AppError> {
    let mut output = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => output.push('\\'),
            Some('"') => output.push('"'),
            _ => return Err(AppError::new("Win11Debloat 注册表字符串转义格式无效。")),
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{
        build_win11_debloat_capture_plan, parse_win11_debloat_regfile,
        Win11DebloatRegistryOperation, Win11DebloatRegistryOperationKind,
        Win11DebloatRegistryValue,
    };

    #[test]
    fn parses_registry_editor_values_and_key_deletions() {
        let operations = parse_win11_debloat_regfile(
            "Windows Registry Editor Version 5.00\n\n[HKEY_CURRENT_USER\\Software\\Example]\n@=\"default\"\n\"Text\"=\"a\\\\b\\\"c\"\n\"Number\"=dword:0000002a\n\"Data\"=hex:90,12,07,80\n\"Removed\"=-\n[-HKEY_CURRENT_USER\\Software\\Example\\Old]\n",
        )
        .expect("parse supported registry operations");
        assert_eq!(operations.len(), 7);
        assert_eq!(
            operations[0].kind,
            Win11DebloatRegistryOperationKind::CreateKey
        );
        assert_eq!(operations[1].value_name, None);
        assert_eq!(
            operations[2].kind,
            Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::String(
                "a\\b\"c".to_owned()
            ))
        );
        assert_eq!(
            operations[3].kind,
            Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::DWord(42))
        );
        assert_eq!(
            operations[4].kind,
            Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::Binary(vec![
                0x90, 0x12, 0x07, 0x80
            ]))
        );
        assert_eq!(
            operations[5].kind,
            Win11DebloatRegistryOperationKind::DeleteValue
        );
        assert_eq!(
            operations[6].kind,
            Win11DebloatRegistryOperationKind::DeleteKey
        );
    }

    #[test]
    fn rejects_unsupported_hives_types_and_malformed_inputs() {
        for input in [
            "[HKEY_CURRENT_USER\\Software\\Example]\n\"A\"=dword:1",
            "Windows Registry Editor Version 5.00\n[HKEY_CURRENT_USER\\..\\Escape]\n\"A\"=\"x\"",
            "Windows Registry Editor Version 5.00\n[HKEY_CURRENT_USER\\Software\\Example]\n\"A\"=hex(2):61,00",
            "Windows Registry Editor Version 5.00\n[HKEY_CURRENT_USER\\Software\\Example]\n\"A\"=hex:GG",
        ] {
            assert!(parse_win11_debloat_regfile(input).is_err(), "{input}");
        }
    }

    #[test]
    fn capture_plan_merges_keys_case_insensitively_and_snapshots_deleted_subtrees() {
        let key = "HKEY_CURRENT_USER\\Software\\Example";
        let operations = vec![
            Win11DebloatRegistryOperation {
                key_path: key.to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::CreateKey,
            },
            Win11DebloatRegistryOperation {
                key_path: key.to_owned(),
                value_name: Some("Enabled".to_owned()),
                kind: Win11DebloatRegistryOperationKind::SetValue(
                    Win11DebloatRegistryValue::DWord(1),
                ),
            },
            Win11DebloatRegistryOperation {
                key_path: key.to_ascii_lowercase(),
                value_name: Some("enabled".to_owned()),
                kind: Win11DebloatRegistryOperationKind::DeleteValue,
            },
            Win11DebloatRegistryOperation {
                key_path: key.to_ascii_lowercase(),
                value_name: Some("Removed".to_owned()),
                kind: Win11DebloatRegistryOperationKind::DeleteValue,
            },
            Win11DebloatRegistryOperation {
                key_path: "HKEY_CURRENT_USER\\Software\\Example\\Child".to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::DeleteKey,
            },
        ];
        let plans = build_win11_debloat_capture_plan(&operations);
        assert_eq!(plans.len(), 2);
        let parent = plans
            .iter()
            .find(|plan| plan.key_path.eq_ignore_ascii_case(key))
            .expect("parent key plan");
        assert_eq!(parent.value_names.len(), 2);
        assert!(parent.value_names.contains("Enabled"));
        assert!(parent.value_names.contains("Removed"));
        let child = plans
            .iter()
            .find(|plan| plan.key_path.ends_with("\\Child"))
            .expect("deleted child plan");
        assert!(child.capture_all_values);
        assert!(child.include_subkeys);
        assert!(child.value_names.is_empty());
    }

    #[test]
    fn capture_plan_does_not_duplicate_subkeys_covered_by_a_deleted_parent() {
        let operations = vec![
            Win11DebloatRegistryOperation {
                key_path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::DeleteKey,
            },
            Win11DebloatRegistryOperation {
                key_path: "HKEY_CURRENT_USER\\Software\\Example\\Child".to_owned(),
                value_name: Some("Enabled".to_owned()),
                kind: Win11DebloatRegistryOperationKind::SetValue(
                    Win11DebloatRegistryValue::DWord(1),
                ),
            },
        ];
        let plans = build_win11_debloat_capture_plan(&operations);
        assert_eq!(plans.len(), 1);
        assert!(plans[0].include_subkeys);
        assert!(plans[0].capture_all_values);
    }
}
