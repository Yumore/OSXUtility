use app_core::c_cleaner_uninstall::SoftwareUninstallEntry;
use app_core::kudu_programs::{KuduInstalledProgram, KuduProgramsProvider};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduPrograms;

impl KuduProgramsProvider for WindowsKuduPrograms {
    fn list_installed_programs(&self) -> Result<Vec<KuduInstalledProgram>, String> {
        #[cfg(windows)]
        {
            list_windows_programs()
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 已安装程序列表仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn list_windows_programs() -> Result<Vec<KuduInstalledProgram>, String> {
    use std::collections::HashSet;

    let audit = super::scan_kudu_uninstaller_inventory().map_err(|error| error.to_string())?;
    let mut seen = HashSet::new();
    let mut programs = audit
        .entries
        .iter()
        .filter(|entry| !entry.system_component && !entry.uninstall_command.trim().is_empty())
        .filter(|entry| seen.insert(dedup_key(entry)))
        .map(to_installed_program)
        .collect::<Result<Vec<_>, _>>()?;
    programs.sort_by(|left, right| {
        left.display_name
            .to_lowercase()
            .cmp(&right.display_name.to_lowercase())
    });

    Ok(programs)
}

#[cfg(windows)]
fn dedup_key(entry: &SoftwareUninstallEntry) -> (String, String) {
    (entry.name.to_lowercase(), entry.publisher.to_lowercase())
}

#[cfg(windows)]
fn to_installed_program(entry: &SoftwareUninstallEntry) -> Result<KuduInstalledProgram, String> {
    let registry_key = legacy_registry_key(&entry.registry_path);
    let digest = crate::sha256_bytes(registry_key.as_bytes()).map_err(|error| error.to_string())?;
    Ok(KuduInstalledProgram {
        id: digest[..16].to_owned(),
        display_name: entry.name.clone(),
        publisher: entry.publisher.clone(),
        display_version: entry.version.clone(),
        install_date: entry.install_date.clone(),
        estimated_size: entry.estimated_size_bytes.unwrap_or_default(),
        install_location: entry
            .direct_install_location
            .strip_suffix('\\')
            .unwrap_or(&entry.direct_install_location)
            .to_owned(),
        uninstall_string: entry.uninstall_command.clone(),
        quiet_uninstall_string: entry.quiet_uninstall_command.clone(),
        display_icon: entry.icon_path.clone(),
        registry_key,
        is_system_component: false,
        is_windows_installer: entry.windows_installer,
        last_used: legacy_last_used(entry.last_used_ms),
    })
}

fn legacy_last_used(timestamp_ms: Option<u64>) -> i64 {
    timestamp_ms
        .map(|timestamp_ms| timestamp_ms.min(i64::MAX as u64) as i64)
        .unwrap_or(-1)
}

fn legacy_registry_key(path: &str) -> String {
    let Some((root, rest)) = path.split_once('\\') else {
        return path.to_owned();
    };
    let full_root = if root.eq_ignore_ascii_case("HKLM") {
        "HKEY_LOCAL_MACHINE"
    } else if root.eq_ignore_ascii_case("HKCU") {
        "HKEY_CURRENT_USER"
    } else {
        return path.to_owned();
    };
    format!("{full_root}\\{rest}")
}

#[cfg(test)]
mod tests {
    use super::legacy_last_used;

    #[test]
    fn expands_registry_aliases_to_the_legacy_cli_key_format() {
        assert_eq!(
            super::legacy_registry_key(r"HKLM\Software\Example"),
            r"HKEY_LOCAL_MACHINE\Software\Example"
        );
        assert_eq!(
            super::legacy_registry_key(r"HKCU\Software\Example"),
            r"HKEY_CURRENT_USER\Software\Example"
        );
        assert_eq!(super::legacy_registry_key("unexpected"), "unexpected");
    }

    #[test]
    fn maps_prefetch_timestamps_to_the_legacy_unknown_and_zero_values() {
        assert_eq!(legacy_last_used(None), -1);
        assert_eq!(legacy_last_used(Some(0)), 0);
        assert_eq!(legacy_last_used(Some(u64::MAX)), i64::MAX);
    }
}
