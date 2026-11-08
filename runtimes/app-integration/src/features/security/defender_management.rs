use app_core::cancellation::CancellationToken;
use app_core::defender_management::{
    DefenderManagementCommand, DefenderManagementProvider, DefenderManagementRequest,
    DefenderManagementResult,
};
use app_core::error::AppError;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::defender_scan::{ensure_elevated, locate_mpcmdrun};
use crate::{CommandSpec, ProcessRunner};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsDefenderManagement;

impl DefenderManagementProvider for WindowsDefenderManagement {
    fn execute(
        &self,
        request: &DefenderManagementRequest,
        cancellation: &CancellationToken,
    ) -> Result<DefenderManagementResult, AppError> {
        let command = request
            .command
            .ok_or_else(|| AppError::new("DefenderCommand 是必需参数。"))?;
        let arguments = request.validate_and_build_arguments()?;
        #[cfg(windows)]
        {
            execute_windows(command, request, arguments, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = (request, arguments, cancellation);
            Err(AppError::new("Defender 管理命令目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn execute_windows(
    command: DefenderManagementCommand,
    request: &DefenderManagementRequest,
    arguments: Vec<String>,
    cancellation: &CancellationToken,
) -> Result<DefenderManagementResult, AppError> {
    ensure_elevated()?;
    let executable = locate_mpcmdrun()?;
    let mut arguments = arguments
        .into_iter()
        .map(OsString::from)
        .collect::<Vec<_>>();
    match command {
        DefenderManagementCommand::CheckExclusion => resolve_argument_path(
            &mut arguments,
            "-Path",
            request.target_path.as_deref(),
            false,
        )?,
        DefenderManagementCommand::RestoreQuarantine => resolve_argument_path(
            &mut arguments,
            "-Path",
            request.restore_location.as_deref(),
            false,
        )?,
        _ => {}
    }
    resolve_argument_path(
        &mut arguments,
        "-SupportLogLocation",
        request.support_log_location.as_deref(),
        false,
    )?;
    resolve_argument_path(
        &mut arguments,
        "-File",
        request.target_path.as_deref(),
        true,
    )?;

    let output = ProcessRunner.run(
        &CommandSpec {
            executable: executable.clone(),
            arguments,
            working_directory: executable.parent().map(Path::to_path_buf),
            timeout: Duration::from_secs(60 * 60),
            expected_sha256: None,
        },
        cancellation,
    )?;
    let mut combined_output = output.stdout;
    if !output.stderr.trim().is_empty() {
        if !combined_output.is_empty() {
            combined_output.push('\n');
        }
        combined_output.push_str(output.stderr.trim());
    }
    Ok(DefenderManagementResult {
        command,
        executable_path: executable.to_string_lossy().into_owned(),
        exit_code: output.exit_code,
        output: combined_output,
        elapsed: output.elapsed,
        timed_out: output.timed_out,
        cancelled: output.cancelled,
    })
}

#[cfg(windows)]
fn resolve_argument_path(
    arguments: &mut [OsString],
    option: &str,
    raw_path: Option<&str>,
    require_existing: bool,
) -> Result<(), AppError> {
    let Some(argument) = arguments
        .iter_mut()
        .enumerate()
        .find(|(_, argument)| argument.to_string_lossy().eq_ignore_ascii_case(option))
        .map(|(index, _)| index)
    else {
        return Ok(());
    };
    let raw_path = raw_path.ok_or_else(|| AppError::new(format!("{option} 缺少路径参数。")))?;
    let path = resolve_defender_path(raw_path, require_existing)?;
    let value_index = argument + 1;
    let value = arguments
        .get_mut(value_index)
        .ok_or_else(|| AppError::new(format!("{option} 缺少路径参数。")))?;
    *value = path.into_os_string();
    Ok(())
}

#[cfg(windows)]
fn resolve_defender_path(raw_path: &str, require_existing: bool) -> Result<PathBuf, AppError> {
    if raw_path.trim().is_empty() {
        return Err(AppError::new("路径参数不能为空。"));
    }
    let expanded = expand_windows_environment_variables(raw_path);
    let path = PathBuf::from(expanded);
    let absolute =
        std::path::absolute(&path).map_err(|error| AppError::new(format!("路径无效：{error}")))?;
    if require_existing {
        std::fs::metadata(&absolute)
            .map_err(|error| AppError::new(format!("目标路径不存在或无法读取：{error}")))?;
    }
    Ok(absolute)
}

#[cfg(windows)]
fn expand_windows_environment_variables(path: &str) -> String {
    app_core::path_expansion::expand_windows_environment_variables(path)
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn expands_known_environment_variables_and_keeps_unknown_tokens() {
        let expanded =
            super::expand_windows_environment_variables("%SystemRoot%\\x\\%UNSET_AD_TEST%")
                .to_ascii_lowercase();
        assert!(expanded.starts_with(&std::env::var("SystemRoot").unwrap().to_ascii_lowercase()));
        assert!(expanded.ends_with("%unset_ad_test%"));
    }
}
