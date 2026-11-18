#[cfg(windows)]
use std::path::Path;
#[cfg(windows)]
use std::process::Command;

#[cfg(windows)]
const TASK_NAME: &str = "OSXUtility Unified at sign-in";
#[cfg(windows)]
const LEGACY_TASK_NAME: &str = "C盘强力清理工具 开机自启";

pub fn register_current_application() -> Result<(), String> {
    set_current_application_autostart(true)
}

pub fn set_current_application_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        set_current_application_autostart_windows(enabled)
    }
    #[cfg(not(windows))]
    {
        Err("Application logon task registration is only available on Windows.".to_owned())
    }
}

#[cfg(windows)]
fn set_current_application_autostart_windows(enabled: bool) -> Result<(), String> {
    use app_core::kudu_startup::{KuduStartupProvider, StartupScanReport, StartupSource};

    let report = crate::WindowsKuduStartup.scan()?;
    reject_incomplete_scan(&report)?;
    let executable = std::env::current_exe()
        .map_err(|error| format!("Could not locate the current application executable: {error}"))?;
    let executable_text = validate_executable(&executable)?;

    let current_task = report.items.iter().find(|item| {
        item.source == StartupSource::ScheduledTask
            && item
                .location
                .eq_ignore_ascii_case(&format!("\\{TASK_NAME}"))
    });
    if let Some(item) = current_task {
        if !command_targets_executable(&item.command, &executable) {
            return Err(
                "A Task Scheduler item already uses the OSXUtility sign-in task name. Review it in Startup before changing it."
                    .to_owned(),
            );
        }
        if item.enabled != Some(enabled) {
            crate::WindowsKuduStartup.set_enabled(item, enabled)?;
        }
        return Ok(());
    }
    let legacy_task = report.items.iter().find(|item| {
        item.source == StartupSource::ScheduledTask
            && item
                .location
                .eq_ignore_ascii_case(&format!("\\{LEGACY_TASK_NAME}"))
    });
    if let Some(item) =
        legacy_task.filter(|item| command_targets_executable(&item.command, &executable))
    {
        if item.enabled != Some(enabled) {
            crate::WindowsKuduStartup.set_enabled(item, enabled)?;
        }
        return Ok(());
    }
    if !enabled {
        return Ok(());
    }
    let task_command = format!("\"{executable_text}\" --startup");
    let schtasks =
        crate::scheduled_cleanup_task::schtasks_path().map_err(|error| error.to_string())?;
    if task_exists(&schtasks)? {
        return Err(
            "A Task Scheduler item with the OSXUtility sign-in identity already exists. It was not changed; review it in Startup before proceeding."
                .to_owned(),
        );
    }
    let mut command = Command::new(&schtasks);
    command
        .args(["/Create", "/TN", TASK_NAME, "/TR"])
        .arg(task_command)
        .args(["/SC", "ONLOGON", "/RL", "HIGHEST"]);
    command.stdin(std::process::Stdio::null());
    let output = crate::run_hidden_output(&mut command, &schtasks)
        .map_err(|error| format!("Could not start Task Scheduler: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Task Scheduler could not register the application logon task (exit code {:?}).",
            output.status.code()
        ));
    }

    let verified = crate::WindowsKuduStartup.scan().map_err(|error| {
        format!("The task was created, but Startup could not verify it: {error}")
    })?;
    if !verified.items.iter().any(|item| {
        item.source == StartupSource::ScheduledTask
            && item
                .location
                .eq_ignore_ascii_case(&format!("\\{TASK_NAME}"))
            && command_targets_executable(&item.command, &executable)
    }) {
        return Err(
            "Task Scheduler reported success, but the new application task could not be verified in Startup."
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(windows)]
fn task_exists(schtasks: &Path) -> Result<bool, String> {
    let output = crate::run_hidden_output(
        Command::new(schtasks)
            .args(["/Query", "/TN", TASK_NAME])
            .stdin(std::process::Stdio::null()),
        schtasks,
    )
    .map_err(|error| format!("Could not query Task Scheduler: {error}"))?;
    Ok(output.status.success())
}

#[cfg(windows)]
fn reject_incomplete_scan(
    report: &app_core::kudu_startup::StartupScanReport,
) -> Result<(), String> {
    if report.truncated || !report.warnings.is_empty() {
        return Err(
            "The Windows Startup scan is incomplete; refusing to create a task that might overwrite an existing item. Rescan after resolving the reported scan warnings."
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(windows)]
fn validate_executable(executable: &Path) -> Result<&str, String> {
    if !executable.is_absolute() {
        return Err("The current application executable path is not absolute.".to_owned());
    }
    let text = executable.to_str().ok_or_else(|| {
        "The current application executable path cannot be represented safely for a logon task."
            .to_owned()
    })?;
    if text.is_empty()
        || text.len() > 32 * 1024
        || text.contains('"')
        || text.chars().any(char::is_control)
    {
        return Err(
            "The current application executable path is not safe for a logon task.".to_owned(),
        );
    }
    let metadata = std::fs::metadata(executable).map_err(|error| {
        format!("Could not inspect the current application executable: {error}")
    })?;
    if !metadata.file_type().is_file() {
        return Err("The current application executable is not a regular file.".to_owned());
    }
    Ok(text)
}

#[cfg(windows)]
fn command_targets_executable(command: &str, executable: &Path) -> bool {
    let Some(executable) = executable.to_str() else {
        return false;
    };
    let command = command.trim();
    let quoted = format!("\"{executable}\"");
    let quoted_with_startup = format!("{quoted} --startup");
    let executable_with_startup = format!("{executable} --startup");
    command.eq_ignore_ascii_case(&quoted)
        || command.eq_ignore_ascii_case(executable)
        || command.eq_ignore_ascii_case(&quoted_with_startup)
        || command.eq_ignore_ascii_case(&executable_with_startup)
}
