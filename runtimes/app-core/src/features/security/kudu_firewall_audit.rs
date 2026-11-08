use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FirewallProfile {
    Domain,
    Private,
    Public,
    Any,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FirewallSignature {
    Signed,
    Unsigned,
    Unknown,
    NotApplicable,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FirewallIssue {
    Stale,
    Unsigned,
    BroadScope,
    AnyRemote,
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum FirewallRisk {
    High,
    Medium,
    #[default]
    Low,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FirewallAction {
    Disable,
    Delete,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FirewallRuleInput {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub group: String,
    pub profiles: Vec<FirewallProfile>,
    pub protocol: String,
    pub local_port: String,
    pub remote_address: String,
    pub program: String,
    pub program_resolved: String,
    pub program_exists: bool,
    pub signature: FirewallSignature,
    pub is_system_path: bool,
    pub is_managed: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FirewallRule {
    pub input: FirewallRuleInput,
    pub builtin: bool,
    pub issues: Vec<FirewallIssue>,
    pub risk: FirewallRisk,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FirewallScanReport {
    pub rules: Vec<FirewallRule>,
    pub total_count: usize,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FirewallApplyFailure {
    pub name: String,
    pub display_name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FirewallApplyReport {
    pub succeeded: usize,
    pub failed: usize,
    pub errors: Vec<FirewallApplyFailure>,
}

pub trait KuduFirewallAuditProvider: Send + Sync {
    fn scan(&self) -> Result<FirewallScanReport, String>;

    fn apply(
        &self,
        snapshot: &FirewallScanReport,
        selected_names: &[String],
        action: FirewallAction,
    ) -> Result<FirewallApplyReport, String>;
}

pub fn prepare_firewall_actions(
    snapshot: &FirewallScanReport,
    selected_names: &[String],
) -> Result<Vec<FirewallRuleInput>, String> {
    if snapshot.truncated {
        return Err("防火墙扫描结果不完整，请重新扫描后再操作。".to_owned());
    }
    if selected_names.is_empty() {
        return Err("请先选择需要处理的规则。".to_owned());
    }
    if selected_names.len() > snapshot.rules.len() {
        return Err("所选规则数量超出完整扫描结果范围。".to_owned());
    }
    let mut rules_by_name = BTreeMap::<&str, Vec<&FirewallRule>>::new();
    for rule in &snapshot.rules {
        rules_by_name
            .entry(rule.input.name.as_str())
            .or_default()
            .push(rule);
    }
    let mut seen_names = BTreeSet::new();
    let mut prepared = Vec::with_capacity(selected_names.len());
    for name in selected_names {
        if !valid_firewall_rule_name(name) || !seen_names.insert(name.as_str()) {
            return Err("所选防火墙规则名称无效或重复。".to_owned());
        }
        let matches = rules_by_name
            .get(name.as_str())
            .map_or(&[][..], |matches| matches.as_slice());
        if matches.len() != 1 {
            return Err(format!("规则「{name}」不是可处理的唯一风险规则。"));
        }
        let rule = matches[0];
        let classified = classify_firewall_rule(rule.input.clone());
        if !firewall_rule_is_actionable(&classified)
            || rule.builtin != classified.builtin
            || rule.issues != classified.issues
            || rule.risk != classified.risk
        {
            return Err(format!("规则「{name}」不是可处理的唯一风险规则。"));
        }
        prepared.push(rule.input.clone());
    }
    Ok(prepared)
}

pub fn same_firewall_rule_snapshot(before: &FirewallRuleInput, after: &FirewallRuleInput) -> bool {
    before.name == after.name
        && before.display_name == after.display_name
        && before.description == after.description
        && before.group == after.group
        && before.profiles == after.profiles
        && before.protocol == after.protocol
        && before.local_port == after.local_port
        && before.remote_address == after.remote_address
        && before.program == after.program
        && before.program_resolved == after.program_resolved
        && before.program_exists == after.program_exists
        && before.signature == after.signature
        && before.is_system_path == after.is_system_path
        && before.is_managed == after.is_managed
        && before.enabled == after.enabled
}

pub fn firewall_rule_is_actionable(rule: &FirewallRule) -> bool {
    if rule.issues.is_empty() {
        return false;
    }
    if rule.builtin {
        return rule.issues.len() == 1
            && rule.issues[0] == FirewallIssue::Stale
            && !rule.input.program_resolved.is_empty()
            && !rule.input.program_exists;
    }
    true
}

pub fn validate_firewall_action_snapshot(
    before: &FirewallRuleInput,
    after: FirewallRuleInput,
) -> Result<FirewallRule, String> {
    if !same_firewall_rule_snapshot(before, &after) {
        return Err("规则属性已变化，请重新扫描。".to_owned());
    }
    let classified = classify_firewall_rule(after);
    if !firewall_rule_is_actionable(&classified) {
        return Err("规则已不符合可处置风险条件，请重新扫描。".to_owned());
    }
    Ok(classified)
}

pub fn classify_firewall_rule(input: FirewallRuleInput) -> FirewallRule {
    let builtin = is_builtin_rule(&input);
    let known_good = is_known_good_service(&input);
    let has_program = !input.program_resolved.is_empty();
    let mut issues = Vec::new();
    if has_program && !input.program_exists {
        issues.push(FirewallIssue::Stale);
    }
    if !builtin {
        if has_program && input.program_exists && input.signature == FirewallSignature::Unsigned {
            issues.push(FirewallIssue::Unsigned);
        }
        if !known_good {
            let any_remote =
                input.remote_address.is_empty() || input.remote_address.eq_ignore_ascii_case("any");
            let any_port =
                input.local_port.is_empty() || input.local_port.eq_ignore_ascii_case("any");
            let public = input.profiles.contains(&FirewallProfile::Public)
                || input.profiles.contains(&FirewallProfile::Any);
            if any_remote && any_port && public {
                issues.push(FirewallIssue::BroadScope);
            } else if any_remote {
                issues.push(FirewallIssue::AnyRemote);
            }
        }
    }
    let risk =
        if issues.contains(&FirewallIssue::Stale) || issues.contains(&FirewallIssue::BroadScope) {
            FirewallRisk::High
        } else if issues.contains(&FirewallIssue::Unsigned)
            || issues.contains(&FirewallIssue::AnyRemote)
        {
            FirewallRisk::Medium
        } else {
            FirewallRisk::Low
        };
    FirewallRule {
        input,
        builtin,
        issues,
        risk,
        selected: false,
    }
}

pub fn parse_firewall_profiles(value: &str) -> Vec<FirewallProfile> {
    if value.trim().eq_ignore_ascii_case("any") {
        return vec![FirewallProfile::Any];
    }
    value
        .split(',')
        .filter_map(|part| match part.trim() {
            "Domain" => Some(FirewallProfile::Domain),
            "Private" => Some(FirewallProfile::Private),
            "Public" => Some(FirewallProfile::Public),
            _ => None,
        })
        .collect()
}

pub fn valid_firewall_rule_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 512
        && !name
            .chars()
            .any(|character| character.is_control() || character == '\u{7f}')
}

fn is_builtin_rule(rule: &FirewallRuleInput) -> bool {
    if rule.is_system_path || rule.is_managed {
        return true;
    }
    is_resource_reference(&rule.description) || is_resource_reference(&rule.group)
}

fn is_resource_reference(value: &str) -> bool {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if !value.starts_with('@') {
        return false;
    }
    let Some((file, suffix)) = value[1..].rsplit_once(",-") else {
        return lower.starts_with("@{")
            && lower.contains("?ms-resource://")
            && lower.ends_with('}');
    };
    let file = file.to_ascii_lowercase();
    let extension = [".dll", ".exe", ".mui"]
        .iter()
        .any(|extension| file.ends_with(extension));
    let id = suffix.split_once(';').map_or(suffix, |(id, _)| id);
    extension && !id.is_empty() && id.chars().all(|character| character.is_ascii_digit())
}

fn is_known_good_service(rule: &FirewallRuleInput) -> bool {
    let protocol = rule.protocol.to_ascii_uppercase();
    let matches_tailscale = |name: &str| {
        name.eq_ignore_ascii_case("Tailscale") || name.eq_ignore_ascii_case("Tailscale-In")
    };
    let matches_hns = |name: &str| {
        let prefix = "HNS Container Networking";
        name.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            && name[prefix.len()..]
                .chars()
                .next()
                .map_or(true, |character| {
                    !character.is_ascii_alphanumeric() && character != '_'
                })
    };
    (protocol == "UDP" && rule.local_port == "5353")
        || (protocol == "UDP" && rule.local_port == "5355")
        || matches_tailscale(&rule.name)
        || matches_tailscale(&rule.display_name)
        || matches_hns(&rule.name)
        || matches_hns(&rule.display_name)
        || rule
            .program_resolved
            .to_ascii_lowercase()
            .ends_with("\\zoom\\bin\\zoom.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_supported_profiles_and_any() {
        assert_eq!(
            parse_firewall_profiles("Domain, Private, Public, Unsupported"),
            vec![
                FirewallProfile::Domain,
                FirewallProfile::Private,
                FirewallProfile::Public
            ]
        );
        assert_eq!(parse_firewall_profiles(" any "), vec![FirewallProfile::Any]);
        assert!(parse_firewall_profiles("").is_empty());
    }

    #[test]
    fn flags_stale_programs_even_when_the_rule_is_builtin() {
        let mut input = rule_input();
        input.is_system_path = true;
        input.program_resolved = "C:\\Windows\\gone.exe".to_owned();
        input.program_exists = false;
        let rule = classify_firewall_rule(input);
        assert!(rule.builtin);
        assert_eq!(rule.risk, FirewallRisk::High);
        assert_eq!(rule.issues, vec![FirewallIssue::Stale]);
    }

    #[test]
    fn detects_broad_public_allow_rules_and_unsigned_binary() {
        let mut input = rule_input();
        input.program_resolved = "C:\\Apps\\sample.exe".to_owned();
        input.program_exists = true;
        input.signature = FirewallSignature::Unsigned;
        input.remote_address = "Any".to_owned();
        input.local_port = "Any".to_owned();
        input.profiles = vec![FirewallProfile::Public];
        let rule = classify_firewall_rule(input);
        assert_eq!(rule.risk, FirewallRisk::High);
        assert!(rule.issues.contains(&FirewallIssue::Unsigned));
        assert!(rule.issues.contains(&FirewallIssue::BroadScope));
    }

    #[test]
    fn exempts_known_good_services_from_scope_findings_but_not_unsigned_findings() {
        let mut input = rule_input();
        input.name = "Tailscale-In".to_owned();
        input.remote_address = "Any".to_owned();
        input.local_port = "Any".to_owned();
        input.profiles = vec![FirewallProfile::Public];
        input.program_resolved = "C:\\Apps\\tailscale.exe".to_owned();
        input.program_exists = true;
        input.signature = FirewallSignature::Unsigned;
        let rule = classify_firewall_rule(input);
        assert_eq!(rule.risk, FirewallRisk::Medium);
        assert_eq!(rule.issues, vec![FirewallIssue::Unsigned]);
    }

    #[test]
    fn does_not_exempt_rule_names_that_only_contain_a_known_service_name() {
        let mut input = rule_input();
        input.name = "Untrusted Tailscale Helper".to_owned();
        input.remote_address = "Any".to_owned();
        let rule = classify_firewall_rule(input);
        assert!(!rule.builtin);
        assert_eq!(rule.risk, FirewallRisk::Medium);
        assert_eq!(rule.issues, vec![FirewallIssue::AnyRemote]);
    }

    #[test]
    fn recognizes_only_firewall_resource_references_with_supported_shapes() {
        let mut input = rule_input();
        input.description = "@FirewallAPI.dll,-25000".to_owned();
        assert!(classify_firewall_rule(input.clone()).builtin);
        input.description = "@{Package_1?ms-resource://Firewall/Name}".to_owned();
        assert!(classify_firewall_rule(input.clone()).builtin);
        input.description = "@FirewallAPI.dll,-25000;localized".to_owned();
        assert!(classify_firewall_rule(input.clone()).builtin);
        input.description = "@FirewallAPI.dll,-name".to_owned();
        assert!(!classify_firewall_rule(input).builtin);
    }

    #[test]
    fn builtins_suppress_scope_and_signature_findings() {
        let mut input = rule_input();
        input.description = "@FirewallAPI.dll,-25000".to_owned();
        input.remote_address = "Any".to_owned();
        input.local_port = "Any".to_owned();
        input.profiles = vec![FirewallProfile::Public];
        input.program_resolved = "C:\\Windows\\System32\\app.exe".to_owned();
        input.program_exists = true;
        input.signature = FirewallSignature::Unsigned;
        let rule = classify_firewall_rule(input);
        assert!(rule.builtin);
        assert!(rule.issues.is_empty());
        assert_eq!(rule.risk, FirewallRisk::Low);
    }

    #[test]
    fn rejects_unsafe_rule_names() {
        assert!(valid_firewall_rule_name("Vendor Rule (Inbound)"));
        assert!(valid_firewall_rule_name(&"x".repeat(512)));
        assert!(!valid_firewall_rule_name(""));
        assert!(!valid_firewall_rule_name(&"x".repeat(513)));
        assert!(valid_firewall_rule_name("rule|payload"));
        assert!(!valid_firewall_rule_name("rule\nnext"));
    }

    #[test]
    fn action_preparation_requires_a_complete_unique_risk_snapshot() {
        let mut input = rule_input();
        input.remote_address = "Any".to_owned();
        let risky = classify_firewall_rule(input);
        let mut report = FirewallScanReport {
            rules: vec![risky.clone()],
            total_count: 1,
            ..Default::default()
        };
        let name = vec![risky.input.name.clone()];
        assert!(prepare_firewall_actions(&report, &[]).is_err());
        assert_eq!(
            prepare_firewall_actions(&report, &name).unwrap(),
            vec![risky.input.clone()]
        );
        report.truncated = true;
        assert!(prepare_firewall_actions(&report, &name).is_err());
        report.truncated = false;
        report.rules.push(risky);
        assert!(prepare_firewall_actions(&report, &name).is_err());
        report.rules.pop();
        let mut other = rule_input();
        other.name = "Other Risk Rule".to_owned();
        other.remote_address = "Any".to_owned();
        report.rules.push(classify_firewall_rule(other));
        assert!(prepare_firewall_actions(&report, &[name[0].clone(), name[0].clone()]).is_err());
        assert!(prepare_firewall_actions(
            &report,
            &[name[0].clone(), "extra".to_owned(), "third".to_owned()]
        )
        .is_err());
    }

    #[test]
    fn action_preparation_accepts_more_than_one_hundred_unique_rules_within_scan_snapshot() {
        let rules = (0..125)
            .map(|index| {
                let mut input = rule_input();
                input.name = format!("Risk Rule {index}");
                input.display_name = input.name.clone();
                input.remote_address = "Any".to_owned();
                classify_firewall_rule(input)
            })
            .collect::<Vec<_>>();
        let selected_names = rules
            .iter()
            .map(|rule| rule.input.name.clone())
            .collect::<Vec<_>>();
        let report = FirewallScanReport {
            total_count: rules.len(),
            rules,
            ..Default::default()
        };

        let prepared = prepare_firewall_actions(&report, &selected_names).unwrap();
        assert_eq!(prepared.len(), 125);
    }

    #[test]
    fn action_preparation_rejects_low_risk_and_allows_only_stale_builtin_rules() {
        let mut input = rule_input();
        let name = vec![input.name.clone()];
        let report = FirewallScanReport {
            rules: vec![classify_firewall_rule(input.clone())],
            total_count: 1,
            ..Default::default()
        };
        assert!(prepare_firewall_actions(&report, &name).is_err());
        input.is_system_path = true;
        input.remote_address = "Any".to_owned();
        input.program_resolved = "C:\\Windows\\gone.exe".to_owned();
        let report = FirewallScanReport {
            rules: vec![classify_firewall_rule(input)],
            total_count: 1,
            ..Default::default()
        };
        assert!(prepare_firewall_actions(&report, &name).is_ok());
    }

    #[test]
    fn stale_builtin_rules_are_actionable_only_when_program_is_missing() {
        let mut input = rule_input();
        input.is_system_path = true;
        input.program_resolved = "C:\\Windows\\System32\\removed.exe".to_owned();
        input.program_exists = false;
        let stale = classify_firewall_rule(input.clone());
        assert!(stale.builtin);
        assert_eq!(stale.issues, vec![FirewallIssue::Stale]);
        assert!(firewall_rule_is_actionable(&stale));
        let report = FirewallScanReport {
            rules: vec![stale],
            total_count: 1,
            ..Default::default()
        };
        assert!(prepare_firewall_actions(&report, &[input.name.clone()]).is_ok());

        input.program_exists = true;
        input.signature = FirewallSignature::Unsigned;
        let name = input.name.clone();
        let non_stale_builtin = classify_firewall_rule(input);
        assert!(non_stale_builtin.builtin);
        assert!(non_stale_builtin.issues.is_empty());
        assert!(!firewall_rule_is_actionable(&non_stale_builtin));
        let report = FirewallScanReport {
            rules: vec![non_stale_builtin],
            total_count: 1,
            ..Default::default()
        };
        assert!(prepare_firewall_actions(&report, &[name]).is_err());
    }

    #[test]
    fn action_snapshot_revalidation_allows_stale_builtin_and_rejects_changes() {
        let mut before = rule_input();
        before.is_managed = true;
        before.program_resolved = "C:\\Windows\\System32\\removed.exe".to_owned();
        before.program_exists = false;
        let stale = validate_firewall_action_snapshot(&before, before.clone()).unwrap();
        assert!(stale.builtin);
        assert_eq!(stale.issues, vec![FirewallIssue::Stale]);

        let mut changed_signature = before.clone();
        changed_signature.signature = FirewallSignature::Signed;
        assert!(validate_firewall_action_snapshot(&before, changed_signature).is_err());

        let mut restored_program = before.clone();
        restored_program.program_exists = true;
        assert!(validate_firewall_action_snapshot(&before, restored_program).is_err());

        let mut changed_rule = before.clone();
        changed_rule.remote_address = "10.0.0.0/8".to_owned();
        assert!(validate_firewall_action_snapshot(&before, changed_rule).is_err());
    }

    #[test]
    fn action_snapshot_rejects_changes_to_security_relevant_fields() {
        let before = rule_input();
        assert!(same_firewall_rule_snapshot(&before, &before));
        let mut after = before.clone();
        after.remote_address = "Any".to_owned();
        assert!(!same_firewall_rule_snapshot(&before, &after));
        after = before.clone();
        after.signature = FirewallSignature::Unsigned;
        assert!(!same_firewall_rule_snapshot(&before, &after));
        after = before.clone();
        after.is_managed = true;
        assert!(!same_firewall_rule_snapshot(&before, &after));
    }

    fn rule_input() -> FirewallRuleInput {
        FirewallRuleInput {
            name: "Sample Rule".to_owned(),
            display_name: "Sample Rule".to_owned(),
            description: String::new(),
            group: String::new(),
            profiles: vec![FirewallProfile::Private],
            protocol: "TCP".to_owned(),
            local_port: "443".to_owned(),
            remote_address: "LocalSubnet".to_owned(),
            program: String::new(),
            program_resolved: String::new(),
            program_exists: false,
            signature: FirewallSignature::NotApplicable,
            is_system_path: false,
            is_managed: false,
            enabled: true,
        }
    }
}
