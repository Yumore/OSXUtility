use crate::{CommandSpec, ProcessRunner};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

pub const WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION: &str =
    "ENABLE-WIN11-DEBLOAT-OPTIONAL-FEATURE";
pub const WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION: &str =
    "UNDO-WIN11-DEBLOAT-OPTIONAL-FEATURE";

const DISM_TIMEOUT: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatOptionalFeatureStepResult {
    pub feature_name: String,
    pub enabling: bool,
    pub succeeded: bool,
    pub reboot_required: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub cancelled: bool,
    pub timed_out: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatOptionalFeatureResult {
    pub feature_id: String,
    pub enabling: bool,
    pub expected_steps: usize,
    pub cancelled: bool,
    pub steps: Vec<Win11DebloatOptionalFeatureStepResult>,
}

impl Win11DebloatOptionalFeatureResult {
    pub fn succeeded(&self) -> bool {
        !self.cancelled
            && self.steps.len() == self.expected_steps
            && !self.steps.is_empty()
            && self.steps.iter().all(|step| step.succeeded)
    }
}

pub fn run_win11_debloat_optional_feature(
    feature_id: &str,
    enabling: bool,
    confirmed: bool,
    confirmation_phrase: &str,
    cancellation: &CancellationToken,
) -> Result<Win11DebloatOptionalFeatureResult, AppError> {
    let expected_confirmation = if enabling {
        WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION
    } else {
        WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION
    };
    if !confirmed || confirmation_phrase != expected_confirmation {
        return Err(AppError::new(
            "Windows 可选功能操作需要勾选确认并输入对应的完整确认短语。",
        ));
    }
    let feature_names = optional_feature_plan(feature_id, enabling)?;
    if !is_elevated() {
        return Err(AppError::new("启用或禁用 Windows 可选功能需要管理员权限。"));
    }
    let executable = system_dism_path()?;
    let runner = ProcessRunner;
    let expected_steps = feature_names.len();
    let mut steps = Vec::with_capacity(feature_names.len());
    for feature_name in feature_names {
        if cancellation.is_cancelled() {
            break;
        }
        let result = runner.run(
            &dism_spec(&executable, feature_name, enabling),
            cancellation,
        )?;
        let reboot_required = result.exit_code == Some(3010);
        let succeeded =
            !result.timed_out && !result.cancelled && matches!(result.exit_code, Some(0 | 3010));
        steps.push(Win11DebloatOptionalFeatureStepResult {
            feature_name: feature_name.to_owned(),
            enabling,
            succeeded,
            reboot_required,
            exit_code: result.exit_code,
            stdout: result.stdout,
            stderr: result.stderr,
            cancelled: result.cancelled,
            timed_out: result.timed_out,
        });
        if !succeeded {
            break;
        }
    }
    Ok(Win11DebloatOptionalFeatureResult {
        feature_id: canonical_feature_id(feature_id)?,
        enabling,
        expected_steps,
        cancelled: cancellation.is_cancelled(),
        steps,
    })
}

fn canonical_feature_id(feature_id: &str) -> Result<String, AppError> {
    match feature_id.to_ascii_lowercase().as_str() {
        "enablewindowssandbox" => Ok("EnableWindowsSandbox".to_owned()),
        "enablewindowssubsystemforlinux" => Ok("EnableWindowsSubsystemForLinux".to_owned()),
        _ => Err(AppError::new("不支持的 Win11Debloat Windows 可选功能。")),
    }
}

fn optional_feature_plan(feature_id: &str, enabling: bool) -> Result<Vec<&'static str>, AppError> {
    let feature_id = canonical_feature_id(feature_id)?;
    let features: &[&str] = match feature_id.as_str() {
        "EnableWindowsSandbox" => &["Containers-DisposableClientVM"],
        "EnableWindowsSubsystemForLinux" if enabling => &[
            "VirtualMachinePlatform",
            "Microsoft-Windows-Subsystem-Linux",
        ],
        "EnableWindowsSubsystemForLinux" => &[
            "Microsoft-Windows-Subsystem-Linux",
            "VirtualMachinePlatform",
        ],
        _ => return Err(AppError::new("不支持的 Win11Debloat Windows 可选功能。")),
    };
    Ok(features.to_vec())
}

fn dism_spec(executable: &std::path::Path, feature_name: &str, enabling: bool) -> CommandSpec {
    let mut arguments = vec![OsString::from("/Online")];
    arguments.push(OsString::from(if enabling {
        "/Enable-Feature"
    } else {
        "/Disable-Feature"
    }));
    arguments.push(OsString::from(format!("/FeatureName:{feature_name}")));
    if enabling {
        arguments.push(OsString::from("/All"));
    }
    arguments.push(OsString::from("/NoRestart"));
    arguments.push(OsString::from("/English"));
    CommandSpec {
        executable: executable.to_path_buf(),
        arguments,
        working_directory: None,
        timeout: DISM_TIMEOUT,
        expected_sha256: None,
    }
}

#[cfg(windows)]
fn system_dism_path() -> Result<PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(AppError::new("无法通过 Windows API 获取系统目录。"));
    }
    let path = PathBuf::from(OsString::from_wide(&buffer[..length])).join("Dism.exe");
    if !path.is_file() {
        return Err(AppError::new(format!(
            "系统目录中没有找到 DISM：{}",
            path.display()
        )));
    }
    Ok(path)
}

#[cfg(not(windows))]
fn system_dism_path() -> Result<PathBuf, AppError> {
    Err(AppError::new(
        "Win11Debloat Windows 可选功能目前仅支持 Windows。",
    ))
}

#[cfg(windows)]
fn is_elevated() -> bool {
    use windows::Win32::UI::Shell::IsUserAnAdmin;
    unsafe { IsUserAnAdmin().as_bool() }
}

#[cfg(not(windows))]
fn is_elevated() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::{
        dism_spec, optional_feature_plan, Win11DebloatOptionalFeatureResult,
        Win11DebloatOptionalFeatureStepResult, WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION,
        WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION,
    };
    use std::path::Path;

    #[test]
    fn optional_feature_actions_use_fixed_legacy_names_and_order() {
        assert_eq!(
            optional_feature_plan("EnableWindowsSandbox", true).unwrap(),
            ["Containers-DisposableClientVM"]
        );
        assert_eq!(
            optional_feature_plan("enablewindowssandbox", true).unwrap(),
            ["Containers-DisposableClientVM"]
        );
        assert_eq!(
            optional_feature_plan("EnableWindowsSubsystemForLinux", true).unwrap(),
            [
                "VirtualMachinePlatform",
                "Microsoft-Windows-Subsystem-Linux"
            ]
        );
        assert_eq!(
            optional_feature_plan("EnableWindowsSubsystemForLinux", false).unwrap(),
            [
                "Microsoft-Windows-Subsystem-Linux",
                "VirtualMachinePlatform"
            ]
        );
        assert!(optional_feature_plan("UnknownFeature", true).is_err());
    }

    #[test]
    fn dism_commands_keep_online_feature_names_as_literal_arguments() {
        let enable = dism_spec(
            Path::new(r"C:\Windows\System32\Dism.exe"),
            "Containers-DisposableClientVM",
            true,
        );
        let args = enable
            .arguments
            .iter()
            .map(|argument| argument.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()
            .unwrap();
        assert_eq!(
            args,
            [
                "/Online",
                "/Enable-Feature",
                "/FeatureName:Containers-DisposableClientVM",
                "/All",
                "/NoRestart",
                "/English"
            ]
        );

        let disable = dism_spec(
            Path::new(r"C:\Windows\System32\Dism.exe"),
            "VirtualMachinePlatform",
            false,
        );
        let args = disable
            .arguments
            .iter()
            .map(|argument| argument.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()
            .unwrap();
        assert_eq!(
            args,
            [
                "/Online",
                "/Disable-Feature",
                "/FeatureName:VirtualMachinePlatform",
                "/NoRestart",
                "/English"
            ]
        );
    }

    #[test]
    fn incomplete_multi_feature_run_is_not_reported_as_success() {
        let step = Win11DebloatOptionalFeatureStepResult {
            feature_name: "VirtualMachinePlatform".to_owned(),
            enabling: true,
            succeeded: true,
            reboot_required: false,
            exit_code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
            cancelled: false,
            timed_out: false,
        };
        let partial = Win11DebloatOptionalFeatureResult {
            feature_id: "EnableWindowsSubsystemForLinux".to_owned(),
            enabling: true,
            expected_steps: 2,
            cancelled: false,
            steps: vec![step.clone()],
        };
        assert!(!partial.succeeded());
        let cancelled = Win11DebloatOptionalFeatureResult {
            expected_steps: 1,
            cancelled: true,
            steps: vec![step.clone()],
            ..partial.clone()
        };
        assert!(!cancelled.succeeded());
        let complete = Win11DebloatOptionalFeatureResult {
            expected_steps: 1,
            cancelled: false,
            steps: vec![step],
            ..partial
        };
        assert!(complete.succeeded());
    }

    #[test]
    fn optional_feature_changes_require_distinct_confirmation_before_platform_access() {
        assert!(super::run_win11_debloat_optional_feature(
            "EnableWindowsSandbox",
            true,
            false,
            WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION,
            &app_core::cancellation::CancellationToken::default(),
        )
        .is_err());
        assert!(super::run_win11_debloat_optional_feature(
            "EnableWindowsSandbox",
            false,
            true,
            WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION,
            &app_core::cancellation::CancellationToken::default(),
        )
        .is_err());
        assert!(super::run_win11_debloat_optional_feature(
            "Unknown",
            true,
            true,
            WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION,
            &app_core::cancellation::CancellationToken::default(),
        )
        .is_err());
    }
}
