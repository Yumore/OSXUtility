use crate::error::AppError;

pub const RULE_PACK_FORMAT: &str = "c_cleaner_plus_rules";
pub const RULE_PACK_VERSION: u64 = 2;
pub const MAX_RULE_PACK_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_RULES_PER_PACK: usize = 20_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CleanupRuleKind {
    Directory,
    File,
    Glob,
}

impl CleanupRuleKind {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dir" | "directory" => Some(Self::Directory),
            "file" => Some(Self::File),
            "glob" => Some(Self::Glob),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Directory => "dir",
            Self::File => "file",
            Self::Glob => "glob",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcleanerRule {
    pub name: String,
    pub path: String,
    pub kind: CleanupRuleKind,
    pub enabled: bool,
    pub is_custom: bool,
    pub note: String,
    pub pattern: String,
}

/// Per-user controls that are not part of the frozen built-in rule catalog.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcleanerRuleManagerPreferences {
    pub protect_builtin_rules: bool,
    pub deleted_builtin_rule_identities: Vec<String>,
    /// Interleaves the separately persisted built-in and custom rule lists.
    /// `false` consumes the next built-in rule and `true` the next custom rule.
    pub rule_type_order: Vec<bool>,
}

impl Default for CcleanerRuleManagerPreferences {
    fn default() -> Self {
        Self {
            protect_builtin_rules: true,
            deleted_builtin_rule_identities: Vec::new(),
            rule_type_order: Vec::new(),
        }
    }
}

pub fn merge_ccleaner_rule_sets(
    builtin_rules: &[CcleanerRule],
    custom_rules: &[CcleanerRule],
    rule_type_order: &[bool],
) -> Vec<CcleanerRule> {
    let mut builtin = builtin_rules.iter();
    let mut custom = custom_rules.iter();
    let mut rules = Vec::with_capacity(builtin_rules.len() + custom_rules.len());
    for is_custom in rule_type_order {
        let rule = if *is_custom {
            custom.next()
        } else {
            builtin.next()
        };
        if let Some(rule) = rule {
            rules.push(rule.clone());
        }
    }
    rules.extend(builtin.cloned());
    rules.extend(custom.cloned());
    rules
}

pub fn build_ccleaner_rule_type_order(rules: &[CcleanerRule]) -> Vec<bool> {
    rules.iter().map(|rule| rule.is_custom).collect()
}

pub fn normalize_ccleaner_rule_type_order(
    rule_type_order: &[bool],
    builtin_count: usize,
    custom_count: usize,
) -> Vec<bool> {
    let mut builtin_used = 0;
    let mut custom_used = 0;
    let mut normalized = Vec::with_capacity(builtin_count.saturating_add(custom_count));
    for is_custom in rule_type_order {
        if *is_custom {
            if custom_used < custom_count {
                normalized.push(true);
                custom_used += 1;
            }
        } else if builtin_used < builtin_count {
            normalized.push(false);
            builtin_used += 1;
        }
    }
    normalized.extend(std::iter::repeat(false).take(builtin_count - builtin_used));
    normalized.extend(std::iter::repeat(true).take(custom_count - custom_used));
    normalized
}

/// Stable identity used for rule tombstones and kept separate from editable state.
pub fn ccleaner_rule_identity(rule: &CcleanerRule) -> String {
    serde_json::to_string(&(
        rule.name.as_str(),
        rule.path.as_str(),
        rule.kind.as_str(),
        rule.pattern.as_str(),
    ))
    .unwrap_or_default()
}

pub fn visible_builtin_ccleaner_rules(
    rules: &[CcleanerRule],
    preferences: &CcleanerRuleManagerPreferences,
) -> Vec<CcleanerRule> {
    let deleted = preferences
        .deleted_builtin_rule_identities
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    rules
        .iter()
        .filter(|rule| !rule.is_custom && !deleted.contains(&ccleaner_rule_identity(rule)))
        .cloned()
        .collect()
}

pub const RULE_STATE_FILE_VERSION: u64 = 2;
pub const RULE_STATE_KEY_MODE: &str = "rule_token";

pub fn apply_saved_rule_state(rules: &mut Vec<CcleanerRule>, state: &serde_json::Value) {
    restore_imported_rule_state(rules, state);
}

pub fn build_saved_rule_state(rules: &[CcleanerRule]) -> serde_json::Value {
    let mut order = Vec::with_capacity(rules.len());
    let mut states = serde_json::Map::new();
    for (token, rule) in legacy_rule_tokens(rules) {
        order.push(serde_json::Value::String(token.clone()));
        states.insert(token, serde_json::Value::Bool(rule.enabled));
    }
    serde_json::json!({
        "version": RULE_STATE_FILE_VERSION,
        "key_mode": RULE_STATE_KEY_MODE,
        "order": order,
        "states": states,
    })
}

pub fn parse_rule_pack(json: &str) -> Result<Vec<CcleanerRule>, AppError> {
    parse_rule_pack_inner(json, false, false).map(|(rules, _, _)| rules)
}

/// Parses an imported pack using the legacy UI's exact rule identity and
/// returns its optional saved ordering/enablement state. Imported rules are
/// always marked custom before that state is applied, matching the Python UI.
pub fn parse_rule_pack_for_import(
    json: &str,
) -> Result<(Vec<CcleanerRule>, Option<serde_json::Value>, usize), AppError> {
    parse_rule_pack_inner(json, true, true)
}

fn parse_rule_pack_inner(
    json: &str,
    exact_identity: bool,
    force_custom: bool,
) -> Result<(Vec<CcleanerRule>, Option<serde_json::Value>, usize), AppError> {
    if json.len() > MAX_RULE_PACK_BYTES {
        return Err(AppError::new("规则集超过 4 MiB 大小限制。"));
    }
    let payload: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| AppError::new(format!("规则集 JSON 格式无效：{error}")))?;
    let (rules, saved_state) = match &payload {
        serde_json::Value::Array(rules) => (rules, None),
        serde_json::Value::Object(object) => {
            let arrays = ["rules", "custom_rules", "items"]
                .into_iter()
                .filter_map(|key| object.get(key).and_then(serde_json::Value::as_array))
                .collect::<Vec<_>>();
            let rules = arrays
                .iter()
                .copied()
                .find(|rules| !rules.is_empty())
                .or_else(|| arrays.first().copied())
                .ok_or_else(|| AppError::new("规则集缺少 rules、custom_rules 或 items 数组。"))?;
            let state = object
                .get("state")
                .or_else(|| object.get("rule_state"))
                .cloned();
            (rules, state)
        }
        _ => return Err(AppError::new("规则集必须是数组或规则集对象。")),
    };
    if rules.len() > MAX_RULES_PER_PACK {
        return Err(AppError::new("规则集条目超过 20,000 条上限。"));
    }
    let mut parsed = Vec::with_capacity(rules.len());
    let mut keys = std::collections::BTreeSet::new();
    let mut duplicate_count = 0;
    for value in rules {
        let Some(mut rule) = parse_rule(value) else {
            continue;
        };
        if force_custom {
            rule.is_custom = true;
        }
        let key = format!(
            "{}\0{}\0{}\0{}",
            if exact_identity {
                rule.name.clone()
            } else {
                rule.name.to_lowercase()
            },
            if exact_identity {
                rule.path.clone()
            } else {
                rule.path.to_lowercase()
            },
            rule.kind.as_str(),
            if exact_identity {
                rule.pattern.clone()
            } else {
                rule.pattern.to_lowercase()
            }
        );
        if !keys.insert(key) {
            duplicate_count += 1;
            continue;
        }
        parsed.push(rule);
    }
    if let Some(state) = saved_state.as_ref() {
        restore_imported_rule_state(&mut parsed, state);
    }
    Ok((parsed, saved_state, duplicate_count))
}

fn restore_imported_rule_state(rules: &mut Vec<CcleanerRule>, state: &serde_json::Value) {
    let Some(state) = state.as_object() else {
        return;
    };
    if state.get("key_mode").and_then(serde_json::Value::as_str) == Some("rule_token") {
        let tokens = legacy_rule_tokens(rules);
        if let Some(order) = state.get("order").and_then(serde_json::Value::as_array) {
            let mut remaining = tokens;
            let mut ordered = Vec::with_capacity(rules.len());
            for token in order.iter().filter_map(serde_json::Value::as_str) {
                if let Some(index) = remaining
                    .iter()
                    .position(|(candidate, _)| candidate == token)
                {
                    ordered.push(remaining.remove(index).1);
                }
            }
            ordered.extend(remaining.into_iter().map(|(_, rule)| rule));
            *rules = ordered;
        }
        if let Some(states) = state.get("states").and_then(serde_json::Value::as_object) {
            for (token, rule) in legacy_rule_tokens_mut(rules) {
                if let Some(enabled) = states.get(&token).and_then(serde_json::Value::as_bool) {
                    rule.enabled = enabled;
                }
            }
        }
        return;
    }

    let order = state.get("order").and_then(serde_json::Value::as_array);
    if let Some(order) = order {
        let mut remaining = std::mem::take(rules);
        let mut ordered = Vec::with_capacity(remaining.len());
        for name in order.iter().filter_map(serde_json::Value::as_str) {
            if let Some(index) = remaining
                .iter()
                .position(|rule| rule.name.eq_ignore_ascii_case(name))
            {
                ordered.push(remaining.remove(index));
            }
        }
        ordered.extend(remaining);
        *rules = ordered;
    }
    let states = state
        .get("states")
        .and_then(serde_json::Value::as_object)
        .or(Some(state));
    if let Some(states) = states {
        for rule in rules {
            if let Some(enabled) = states.get(&rule.name).and_then(serde_json::Value::as_bool) {
                rule.enabled = enabled;
            }
        }
    }
}

fn legacy_rule_tokens(rules: &[CcleanerRule]) -> Vec<(String, CcleanerRule)> {
    use std::collections::BTreeMap;

    let mut occurrences = BTreeMap::<String, usize>::new();
    rules
        .iter()
        .cloned()
        .map(|rule| {
            let base = legacy_rule_state_base_key(&rule);
            let occurrence = occurrences.entry(base.clone()).or_default();
            let token = serde_json::to_string(&(base, *occurrence)).unwrap_or_default();
            *occurrence += 1;
            (token, rule)
        })
        .collect()
}

fn legacy_rule_tokens_mut(rules: &mut [CcleanerRule]) -> Vec<(String, &mut CcleanerRule)> {
    use std::collections::BTreeMap;

    let bases = rules
        .iter()
        .map(legacy_rule_state_base_key)
        .collect::<Vec<_>>();
    let mut occurrences = BTreeMap::<String, usize>::new();
    let tokens = bases
        .into_iter()
        .map(|base| {
            let occurrence = occurrences.entry(base.clone()).or_default();
            let token = serde_json::to_string(&(base, *occurrence)).unwrap_or_default();
            *occurrence += 1;
            token
        })
        .collect::<Vec<_>>();
    tokens.into_iter().zip(rules.iter_mut()).collect()
}

fn legacy_rule_state_base_key(rule: &CcleanerRule) -> String {
    serde_json::to_string(&serde_json::json!([
        rule.name.as_str(),
        rule.path.as_str(),
        rule.kind.as_str(),
        rule.note.as_str(),
        rule.is_custom,
        rule.pattern.as_str(),
    ]))
    .unwrap_or_default()
}

fn parse_rule(value: &serde_json::Value) -> Option<CcleanerRule> {
    let (name, path, kind, enabled, note, pattern, is_custom) = match value {
        serde_json::Value::Array(values) if values.len() >= 5 => (
            values.first()?.as_str()?,
            values.get(1)?.as_str()?,
            values.get(2)?.as_str()?,
            values.get(3)?.as_bool()?,
            values.get(4)?.as_str().unwrap_or_default(),
            values
                .get(6)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
            values
                .get(5)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
        ),
        serde_json::Value::Object(values) => (
            values.get("name")?.as_str()?,
            values.get("path")?.as_str()?,
            values
                .get("type")
                .or_else(|| values.get("kind"))?
                .as_str()?,
            values
                .get("enabled")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            values
                .get("note")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
            values
                .get("pattern")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
            values
                .get("is_custom")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
        ),
        _ => return None,
    };
    let name = name.trim();
    let path = path.trim();
    let kind = CleanupRuleKind::parse(kind)?;
    let pattern = if kind == CleanupRuleKind::Glob && pattern.trim().is_empty() {
        if note
            .chars()
            .any(|character| matches!(character, '*' | '?' | '['))
        {
            note.trim()
        } else {
            "thumbcache*.db"
        }
    } else {
        pattern.trim()
    };
    if name.is_empty()
        || name.len() > 512
        || path.is_empty()
        || path.len() > 32_767
        || name.contains('\0')
        || path.contains('\0')
        || note.len() > 4_096
        || note.contains('\0')
        || (kind == CleanupRuleKind::Glob
            && (pattern.is_empty()
                || pattern.len() > 512
                || pattern
                    .chars()
                    .any(|character| matches!(character, '\\' | '/' | '\0'))))
    {
        return None;
    }
    Some(CcleanerRule {
        name: name.to_owned(),
        path: path.to_owned(),
        kind,
        enabled,
        is_custom,
        note: note.to_owned(),
        pattern: pattern.to_owned(),
    })
}

pub fn serialize_rule_pack(rules: &[CcleanerRule]) -> Result<String, AppError> {
    if rules.len() > MAX_RULES_PER_PACK {
        return Err(AppError::new("规则集条目超过 20,000 条上限。"));
    }
    let values = rules
        .iter()
        .map(|rule| {
            let mut value = vec![
                serde_json::Value::String(rule.name.clone()),
                serde_json::Value::String(rule.path.clone()),
                serde_json::Value::String(rule.kind.as_str().to_owned()),
                serde_json::Value::Bool(rule.enabled),
                serde_json::Value::String(rule.note.clone()),
                serde_json::Value::Bool(rule.is_custom),
            ];
            if rule.kind == CleanupRuleKind::Glob {
                value.push(serde_json::Value::String(rule.pattern.clone()));
            }
            serde_json::Value::Array(value)
        })
        .collect::<Vec<_>>();
    let output = serde_json::to_string_pretty(&serde_json::json!({
        "format": RULE_PACK_FORMAT,
        "version": RULE_PACK_VERSION,
        "rules": values,
    }))
    .map_err(|error| AppError::new(format!("序列化规则集失败：{error}")))?;
    if output.len() > MAX_RULE_PACK_BYTES {
        return Err(AppError::new("导出的规则集超过 4 MiB 大小限制。"));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{
        apply_saved_rule_state, build_saved_rule_state, parse_rule_pack, serialize_rule_pack,
        CcleanerRule, CleanupRuleKind,
    };

    #[test]
    fn imports_legacy_array_and_object_rule_packs_and_keeps_custom_state() {
        let rules = parse_rule_pack(
            r#"{"format":"c_cleaner_plus_rules","version":2,"rules":[["Cache","%LOCALAPPDATA%\\Vendor\\Cache","dir",true,"note",true],["Thumbs","%LOCALAPPDATA%\\Explorer","glob",false,"thumbcache*.db",true]]}"#,
        )
        .expect("legacy export is accepted");
        assert_eq!(rules.len(), 2);
        assert!(rules[0].enabled);
        assert_eq!(rules[0].kind, CleanupRuleKind::Directory);
        assert_eq!(rules[1].pattern, "thumbcache*.db");
        assert!(!rules[1].enabled);
    }

    #[test]
    fn restores_legacy_rule_token_order_and_enabled_state_for_imported_rules() {
        let base_a = r#"["Cache A","%LOCALAPPDATA%\\Vendor\\A","dir","note",true,""]"#;
        let base_b = r#"["Cache B","%LOCALAPPDATA%\\Vendor\\B","dir","note",true,""]"#;
        let token_a = serde_json::to_string(&(base_a, 0)).unwrap();
        let token_b = serde_json::to_string(&(base_b, 0)).unwrap();
        let states = serde_json::Map::from_iter([
            (token_a.clone(), serde_json::Value::Bool(false)),
            (token_b.clone(), serde_json::Value::Bool(true)),
        ]);
        let pack = serde_json::json!({
            "format": "c_cleaner_plus_rules",
            "version": 2,
            "rules": [
                ["Cache A", "%LOCALAPPDATA%\\Vendor\\A", "dir", true, "note", true],
                ["Cache B", "%LOCALAPPDATA%\\Vendor\\B", "dir", false, "note", true]
            ],
            "state": {
                "version": 2,
                "key_mode": "rule_token",
                "order": [token_b, token_a],
                "states": states
            }
        });

        let rules = parse_rule_pack(&pack.to_string()).expect("restores legacy rule state");
        assert_eq!(
            rules
                .iter()
                .map(|rule| rule.name.as_str())
                .collect::<Vec<_>>(),
            ["Cache B", "Cache A"]
        );
        assert!(rules[0].enabled);
        assert!(!rules[1].enabled);
    }

    #[test]
    fn rejects_unbounded_invalid_or_unsupported_rule_packs() {
        assert!(parse_rule_pack(&" ".repeat(4 * 1024 * 1024 + 1)).is_err());
        assert!(parse_rule_pack(r#"{"rules":"bad"}"#).is_err());
        assert!(
            parse_rule_pack(r#"[["bad","C:\\Temp","registry",true,"note"]]"#)
                .expect("invalid entries are skipped like legacy loader")
                .is_empty()
        );
        assert!(
            parse_rule_pack(r#"[["bad","C:\\Temp","glob",true,"note",true,"..\\*"]]"#)
                .expect("unsafe glob pattern is skipped")
                .is_empty()
        );
    }

    #[test]
    fn round_trips_custom_rule_pack_in_legacy_v2_shape() {
        let rules = vec![CcleanerRule {
            name: "Cache".into(),
            path: "%LOCALAPPDATA%\\Vendor\\Cache".into(),
            kind: CleanupRuleKind::Glob,
            enabled: true,
            is_custom: true,
            note: "old notes".into(),
            pattern: "*.tmp".into(),
        }];
        let json = serialize_rule_pack(&rules).expect("serializes rule pack");
        assert_eq!(parse_rule_pack(&json).expect("imports own output"), rules);
    }

    #[test]
    fn restores_legacy_builtin_rule_tokens_order_and_checked_state() {
        let mut rules = vec![
            CcleanerRule {
                name: "Cache A".into(),
                path: "C:\\Users\\Test\\AppData\\Local\\CacheA".into(),
                kind: CleanupRuleKind::Directory,
                enabled: true,
                is_custom: false,
                note: "safe".into(),
                pattern: String::new(),
            },
            CcleanerRule {
                name: "Cache B".into(),
                path: "C:\\Users\\Test\\AppData\\Local\\CacheB".into(),
                kind: CleanupRuleKind::Glob,
                enabled: false,
                is_custom: false,
                note: "browser".into(),
                pattern: "*.tmp".into(),
            },
        ];
        let first_base =
            r#"["Cache A","C:\\Users\\Test\\AppData\\Local\\CacheA","dir","safe",false,""]"#;
        let second_base = r#"["Cache B","C:\\Users\\Test\\AppData\\Local\\CacheB","glob","browser",false,"*.tmp"]"#;
        let first_token = serde_json::to_string(&(first_base, 0)).unwrap();
        let second_token = serde_json::to_string(&(second_base, 0)).unwrap();
        let saved = serde_json::json!({
            "version": 2,
            "key_mode": "rule_token",
            "order": [second_token, first_token],
            "states": {
                serde_json::to_string(&(first_base, 0)).unwrap(): false,
                serde_json::to_string(&(second_base, 0)).unwrap(): true
            }
        });

        apply_saved_rule_state(&mut rules, &saved);
        assert_eq!(rules[0].name, "Cache B");
        assert!(rules[0].enabled);
        assert_eq!(rules[1].name, "Cache A");
        assert!(!rules[1].enabled);
        assert!(rules.iter().all(|rule| !rule.is_custom));

        let rebuilt = build_saved_rule_state(&rules);
        let mut restored = vec![rules[1].clone(), rules[0].clone()];
        apply_saved_rule_state(&mut restored, &rebuilt);
        assert_eq!(restored, rules);
    }
}
