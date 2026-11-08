use app_core::cancellation::CancellationToken;
use app_core::kudu_system_cleaner::{
    KuduSystemManagedCleanupAction, KuduSystemManagedCleanupIdentity,
    KuduSystemManagedCleanupTarget,
};
use std::collections::HashMap;
use std::path::Path;

const PATH_VARIABLE: &str = "PATH";
const USER_SCOPE: &str = "user";
const SYSTEM_SCOPE: &str = "system";
const MAX_ENVIRONMENT_VALUE_BYTES: u32 = 1_048_576;
const MAX_ENVIRONMENT_CANDIDATES: usize = 4_096;
const EXPANSION_VARIABLES: &[&str] = &[
    "SystemRoot",
    "windir",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "ProgramData",
    "USERPROFILE",
    "LOCALAPPDATA",
    "APPDATA",
    "TEMP",
    "TMP",
];
const DEVELOPER_DIRECTORY_VARIABLES: &[&str] = &[
    "JAVA_HOME",
    "JDK_HOME",
    "JRE_HOME",
    "GOROOT",
    "GOBIN",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "NVM_HOME",
    "NVM_DIR",
    "NVM_SYMLINK",
    "CONDA_PREFIX",
    "CONDA_HOME",
    "VIRTUAL_ENV",
    "PYENV_ROOT",
    "ANDROID_HOME",
    "ANDROID_SDK_ROOT",
    "ANDROID_NDK_ROOT",
    "FLUTTER_ROOT",
    "FLUTTER_HOME",
    "PUB_CACHE",
    "GRADLE_HOME",
    "GRADLE_USER_HOME",
    "M2_HOME",
    "MAVEN_HOME",
    "DOTNET_ROOT",
    "DOTNET_INSTALL_DIR",
    "NUGET_PACKAGES",
    "RUBY_HOME",
    "GEM_HOME",
    "RBENV_ROOT",
    "PERL_HOME",
    "PHP_HOME",
    "COMPOSER_HOME",
    "SCALA_HOME",
    "SBT_HOME",
    "HASKELL_HOME",
    "STACK_ROOT",
    "CABAL_DIR",
    "DENO_INSTALL",
    "BUN_INSTALL",
    "PNPM_HOME",
    "YARN_GLOBAL_FOLDER",
    "VCPKG_ROOT",
    "CUDA_PATH",
    "CUDA_HOME",
    "DOCKER_CONFIG",
    "MINIKUBE_HOME",
    "HELM_HOME",
    "TERRAFORM_HOME",
    "PACKER_HOME",
    "GHCUP_HOME",
];

pub fn discover_kudu_environment_actions(
    cancellation: &CancellationToken,
) -> Result<Vec<KuduSystemManagedCleanupTarget>, String> {
    let system_environment = read_scope_environment(SYSTEM_SCOPE, cancellation)?;
    let user_environment = read_scope_environment(USER_SCOPE, cancellation)?;
    let mut merged_environment = system_environment.clone();
    merged_environment.extend(user_environment.clone());
    for (name, value) in std::env::vars_os() {
        merged_environment
            .entry(name.to_string_lossy().to_ascii_lowercase())
            .or_insert_with(|| value.to_string_lossy().into_owned());
    }
    let mut targets = Vec::new();
    for (scope, environment) in [
        (USER_SCOPE, user_environment),
        (SYSTEM_SCOPE, system_environment),
    ] {
        if cancellation.is_cancelled() {
            return Err("Kudu 环境变量扫描已取消。".to_owned());
        }
        if let Some(path_value) = find_case_insensitive(&environment, PATH_VARIABLE) {
            for value in path_value
                .split(';')
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                if cancellation.is_cancelled() {
                    return Err("Kudu 环境变量扫描已取消。".to_owned());
                }
                let expanded = expand_windows_variables(value, &merged_environment);
                if !is_existing_directory(&expanded) {
                    targets.push(environment_target(scope, PATH_VARIABLE, value));
                    if targets.len() > MAX_ENVIRONMENT_CANDIDATES {
                        return Err("Kudu 环境变量候选超过 4,096 项安全上限。".to_owned());
                    }
                }
            }
        }
        for variable in DEVELOPER_DIRECTORY_VARIABLES {
            if cancellation.is_cancelled() {
                return Err("Kudu 环境变量扫描已取消。".to_owned());
            }
            if let Some(value) = find_case_insensitive(&environment, variable) {
                let expanded = expand_windows_variables(&value, &merged_environment);
                if !is_existing_directory(&expanded) {
                    targets.push(environment_target(scope, variable, &value));
                    if targets.len() > MAX_ENVIRONMENT_CANDIDATES {
                        return Err("Kudu 环境变量候选超过 4,096 项安全上限。".to_owned());
                    }
                }
            }
        }
    }
    targets.sort_by(|left, right| left.subcategory.cmp(&right.subcategory));
    Ok(targets)
}

pub fn remove_kudu_environment_entry(
    target: &KuduSystemManagedCleanupTarget,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    let KuduSystemManagedCleanupIdentity::WindowsEnvironmentEntry {
        scope,
        variable,
        value,
    } = &target.identity
    else {
        return Err("环境变量候选缺少扫描时注册表身份。请重新扫描。".to_owned());
    };
    if target.action != KuduSystemManagedCleanupAction::OrphanedEnvironmentEntry {
        return Err("环境变量候选动作不匹配。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("环境变量清理已取消，注册表尚未修改。".to_owned());
    }
    if !valid_scope(scope) || !valid_environment_variable(variable) || value.trim().is_empty() {
        return Err("环境变量候选包含无效注册表字段。".to_owned());
    }
    if variable.eq_ignore_ascii_case(PATH_VARIABLE) {
        remove_path_entry(scope, value, cancellation)?;
    } else {
        let current = read_registry_environment_value(scope, variable)?
            .ok_or_else(|| "环境变量已不存在，请重新扫描。".to_owned())?;
        if !current.eq_ignore_ascii_case(value) {
            return Err("环境变量值在扫描后已变化，请重新扫描。".to_owned());
        }
        if cancellation.is_cancelled() {
            return Err("环境变量清理已取消，注册表尚未修改。".to_owned());
        }
        delete_registry_environment_value(scope, variable)?;
    }
    broadcast_environment_change();
    Ok(())
}

fn environment_target(scope: &str, variable: &str, value: &str) -> KuduSystemManagedCleanupTarget {
    KuduSystemManagedCleanupTarget {
        action: KuduSystemManagedCleanupAction::OrphanedEnvironmentEntry,
        subcategory: if variable.eq_ignore_ascii_case(PATH_VARIABLE) {
            format!("Orphaned PATH Entries ({scope}) → {value}")
        } else {
            format!("Orphaned Environment Variables ({scope}) → {variable} = {value}")
        },
        identity: KuduSystemManagedCleanupIdentity::WindowsEnvironmentEntry {
            scope: scope.to_owned(),
            variable: variable.to_owned(),
            value: value.to_owned(),
        },
    }
}

fn valid_scope(scope: &str) -> bool {
    scope == USER_SCOPE || scope == SYSTEM_SCOPE
}

fn valid_environment_variable(variable: &str) -> bool {
    variable.eq_ignore_ascii_case(PATH_VARIABLE)
        || DEVELOPER_DIRECTORY_VARIABLES
            .iter()
            .any(|allowed| variable.eq_ignore_ascii_case(allowed))
}

fn is_existing_directory(value: &str) -> bool {
    let path = value.trim().trim_matches('"');
    !path.is_empty() && Path::new(path).is_dir()
}

fn find_case_insensitive(environment: &HashMap<String, String>, name: &str) -> Option<String> {
    environment
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

fn expand_windows_variables(value: &str, environment: &HashMap<String, String>) -> String {
    let characters = value.chars().collect::<Vec<_>>();
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < characters.len() {
        if characters[index] == '%' {
            if let Some(relative_end) = characters[index + 1..].iter().position(|ch| *ch == '%') {
                let end = index + 1 + relative_end;
                let name = characters[index + 1..end].iter().collect::<String>();
                if let Some(replacement) = find_case_insensitive(environment, &name) {
                    output.push_str(&replacement);
                } else {
                    output.extend(&characters[index..=end]);
                }
                index = end + 1;
                continue;
            }
        }
        output.push(characters[index]);
        index += 1;
    }
    output
}

fn remove_path_entry(
    scope: &str,
    value: &str,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    let current = read_registry_environment_value(scope, PATH_VARIABLE)?
        .ok_or_else(|| "PATH 环境变量已不存在，请重新扫描。".to_owned())?;
    let new_value = remove_missing_path_entry(&current, value)?;
    if cancellation.is_cancelled() {
        return Err("环境变量清理已取消，注册表尚未修改。".to_owned());
    }
    write_registry_path(scope, &new_value)
}

fn remove_missing_path_entry(current: &str, value: &str) -> Result<String, String> {
    let entries = current
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect::<Vec<_>>();
    if !entries
        .iter()
        .any(|entry| entry.eq_ignore_ascii_case(value))
    {
        return Err("PATH 项在扫描后已变化，请重新扫描。".to_owned());
    }
    let filtered = entries
        .into_iter()
        .filter(|entry| !entry.eq_ignore_ascii_case(value))
        .collect::<Vec<_>>();
    if filtered.is_empty() {
        return Err("拒绝移除 PATH 的最后一项，以免破坏系统命令查找。".to_owned());
    }
    Ok(filtered.join(";"))
}

fn registry_location(
    scope: &str,
) -> Result<(windows::Win32::System::Registry::HKEY, String), String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    match scope {
        USER_SCOPE => Ok((HKEY_CURRENT_USER, "Environment".to_owned())),
        SYSTEM_SCOPE => Ok((
            HKEY_LOCAL_MACHINE,
            "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment".to_owned(),
        )),
        _ => Err("环境变量注册表范围无效。".to_owned()),
    }
}

fn read_scope_environment(
    scope: &str,
    cancellation: &CancellationToken,
) -> Result<HashMap<String, String>, String> {
    let mut environment = HashMap::new();
    for variable in std::iter::once(PATH_VARIABLE)
        .chain(EXPANSION_VARIABLES.iter().copied())
        .chain(DEVELOPER_DIRECTORY_VARIABLES.iter().copied())
    {
        if cancellation.is_cancelled() {
            return Err("Kudu 环境变量扫描已取消。".to_owned());
        }
        if let Some(value) = read_registry_environment_value(scope, variable)? {
            environment.insert(variable.to_ascii_lowercase(), value);
        }
    }
    Ok(environment)
}

fn read_registry_environment_value(scope: &str, variable: &str) -> Result<Option<String>, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        RegGetValueW, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    };

    let (root, subkey) = registry_location(scope)?;
    let subkey = wide(&subkey);
    let name = wide(variable);
    let accepted = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            PCWSTR::from_raw(name.as_ptr()),
            accepted,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!(
            "读取 {scope} 环境变量 {variable} 失败：Win32 {}。",
            status.0
        ));
    }
    if bytes == 0 || bytes > MAX_ENVIRONMENT_VALUE_BYTES || bytes % 2 != 0 {
        return Err(format!("环境变量 {variable} 长度超出安全上限或格式无效。"));
    }
    let mut buffer = vec![0u16; bytes as usize / 2];
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            PCWSTR::from_raw(name.as_ptr()),
            accepted,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.0 != 0 {
        return Err(format!(
            "读取 {scope} 环境变量 {variable} 失败：Win32 {}。",
            status.0
        ));
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    Ok(Some(
        std::ffi::OsString::from_wide(&buffer[..end])
            .to_string_lossy()
            .into_owned(),
    ))
}

fn write_registry_path(scope: &str, value: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegSetKeyValueW, REG_EXPAND_SZ};

    let (root, subkey) = registry_location(scope)?;
    let subkey = wide(&subkey);
    let name = wide(PATH_VARIABLE);
    let value = wide(value);
    let bytes = u32::try_from(value.len().saturating_mul(2))
        .map_err(|_| "PATH 环境变量超过注册表大小上限。".to_owned())?;
    let status = unsafe {
        RegSetKeyValueW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            PCWSTR::from_raw(name.as_ptr()),
            REG_EXPAND_SZ.0,
            Some(value.as_ptr().cast()),
            bytes,
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!("更新 {scope} PATH 失败：Win32 {}。", status.0))
    }
}

fn delete_registry_environment_value(scope: &str, variable: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::RegDeleteKeyValueW;

    let (root, subkey) = registry_location(scope)?;
    let subkey = wide(&subkey);
    let name = wide(variable);
    let status = unsafe {
        RegDeleteKeyValueW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            PCWSTR::from_raw(name.as_ptr()),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else if status.0 == ERROR_FILE_NOT_FOUND.0 {
        Err("环境变量已被其他程序移除，请重新扫描。".to_owned())
    } else {
        Err(format!(
            "移除环境变量 {variable} 失败：Win32 {}。",
            status.0
        ))
    }
}

fn broadcast_environment_change() {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };

    let setting = wide("Environment");
    let mut result = 0usize;
    let _ = unsafe {
        SendMessageTimeoutW(
            HWND(0xffffisize),
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(setting.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            5_000,
            Some(&mut result as *mut usize),
        )
    };
}

fn wide(value: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(value)
        .encode_wide()
        .chain([0])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        environment_target, expand_windows_variables, find_case_insensitive, is_existing_directory,
        remove_missing_path_entry, valid_environment_variable, valid_scope,
        DEVELOPER_DIRECTORY_VARIABLES,
    };
    use app_core::kudu_system_cleaner::{
        KuduSystemManagedCleanupAction, KuduSystemManagedCleanupIdentity,
    };
    use std::collections::HashMap;

    #[test]
    fn embeds_the_upstream_developer_directory_variable_allowlist() {
        assert_eq!(DEVELOPER_DIRECTORY_VARIABLES.len(), 51);
        assert!(valid_environment_variable("JAVA_HOME"));
        assert!(valid_environment_variable("path"));
        assert!(!valid_environment_variable("TEMP"));
        assert!(valid_scope("user"));
        assert!(valid_scope("system"));
        assert!(!valid_scope("machine"));
    }

    #[test]
    fn expands_registered_variables_case_insensitively_and_leaves_unknown_names() {
        let mut environment = HashMap::new();
        environment.insert("SystemRoot".to_owned(), r"C:\Windows".to_owned());
        assert_eq!(
            expand_windows_variables(r"%systemroot%\System32", &environment),
            r"C:\Windows\System32"
        );
        assert_eq!(
            expand_windows_variables(r"%UNKNOWN%\Tool", &environment),
            r"%UNKNOWN%\Tool"
        );
        assert_eq!(
            find_case_insensitive(&environment, "SYSTEMROOT").unwrap(),
            r"C:\Windows"
        );
    }

    #[test]
    fn existing_directory_check_strips_legacy_quotes_without_writing() {
        let directory = std::env::temp_dir();
        let quoted = format!("\"{}\"", directory.display());
        assert!(is_existing_directory(&quoted));
        assert!(!is_existing_directory(""));
    }

    #[test]
    fn creates_a_confirmation_bound_target_with_scope_and_value_identity() {
        let target = environment_target("user", "PATH", r"C:\Missing\Tool");
        assert_eq!(
            target.action,
            KuduSystemManagedCleanupAction::OrphanedEnvironmentEntry
        );
        assert!(target.subcategory.contains("user"));
        assert_eq!(
            target.identity,
            KuduSystemManagedCleanupIdentity::WindowsEnvironmentEntry {
                scope: "user".to_owned(),
                variable: "PATH".to_owned(),
                value: r"C:\Missing\Tool".to_owned(),
            }
        );
    }

    #[test]
    fn path_removal_preserves_other_entries_and_refuses_last_or_stale_entry() {
        assert_eq!(
            remove_missing_path_entry(r"C:\One;C:\Missing;C:\Two", r"c:\missing").unwrap(),
            r"C:\One;C:\Two"
        );
        assert!(remove_missing_path_entry(r"C:\Missing", r"C:\Missing").is_err());
        assert!(remove_missing_path_entry(r"C:\One;C:\Two", r"C:\Missing").is_err());
    }
}
