use app_core::kudu_firewall_audit::{
    prepare_firewall_actions, validate_firewall_action_snapshot, FirewallAction,
    FirewallApplyFailure, FirewallApplyReport, FirewallProfile, FirewallRuleInput,
    FirewallScanReport, FirewallSignature, KuduFirewallAuditProvider,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduFirewallAudit;

impl KuduFirewallAuditProvider for WindowsKuduFirewallAudit {
    fn scan(&self) -> Result<FirewallScanReport, String> {
        #[cfg(windows)]
        {
            scan_windows_firewall()
        }
        #[cfg(not(windows))]
        {
            Err("防火墙审计仅支持 Windows。".to_owned())
        }
    }

    fn apply(
        &self,
        snapshot: &FirewallScanReport,
        selected_names: &[String],
        action: FirewallAction,
    ) -> Result<FirewallApplyReport, String> {
        let prepared = prepare_firewall_actions(snapshot, selected_names)?;
        #[cfg(windows)]
        {
            apply_windows_firewall(&prepared, action)
        }
        #[cfg(not(windows))]
        {
            let _ = (prepared, action);
            Err("防火墙规则处置仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
struct FirewallComApartment;

#[cfg(windows)]
impl FirewallComApartment {
    fn new() -> Result<Self, String> {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .map_err(|error| format!("初始化 Windows 防火墙 COM 失败：{error}"))?;
        Ok(Self)
    }
}

#[cfg(windows)]
impl Drop for FirewallComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn firewall_rules(
) -> Result<windows::Win32::NetworkManagement::WindowsFirewall::INetFwRules, String> {
    use windows::Win32::NetworkManagement::WindowsFirewall::{INetFwPolicy2, NetFwPolicy2};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    let policy: INetFwPolicy2 = unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL) }
        .map_err(|error| format!("连接 Windows 防火墙失败：{error}"))?;
    unsafe { policy.Rules() }.map_err(|error| format!("读取 Windows 防火墙规则集失败：{error}"))
}

#[cfg(windows)]
fn scan_windows_firewall() -> Result<FirewallScanReport, String> {
    use app_core::kudu_firewall_audit::classify_firewall_rule;
    use std::collections::HashMap;
    use windows::core::ComInterface;
    use windows::Win32::System::Com::{VARIANT, VT_DISPATCH};
    use windows::Win32::System::Ole::{IEnumVARIANT, VariantClear};
    const MAX_RULES: usize = 20_000;
    const MAX_SCAN_TIME: std::time::Duration = std::time::Duration::from_secs(90);
    let _apartment = FirewallComApartment::new()?;
    let rules = firewall_rules()?;
    let started = std::time::Instant::now();
    let mut signature_cache = HashMap::new();
    let enumerator: IEnumVARIANT = unsafe { rules._NewEnum() }
        .and_then(|unknown| unknown.cast())
        .map_err(|error| format!("枚举 Windows 防火墙规则失败：{error}"))?;
    let mut report = FirewallScanReport::default();
    let mut enumerated = 0usize;
    loop {
        if started.elapsed() >= MAX_SCAN_TIME {
            report.truncated = true;
            report
                .warnings
                .push("防火墙规则扫描超过 90 秒，结果不完整。".to_owned());
            break;
        }
        if enumerated >= MAX_RULES {
            report.truncated = true;
            report
                .warnings
                .push(format!("规则总量超过 {MAX_RULES} 条，扫描已停止。"));
            break;
        }
        let mut variant = VARIANT::default();
        let mut fetched = 0u32;
        let next = unsafe { enumerator.Next(std::slice::from_mut(&mut variant), &mut fetched) };
        if next.is_err() {
            report.truncated = true;
            report
                .warnings
                .push(format!("枚举防火墙规则中断：{}", next.message()));
            let _ = unsafe { VariantClear(&mut variant) };
            break;
        }
        if fetched == 0 {
            break;
        }
        enumerated += 1;
        let item = (|| {
            let value = unsafe { &*variant.Anonymous.Anonymous };
            if value.vt != VT_DISPATCH {
                return Err("规则枚举返回了非 IDispatch 项。".to_owned());
            }
            let dispatch = unsafe { &*value.Anonymous.pdispVal };
            let dispatch = dispatch
                .as_ref()
                .ok_or_else(|| "规则枚举返回了空对象。".to_owned())?;
            dispatch
                .cast::<windows::Win32::NetworkManagement::WindowsFirewall::INetFwRule>()
                .map_err(|error| format!("转换规则对象失败：{error}"))
        })();
        let _ = unsafe { VariantClear(&mut variant) };
        match item.and_then(|item| read_rule_with_signature_cache(&item, &mut signature_cache)) {
            Ok(Some(input)) => {
                report.total_count += 1;
                report.rules.push(classify_firewall_rule(input));
            }
            Ok(None) => {}
            Err(error) => {
                report.truncated = true;
                if report.warnings.len() < 10 {
                    report.warnings.push(error);
                }
            }
        }
    }
    report.rules.sort_by(|left, right| {
        left.risk
            .cmp(&right.risk)
            .then_with(|| left.input.name.cmp(&right.input.name))
    });
    Ok(report)
}

#[cfg(windows)]
fn read_rule(
    rule: &windows::Win32::NetworkManagement::WindowsFirewall::INetFwRule,
) -> Result<Option<FirewallRuleInput>, String> {
    read_rule_with_signature_cache(rule, &mut std::collections::HashMap::new())
}

#[cfg(windows)]
fn read_rule_with_signature_cache(
    rule: &windows::Win32::NetworkManagement::WindowsFirewall::INetFwRule,
    signature_cache: &mut std::collections::HashMap<String, FirewallSignature>,
) -> Result<Option<FirewallRuleInput>, String> {
    use app_core::high_resource_process::{HighResourceProcessProvider, SignatureStatus};
    use windows::core::ComInterface;
    use windows::Win32::NetworkManagement::WindowsFirewall::{
        INetFwRule3, NET_FW_ACTION_ALLOW, NET_FW_PROFILE2_ALL, NET_FW_PROFILE2_DOMAIN,
        NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC, NET_FW_RULE_DIR_IN,
    };
    if unsafe { rule.Enabled() }.map_err(|e| e.to_string())?.0 == 0
        || unsafe { rule.Direction() }.map_err(|e| e.to_string())? != NET_FW_RULE_DIR_IN
        || unsafe { rule.Action() }.map_err(|e| e.to_string())? != NET_FW_ACTION_ALLOW
    {
        return Ok(None);
    }
    let name = unsafe { rule.Name() }
        .map_err(|e| e.to_string())?
        .to_string();
    if !app_core::kudu_firewall_audit::valid_firewall_rule_name(&name) {
        return Err("防火墙规则名称无效，已跳过。".to_owned());
    }
    let text = |result: windows::core::Result<windows::core::BSTR>| {
        result
            .map(|value| value.to_string())
            .map_err(|e| format!("读取规则「{name}」属性失败：{e}"))
    };
    // INetFwRule exposes its friendly rule name through `Name`; it has no
    // separate DisplayName getter in the Windows COM interface.
    let display_name = name.clone();
    let description = text(unsafe { rule.Description() })?;
    let group = text(unsafe { rule.Grouping() })?;
    let program = text(unsafe { rule.ApplicationName() })?;
    let local_port = text(unsafe { rule.LocalPorts() })?;
    let remote_address = text(unsafe { rule.RemoteAddresses() })?;
    let protocol = match unsafe { rule.Protocol() }.map_err(|e| e.to_string())? {
        6 => "TCP".to_owned(),
        17 => "UDP".to_owned(),
        256 => "Any".to_owned(),
        other => other.to_string(),
    };
    let bits = unsafe { rule.Profiles() }.map_err(|e| e.to_string())?;
    let profiles = if bits == NET_FW_PROFILE2_ALL.0 {
        vec![FirewallProfile::Any]
    } else {
        let mut values = Vec::new();
        if bits & NET_FW_PROFILE2_DOMAIN.0 != 0 {
            values.push(FirewallProfile::Domain);
        }
        if bits & NET_FW_PROFILE2_PRIVATE.0 != 0 {
            values.push(FirewallProfile::Private);
        }
        if bits & NET_FW_PROFILE2_PUBLIC.0 != 0 {
            values.push(FirewallProfile::Public);
        }
        values
    };
    let managed = rule.cast::<INetFwRule3>().ok().is_some_and(|extended| {
        unsafe { extended.LocalAppPackageId() }
            .ok()
            .is_some_and(|value| !value.is_empty())
            || unsafe { extended.LocalUserOwner() }
                .ok()
                .is_some_and(|value| !value.is_empty())
    });
    let program_resolved = expand_program_path(&program);
    let program_exists =
        !program_resolved.is_empty() && std::path::Path::new(&program_resolved).is_file();
    let is_system_path = program_exists && is_trusted_install_path(&program_resolved);
    let signature = if !program_exists {
        FirewallSignature::NotApplicable
    } else if is_system_path {
        FirewallSignature::Signed
    } else {
        let cache_key = program_resolved.to_ascii_lowercase();
        if let Some(signature) = signature_cache.get(&cache_key) {
            *signature
        } else {
            let provider = super::high_resource_process::WindowsProcessProvider;
            let signature = match provider.verify_signature(&program_resolved).status {
                SignatureStatus::Valid => FirewallSignature::Signed,
                SignatureStatus::NotSigned => FirewallSignature::Unsigned,
                SignatureStatus::HashMismatch
                | SignatureStatus::NotTrusted
                | SignatureStatus::Unknown => FirewallSignature::Unknown,
            };
            signature_cache.insert(cache_key, signature);
            signature
        }
    };
    Ok(Some(FirewallRuleInput {
        display_name,
        name,
        description,
        group,
        profiles,
        protocol,
        local_port,
        remote_address,
        program,
        program_resolved,
        program_exists,
        signature,
        is_system_path,
        is_managed: managed,
        enabled: true,
    }))
}

#[cfg(windows)]
fn expand_program_path(raw: &str) -> String {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    if raw.is_empty() || raw.eq_ignore_ascii_case("any") {
        return String::new();
    }
    let input = raw
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let required =
        unsafe { ExpandEnvironmentStringsW(windows::core::PCWSTR(input.as_ptr()), None) } as usize;
    if required == 0 || required > 32_768 {
        return raw.to_owned();
    }
    let mut output = vec![0u16; required];
    let written = unsafe {
        ExpandEnvironmentStringsW(windows::core::PCWSTR(input.as_ptr()), Some(&mut output))
    } as usize;
    if written == 0 || written > output.len() {
        return raw.to_owned();
    }
    String::from_utf16_lossy(&output[..written.saturating_sub(1)])
}

#[cfg(windows)]
fn is_trusted_install_path(path: &str) -> bool {
    let Ok(path) = std::fs::canonicalize(path) else {
        return false;
    };
    let path = path.to_string_lossy().to_ascii_lowercase();
    ["WINDIR", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .any(|key| {
            std::env::var(key).ok().is_some_and(|root| {
                std::fs::canonicalize(root).ok().is_some_and(|root| {
                    let root = root
                        .to_string_lossy()
                        .trim_end_matches(['\\', '/'])
                        .to_ascii_lowercase();
                    path.starts_with(&(root + "\\"))
                })
            })
        })
}

#[cfg(windows)]
fn apply_windows_firewall(
    prepared: &[FirewallRuleInput],
    action: FirewallAction,
) -> Result<FirewallApplyReport, String> {
    use windows::core::BSTR;
    let _apartment = FirewallComApartment::new()?;
    let rules = firewall_rules()?;
    let mut report = FirewallApplyReport::default();
    for before in prepared {
        let result = (|| {
            let current = unsafe { rules.Item(&BSTR::from(before.name.as_str())) }
                .map_err(|error| format!("重新读取规则失败：{error}"))?;
            let after = read_rule(&current)?
                .ok_or_else(|| "规则已不再是启用的入站允许规则。".to_owned())?;
            validate_firewall_action_snapshot(before, after)?;
            match action {
                FirewallAction::Disable => unsafe {
                    current.SetEnabled(windows::Win32::Foundation::VARIANT_BOOL(0))
                },
                FirewallAction::Delete => unsafe {
                    rules.Remove(&BSTR::from(before.name.as_str()))
                },
            }
            .map_err(|error| format!("修改规则失败：{error}"))
        })();
        match result {
            Ok(()) => report.succeeded += 1,
            Err(reason) => {
                report.failed += 1;
                report.errors.push(FirewallApplyFailure {
                    name: before.name.clone(),
                    display_name: before.display_name.clone(),
                    reason,
                });
            }
        }
    }
    Ok(report)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要可访问本机 Windows 防火墙服务；仅执行只读扫描"]
    fn native_firewall_scan_smoke() {
        let report = WindowsKuduFirewallAudit
            .scan()
            .expect("本机防火墙扫描应可完成");
        println!(
            "启用的入站允许规则：{}，截断：{}",
            report.total_count, report.truncated
        );
        assert!(!report.truncated, "扫描不应丢失规则：{:?}", report.warnings);
        assert_eq!(report.total_count, report.rules.len());
    }
}
