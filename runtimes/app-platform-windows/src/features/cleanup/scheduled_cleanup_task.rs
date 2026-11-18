use std::collections::{BTreeMap, BTreeSet};
#[cfg(windows)]
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(windows)]
use std::process::{ExitStatus, Stdio};
#[cfg(windows)]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
#[cfg(windows)]
use std::time::{Duration, Instant};

use crate::scheduled_cleanup_preset::WindowsScheduledCleanupPresetStore;
use app_core::error::AppError;
use app_core::scheduled_cleanup_preset::ScheduledCleanupUninstallConfiguration;
pub use app_core::scheduled_cleanup_task::ScheduledCleanupTask;
use app_core::scheduled_cleanup_task::{
    normalize_scheduled_cleanup_task_name, ScheduledCleanupDeletionMode, ScheduledCleanupLogInfo,
    ScheduledCleanupLogSource, ScheduledCleanupTaskInfo, ScheduledCleanupTaskProvider,
    SCHEDULED_CLEANUP_TASK_PREFIX,
};

const RUN_CONFIRMATION: &str = "SCHEDULED-CLEANUP";
const MAX_SCHEDULED_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SCHEDULED_LOG_COUNT: usize = 200;
#[cfg(windows)]
const MAX_SCHEDULED_TASK_QUERY_OUTPUT_BYTES: usize = 32 * 1024 * 1024;
#[cfg(windows)]
const MAX_SCHEDULED_TASK_QUERY_ERROR_BYTES: usize = 256 * 1024;
#[cfg(windows)]
const MAX_SCHEDULED_TASK_ERROR_CONTEXT_BYTES: usize = 2048;
#[cfg(windows)]
const SCHEDULED_TASK_QUERY_TIMEOUT: Duration = Duration::from_secs(20);
const SCHEDULED_CLEANUP_FEATURE_ARGUMENTS: [(&str, &str); 5] = [
    ("clean", "-FeatureClean"),
    ("empty_dirs", "-FeatureEmptyDirs"),
    ("shortcuts", "-FeatureShortcuts"),
    ("registry_cleanup", "-FeatureRegistryCleanup"),
    ("uninstall_std", "-FeatureUninstallStd"),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsScheduledCleanupTaskManager;

impl WindowsScheduledCleanupTaskManager {
    pub fn list_logs(&self) -> Result<Vec<ScheduledCleanupLogInfo>, AppError> {
        let directory = scheduled_logs_directory()?;
        std::fs::create_dir_all(&directory)
            .map_err(|error| AppError::new(format!("创建计划清理日志目录失败：{error}")))?;
        let mut logs = Vec::new();
        append_scheduled_cleanup_logs(
            &directory,
            ScheduledCleanupLogSource::Current,
            true,
            &mut logs,
        )?;
        let legacy_directories = legacy_scheduled_log_directories()?;
        for legacy_directory in legacy_directories {
            let legacy_log_directory = legacy_directory.join("scheduled_logs");
            if legacy_log_directory == directory {
                continue;
            }
            append_scheduled_cleanup_logs(
                &legacy_log_directory,
                ScheduledCleanupLogSource::LegacyConfig {
                    directory: legacy_directory,
                },
                false,
                &mut logs,
            )?;
        }
        logs.sort_by(|(left_time, left), (right_time, right)| {
            right_time
                .cmp(left_time)
                .then_with(|| right.filename.cmp(&left.filename))
                .then_with(|| right.source.cmp(&left.source))
        });
        logs.truncate(MAX_SCHEDULED_LOG_COUNT);
        Ok(logs.into_iter().map(|(_, log)| log).collect())
    }

    pub fn read_log(&self, log: &ScheduledCleanupLogInfo) -> Result<String, AppError> {
        if !is_scheduled_cleanup_log_filename(&log.filename) {
            return Err(AppError::new("计划清理日志文件名无效。"));
        }
        let directory = match &log.source {
            ScheduledCleanupLogSource::Current => scheduled_logs_directory()?,
            ScheduledCleanupLogSource::LegacyConfig { directory } => {
                if !legacy_scheduled_log_directories()?.contains(directory) {
                    return Err(AppError::new(
                        "计划清理日志来源已不再是受支持的旧配置目录。",
                    ));
                }
                directory.join("scheduled_logs")
            }
        };
        ensure_scheduled_logs_path_safe(&directory)?;
        let path = directory.join(&log.filename);
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| AppError::new(format!("读取计划清理日志信息失败：{error}")))?;
        if !metadata.file_type().is_file() {
            return Err(AppError::new("计划清理日志不是普通文件。"));
        }
        if metadata.len() > MAX_SCHEDULED_LOG_BYTES {
            return Err(AppError::new("计划清理日志超过 2 MiB，只读预览已停止。"));
        }
        let bytes = std::fs::read(path)
            .map_err(|error| AppError::new(format!("读取计划清理日志失败：{error}")))?;
        if bytes.len() as u64 > MAX_SCHEDULED_LOG_BYTES {
            return Err(AppError::new(
                "计划清理日志在读取期间超过 2 MiB，只读预览已停止。",
            ));
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn open_logs_directory(&self) -> Result<(), AppError> {
        let directory = scheduled_logs_directory()?;
        std::fs::create_dir_all(&directory)
            .map_err(|error| AppError::new(format!("创建计划清理日志目录失败：{error}")))?;
        ensure_scheduled_logs_path_safe(&directory)?;
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

            let operation = "open".encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let executable = "explorer.exe"
                .encode_utf16()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let arguments = directory
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let result = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR::from_raw(operation.as_ptr()),
                    PCWSTR::from_raw(executable.as_ptr()),
                    PCWSTR::from_raw(arguments.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if result.0 as isize <= 32 {
                return Err(AppError::new(format!(
                    "打开计划清理日志目录失败（ShellExecute 返回 {}）。",
                    result.0 as isize
                )));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("C Cleaner Plus 计划任务仅支持 Windows。"))
        }
    }

    pub fn create(&self, task: &ScheduledCleanupTask) -> Result<(), AppError> {
        self.create_task(task, false, None)
    }

    pub fn create_with_uninstall_configuration(
        &self,
        task: &ScheduledCleanupTask,
        configuration: &ScheduledCleanupUninstallConfiguration,
    ) -> Result<(), AppError> {
        self.create_task(task, false, Some(configuration))
    }

    pub fn convert_legacy(&self, task: &ScheduledCleanupTask) -> Result<(), AppError> {
        self.create_task(task, true, None)
    }

    pub fn convert_legacy_with_uninstall_configuration(
        &self,
        task: &ScheduledCleanupTask,
        configuration: &ScheduledCleanupUninstallConfiguration,
    ) -> Result<(), AppError> {
        self.create_task(task, true, Some(configuration))
    }

    fn create_task(
        &self,
        task: &ScheduledCleanupTask,
        convert_legacy: bool,
        uninstall_configuration: Option<&ScheduledCleanupUninstallConfiguration>,
    ) -> Result<(), AppError> {
        ensure_administrator()?;
        let task_name = normalize_scheduled_cleanup_task_name(&task.name)?;
        if task.features.is_empty() {
            return Err(AppError::new("至少需要选择一个定时清理功能。"));
        }
        if task.features.iter().any(|feature| {
            ![
                "clean",
                "empty_dirs",
                "shortcuts",
                "registry_cleanup",
                "uninstall_std",
            ]
            .contains(feature)
        }) {
            return Err(AppError::new("定时任务包含尚未迁移的清理功能。"));
        }
        if task.features.contains("uninstall_std") {
            if let Some(configuration) = uninstall_configuration {
                validate_scheduled_uninstall_configuration(configuration)?;
            } else {
                let saved = WindowsScheduledCleanupPresetStore
                    .load_all()?
                    .into_iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&task_name))
                    .map(|(_, preset)| preset)
                    .ok_or_else(|| AppError::new("标准卸载需要已保存的完整应用目标列表。"))?;
                if saved.uninstall_application_count == 0
                    || saved.uninstall_application_count != saved.uninstall_applications.len()
                {
                    return Err(AppError::new("标准卸载需要已保存的完整应用目标列表。"));
                }
            }
        } else if uninstall_configuration.is_some() {
            return Err(AppError::new("未启用标准卸载时不能保存卸载应用目标。"));
        }
        let schedule_args = task.schedule.schtasks_arguments()?;
        let executable = cli_executable_path()?;
        let existing = self
            .list()?
            .into_iter()
            .find(|existing| existing.name.eq_ignore_ascii_case(&task_name));
        if let Some(existing) = existing {
            if convert_legacy {
                if !is_legacy_c_cleaner_command(&existing.command, &task_name) {
                    return Err(AppError::new(
                        "所选任务不是可识别的旧版 C Cleaner Plus 定时清理命令，拒绝迁移。",
                    ));
                }
                let existing_features = legacy_c_cleaner_features(&existing.command, &task_name)
                    .ok_or_else(|| AppError::new("无法安全解析旧版任务功能。"))?;
                if existing_features != task.features {
                    return Err(AppError::new(
                        "迁移任务的功能与旧任务不一致。请刷新并按旧任务功能重新选择后再试。",
                    ));
                }
                if legacy_c_cleaner_deletion_mode(&existing.command, &task_name)
                    != Some(task.deletion_mode)
                {
                    return Err(AppError::new(
                        "迁移任务的删除方式与旧任务不一致。请重新选择旧任务显示的删除方式后再试。",
                    ));
                }
                if task.features.contains("uninstall_std") {
                    let preset = WindowsScheduledCleanupPresetStore
                        .load_all()?
                        .into_iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case(&task_name))
                        .map(|(_, preset)| preset)
                        .ok_or_else(|| AppError::new("旧任务缺少卸载目标预设，拒绝迁移。"))?;
                    if preset.uninstall_application_count == 0
                        || preset.uninstall_application_count != preset.uninstall_applications.len()
                    {
                        return Err(AppError::new(
                            "旧任务卸载目标为空或存在无法识别的项目，拒绝迁移。",
                        ));
                    }
                }
            } else if !is_current_managed_cleanup_command(
                &existing.command,
                &executable,
                &task_name,
            ) {
                return Err(AppError::new(
                    "同名任务不是由当前 Rust CLI 创建的，拒绝覆盖旧版或其他程序的任务。",
                ));
            }
        } else if convert_legacy {
            return Err(AppError::new(
                "找不到可迁移的旧版计划任务，拒绝创建替代任务。",
            ));
        }
        let command_text =
            build_cleanup_command(&executable, &task_name, &task.features, task.deletion_mode);
        let executable = schtasks_path()?;
        let mut command = Command::new(&executable);
        command
            .args(["/Create", "/TN"])
            .arg(&task_name)
            .arg("/TR")
            .arg(command_text)
            .args(["/RL", "HIGHEST", "/F"])
            .args(schedule_args);
        run_scheduler_command(command, &executable)?;
        WindowsScheduledCleanupPresetStore
            .save_task(&task_name, &task.features, uninstall_configuration)
            .map_err(|error| {
                AppError::new(format!(
                    "计划任务已创建或更新，但保存其 Rust 预设失败：{error}"
                ))
            })
    }

    pub fn delete(&self, name: &str) -> Result<(), AppError> {
        ensure_administrator()?;
        let task_name = validate_managed_task_name(name)?;
        let task_path = format!("\\{task_name}");
        super::kudu_task_scheduler::delete_task_path(&task_path).map_err(AppError::new)?;
        WindowsScheduledCleanupPresetStore
            .delete_task(&task_name)
            .map_err(|error| AppError::new(format!("计划任务已删除，但清理对应预设失败：{error}")))
    }

    pub fn run(&self, name: &str) -> Result<(), AppError> {
        let task_name = validate_managed_task_name(name)?;
        let executable = cli_executable_path()?;
        let existing = self
            .list()?
            .into_iter()
            .find(|task| task.name.eq_ignore_ascii_case(&task_name))
            .ok_or_else(|| AppError::new("找不到所选 C Cleaner Plus 计划任务。"))?;
        if !is_current_managed_cleanup_command(&existing.command, &executable, &task_name) {
            return Err(AppError::new(
                "只允许运行当前 Rust ScheduledCleanup 任务。旧版、回收站模式或外部任务请先迁移或重新创建；无法安全映射的任务不会从 Rust UI 触发。",
            ));
        }
        let task_path = format!("\\{task_name}");
        super::kudu_task_scheduler::run_validated_scheduled_cleanup_task(
            &task_path,
            &existing.command,
        )
        .map_err(AppError::new)
    }

    pub fn list(&self) -> Result<Vec<ScheduledCleanupTaskInfo>, AppError> {
        self.list_with_fallback_marker().map(|(tasks, _)| tasks)
    }

    pub fn list_with_fallback_marker(
        &self,
    ) -> Result<(Vec<ScheduledCleanupTaskInfo>, bool), AppError> {
        let presets = WindowsScheduledCleanupPresetStore.load_all()?;
        let enumerated = super::kudu_task_scheduler::enumerate_root_scheduled_tasks(
            SCHEDULED_CLEANUP_TASK_PREFIX,
        );
        let (mut tasks, used_fallback) = match enumerated {
            Ok(entries) => (
                entries
                    .into_iter()
                    .map(|entry| {
                        let name = entry
                            .path
                            .strip_prefix('\\')
                            .ok_or_else(|| AppError::new("计划清理任务路径缺少根目录前缀。"))?
                            .to_owned();
                        let command = entry.single_exec_action.map_or_else(String::new, |action| {
                            let mut command = quote_windows_argument(&action.executable_path);
                            if !action.arguments.is_empty() {
                                command.push(' ');
                                command.push_str(&action.arguments);
                            }
                            command
                        });
                        let preset = scheduled_cleanup_preset(&presets, &name);
                        Ok(ScheduledCleanupTaskInfo {
                            name,
                            state: entry.state,
                            next_run: entry.next_run,
                            last_run: entry.last_run,
                            last_result: entry.last_result,
                            schedule: entry.schedule,
                            // Empty command deliberately makes run()'s exact Rust-command check fail
                            // for zero, multiple, or non-Exec actions.
                            command,
                            preset,
                        })
                    })
                    .collect::<Result<Vec<_>, AppError>>()?,
                false,
            ),
            Err(com_error) => {
                #[cfg(windows)]
                {
                    (
                        list_root_scheduled_tasks_with_schtasks()
                            .map_err(|fallback_error| {
                                AppError::new(format!(
                                    "读取计划清理任务列表失败：{com_error}；schtasks 回退也失败：{fallback_error}"
                                ))
                            })?
                            .into_iter()
                            .map(|mut task| {
                                task.preset = scheduled_cleanup_preset(&presets, &task.name);
                                task
                            })
                            .collect(),
                        true,
                    )
                }
                #[cfg(not(windows))]
                {
                    return Err(AppError::new(format!(
                        "读取计划清理任务列表失败：{com_error}"
                    )));
                }
            }
        };
        tasks.sort_by_key(|task| task.name.to_lowercase());
        Ok((tasks, used_fallback))
    }
}

fn scheduled_cleanup_preset(
    presets: &BTreeMap<String, app_core::scheduled_cleanup_preset::ScheduledCleanupTaskPreset>,
    task_name: &str,
) -> Option<app_core::scheduled_cleanup_preset::ScheduledCleanupTaskPreset> {
    presets
        .iter()
        .find(|(preset_name, _)| preset_name.eq_ignore_ascii_case(task_name))
        .map(|(_, preset)| preset.clone())
}

#[cfg(windows)]
fn list_root_scheduled_tasks_with_schtasks() -> Result<Vec<ScheduledCleanupTaskInfo>, String> {
    let executable = schtasks_path().map_err(|error| error.to_string())?;
    let (status, stdout, stderr) = run_bounded_schtasks_query(&executable)?;
    if !status.success() {
        return Err(format!(
            "退出码 {:?}：{} {}",
            status.code(),
            bounded_schtasks_error_context(&stdout),
            bounded_schtasks_error_context(&stderr)
        ));
    }

    let output = decode_scheduler_output(&stdout);
    let records = parse_csv_records(&output);
    if records.is_empty() || records[0].len() < 18 {
        return Err("schtasks 没有返回可识别的详细 CSV 任务列表。".to_owned());
    }

    let prefix = SCHEDULED_CLEANUP_TASK_PREFIX;
    let mut tasks = Vec::new();
    for fields in records.iter().skip(1) {
        let Some(full_name) = fields.get(1).map(|name| name.trim()) else {
            continue;
        };
        let Some(task_name) = full_name.strip_prefix('\\') else {
            continue;
        };
        // The cleanup task manager only operates on root-level task paths.
        if task_name.contains('\\')
            || !task_name
                .get(..prefix.len())
                .is_some_and(|value| value.eq_ignore_ascii_case(prefix))
        {
            continue;
        }
        let mut task = scheduled_task_info_from_csv(fields)
            .ok_or_else(|| "schtasks 返回了字段不完整的计划清理任务记录。".to_owned())?;
        task.name = task_name.to_owned();
        tasks.push(task);
    }
    Ok(tasks)
}

#[cfg(windows)]
fn bounded_schtasks_error_context(bytes: &[u8]) -> String {
    let output = decode_scheduler_output(bytes);
    let output = output.trim();
    let mut end = output.len().min(MAX_SCHEDULED_TASK_ERROR_CONTEXT_BYTES);
    while !output.is_char_boundary(end) {
        end -= 1;
    }
    if end < output.len() {
        format!("{}…", &output[..end])
    } else {
        output.to_owned()
    }
}

#[cfg(windows)]
fn run_bounded_schtasks_query(executable: &Path) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), String> {
    use std::os::windows::process::CommandExt;

    let mut command = Command::new(executable);
    command
        .args(["/Query", "/FO", "CSV", "/V"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000);
    let mut child = command
        .spawn()
        .map_err(|error| format!("无法启动 schtasks：{error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "schtasks 标准输出管道不可用。".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "schtasks 错误输出管道不可用。".to_owned())?;
    let overflow = Arc::new(AtomicBool::new(false));
    let stdout_overflow = Arc::clone(&overflow);
    let stdout_reader = std::thread::spawn(move || {
        read_bounded_process_pipe(
            stdout,
            MAX_SCHEDULED_TASK_QUERY_OUTPUT_BYTES,
            stdout_overflow,
        )
    });
    let stderr_overflow = Arc::clone(&overflow);
    let stderr_reader = std::thread::spawn(move || {
        read_bounded_process_pipe(
            stderr,
            MAX_SCHEDULED_TASK_QUERY_ERROR_BYTES,
            stderr_overflow,
        )
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if overflow.load(Ordering::Relaxed) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("schtasks 输出超过读取上限。".to_owned());
            }
            Ok(None) if started.elapsed() >= SCHEDULED_TASK_QUERY_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("schtasks 任务枚举超过 20 秒上限。".to_owned());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("等待 schtasks 完成失败：{error}"));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| "读取 schtasks 标准输出时发生线程错误。".to_owned())?
        .map_err(|error| format!("读取 schtasks 标准输出失败：{error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "读取 schtasks 错误输出时发生线程错误。".to_owned())?
        .map_err(|error| format!("读取 schtasks 错误输出失败：{error}"))?;
    if overflow.load(Ordering::Relaxed) {
        return Err("schtasks 输出超过读取上限。".to_owned());
    }
    Ok((status?, stdout, stderr))
}

#[cfg(windows)]
fn read_bounded_process_pipe<R: Read>(
    mut reader: R,
    limit: usize,
    overflow: Arc<AtomicBool>,
) -> io::Result<Vec<u8>> {
    let mut contents = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            return Ok(contents);
        }
        let available = limit.saturating_sub(contents.len());
        contents.extend_from_slice(&buffer[..count.min(available)]);
        if count > available {
            overflow.store(true, Ordering::Relaxed);
        }
    }
}

fn validate_scheduled_uninstall_configuration(
    configuration: &ScheduledCleanupUninstallConfiguration,
) -> Result<(), AppError> {
    use app_core::c_cleaner_uninstall::MAX_UNINSTALL_ENTRIES;

    if configuration.applications.is_empty()
        || configuration.applications.len() > MAX_UNINSTALL_ENTRIES
    {
        return Err(AppError::new("标准卸载应用数量必须在 1 到 800 之间。"));
    }
    if configuration
        .timeout_seconds
        .is_some_and(|seconds| !(30..=7200).contains(&seconds))
    {
        return Err(AppError::new("标准卸载超时必须在 30 到 7200 秒之间。"));
    }
    let mut seen = std::collections::BTreeSet::new();
    for application in &configuration.applications {
        if application.name.trim().is_empty()
            || application.name.chars().count() > 512
            || application.name.chars().any(char::is_control)
            || crate::scheduled_cleanup_uninstall::validate_uninstall_registry_path(
                &application.registry_path,
            )
            .is_none()
            || !seen.insert(application.registry_path.to_ascii_lowercase())
        {
            return Err(AppError::new(
                "标准卸载目标名称或卸载注册表路径无效，已拒绝保存。",
            ));
        }
    }
    Ok(())
}

fn scheduled_logs_directory() -> Result<PathBuf, AppError> {
    Ok(crate::current_ccleaner_data_directory()?.join("scheduled_logs"))
}

fn legacy_scheduled_log_directories() -> Result<Vec<PathBuf>, AppError> {
    let mut directories = crate::legacy_ccleaner_config::legacy_config_directories()?;
    for directory in crate::ccleaner_config_directory::previous_rust_ccleaner_data_directories() {
        if !directories.contains(&directory) {
            directories.push(directory);
        }
    }
    Ok(directories)
}

pub(crate) fn is_scheduled_cleanup_log_filename(filename: &str) -> bool {
    filename.starts_with("scheduled_clean_")
        && filename.ends_with(".log")
        && PathBuf::from(filename)
            .file_name()
            .is_some_and(|name| name == filename)
        && !filename.chars().any(char::is_control)
}

fn append_scheduled_cleanup_logs(
    directory: &Path,
    source: ScheduledCleanupLogSource,
    required: bool,
    logs: &mut Vec<(std::time::SystemTime, ScheduledCleanupLogInfo)>,
) -> Result<(), AppError> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) if !required => return Ok(()),
        Ok(_) => return Err(AppError::new("计划清理日志目录不是普通目录。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !required => return Ok(()),
        Err(error) => {
            return Err(AppError::new(format!("读取计划清理日志目录失败：{error}")));
        }
    }
    if let Err(error) = ensure_scheduled_logs_path_safe(directory) {
        if required {
            return Err(error);
        }
        return Ok(());
    }
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !required => return Ok(()),
        Err(_) if !required => return Ok(()),
        Err(error) => {
            return Err(AppError::new(format!("读取计划清理日志目录失败：{error}")));
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) if required => {
                return Err(AppError::new(format!("读取计划清理日志条目失败：{error}")));
            }
            Err(_) => continue,
        };
        let filename = entry.file_name().to_string_lossy().into_owned();
        if !is_scheduled_cleanup_log_filename(&filename) {
            continue;
        }
        let metadata = match std::fs::symlink_metadata(entry.path()) {
            Ok(metadata) if metadata.file_type().is_file() => metadata,
            Ok(_) => continue,
            Err(error) if required => {
                return Err(AppError::new(format!("读取计划清理日志信息失败：{error}")));
            }
            Err(_) => continue,
        };
        logs.push((
            metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
            ScheduledCleanupLogInfo {
                filename,
                size_bytes: metadata.len(),
                source: source.clone(),
            },
        ));
    }
    Ok(())
}

fn ensure_scheduled_logs_path_safe(path: &std::path::Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
        };

        for ancestor in path.ancestors() {
            let wide = ancestor
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                let error = std::io::Error::last_os_error();
                if matches!(error.raw_os_error(), Some(code) if code == ERROR_FILE_NOT_FOUND.0 as i32 || code == ERROR_PATH_NOT_FOUND.0 as i32)
                {
                    continue;
                }
                return Err(AppError::new(format!(
                    "检查计划清理日志路径失败：{}：{error}",
                    ancestor.display()
                )));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(AppError::new(format!(
                    "计划清理日志路径包含重解析点：{}",
                    ancestor.display()
                )));
            }
        }
    }
    Ok(())
}

impl ScheduledCleanupTaskProvider for WindowsScheduledCleanupTaskManager {
    fn create(&self, task: &ScheduledCleanupTask) -> Result<(), AppError> {
        WindowsScheduledCleanupTaskManager::create(self, task)
    }

    fn convert_legacy(&self, task: &ScheduledCleanupTask) -> Result<(), AppError> {
        WindowsScheduledCleanupTaskManager::convert_legacy(self, task)
    }

    fn delete(&self, name: &str) -> Result<(), AppError> {
        WindowsScheduledCleanupTaskManager::delete(self, name)
    }

    fn run(&self, name: &str) -> Result<(), AppError> {
        WindowsScheduledCleanupTaskManager::run(self, name)
    }

    fn list(&self) -> Result<Vec<ScheduledCleanupTaskInfo>, AppError> {
        WindowsScheduledCleanupTaskManager::list(self)
    }
}

fn build_cleanup_command(
    executable: &std::path::Path,
    task_name: &str,
    features: &BTreeSet<&'static str>,
    deletion_mode: ScheduledCleanupDeletionMode,
) -> String {
    let mut args = vec![
        executable.to_string_lossy().into_owned(),
        "-Mode".to_owned(),
        "ScheduledCleanup".to_owned(),
        "-Apply".to_owned(),
        "-ConfirmationPhrase".to_owned(),
        RUN_CONFIRMATION.to_owned(),
        "-TaskName".to_owned(),
        task_name.to_owned(),
    ];
    match deletion_mode {
        ScheduledCleanupDeletionMode::RustQuarantine => {}
        ScheduledCleanupDeletionMode::PermanentDelete => args.push("-PermanentDelete".to_owned()),
        ScheduledCleanupDeletionMode::RecycleBin => args.push("-RecycleBin".to_owned()),
    }
    for (feature, argument) in SCHEDULED_CLEANUP_FEATURE_ARGUMENTS {
        if features.contains(feature) {
            args.push(argument.to_owned());
        }
    }
    args.iter()
        .map(|argument| quote_windows_argument(argument))
        .collect::<Vec<_>>()
        .join(" ")
}

fn legacy_c_cleaner_arguments(command: &str, task_name: &str) -> Option<Vec<String>> {
    let arguments = split_legacy_windows_command_line(command)?;
    let executable = arguments.first()?.to_ascii_lowercase();
    let recognized_executable = executable.ends_with("\\c_cleaner_plus.exe")
        || executable.ends_with("/c_cleaner_plus.exe")
        || ((executable.ends_with("\\python.exe")
            || executable.ends_with("\\pythonw.exe")
            || executable == "python.exe"
            || executable == "pythonw.exe")
            && arguments.iter().any(|argument| {
                let path = argument.replace('/', "\\").to_ascii_lowercase();
                path.ends_with("\\scripts\\ccleanerplus\\upstream\\main.py")
                    || path.ends_with("\\ccleanerplus\\upstream\\main.py")
            }));
    let python_entry_point = arguments.get(1).is_some_and(|argument| {
        let path = argument.replace('/', "\\").to_ascii_lowercase();
        path.ends_with("\\scripts\\ccleanerplus\\upstream\\main.py")
            || path.ends_with("\\ccleanerplus\\upstream\\main.py")
    });
    if !recognized_executable
        || !arguments
            .iter()
            .any(|argument| argument == "--scheduled-clean")
        || arguments.iter().any(|argument| {
            [
                "cmd.exe",
                "powershell.exe",
                "pwsh.exe",
                "wscript.exe",
                "cscript.exe",
            ]
            .iter()
            .any(|host| argument.to_ascii_lowercase().ends_with(host))
        })
    {
        return None;
    }
    let task_parameters = arguments
        .windows(2)
        .filter(|pair| pair[0] == "--scheduled-task-name")
        .collect::<Vec<_>>();
    if task_parameters.len() != 1 {
        return None;
    }
    if arguments
        .iter()
        .filter(|argument| argument.as_str() == "--scheduled-recycle")
        .count()
        > 1
    {
        return None;
    }
    let task_parameter = task_parameters[0];
    if !task_parameter[1].eq_ignore_ascii_case(task_name) {
        return None;
    }
    if arguments
        .iter()
        .filter(|argument| argument.as_str() == "--scheduled-clean")
        .count()
        != 1
    {
        return None;
    }
    let mut index = 1usize;
    while index < arguments.len() {
        match arguments[index].as_str() {
            _ if (executable.ends_with("\\python.exe")
                || executable.ends_with("\\pythonw.exe")
                || executable == "python.exe"
                || executable == "pythonw.exe")
                && index == 1
                && python_entry_point =>
            {
                index += 1
            }
            "--scheduled-clean" => index += 1,
            "--scheduled-task-name" if index + 1 < arguments.len() => index += 2,
            "--scheduled-recycle" => index += 1,
            value if value.starts_with("--feature-") => {
                if ![
                    "clean",
                    "empty_dirs",
                    "shortcuts",
                    "registry_cleanup",
                    "uninstall_std",
                ]
                .contains(&value.trim_start_matches("--feature-"))
                {
                    return None;
                }
                index += 1;
            }
            _ => return None,
        }
    }
    Some(arguments)
}

fn is_legacy_c_cleaner_command(command: &str, task_name: &str) -> bool {
    legacy_c_cleaner_arguments(command, task_name).is_some()
}

fn legacy_c_cleaner_features(command: &str, task_name: &str) -> Option<BTreeSet<&'static str>> {
    let arguments = legacy_c_cleaner_arguments(command, task_name)?;
    let mut features = BTreeSet::new();
    for argument in arguments
        .iter()
        .filter_map(|argument| argument.strip_prefix("--feature-"))
    {
        let feature = match argument {
            "clean" => "clean",
            "empty_dirs" => "empty_dirs",
            "shortcuts" => "shortcuts",
            "registry_cleanup" => "registry_cleanup",
            "uninstall_std" => "uninstall_std",
            _ => return None,
        };
        features.insert(feature);
    }
    if features.is_empty() {
        features.insert("clean");
    }
    Some(features)
}

fn legacy_c_cleaner_deletion_mode(
    command: &str,
    task_name: &str,
) -> Option<ScheduledCleanupDeletionMode> {
    let arguments = legacy_c_cleaner_arguments(command, task_name)?;
    Some(
        if arguments
            .iter()
            .any(|argument| argument == "--scheduled-recycle")
        {
            ScheduledCleanupDeletionMode::RecycleBin
        } else {
            ScheduledCleanupDeletionMode::PermanentDelete
        },
    )
}

fn split_legacy_windows_command_line(command: &str) -> Option<Vec<String>> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for character in command.chars() {
        match character {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            character if character.is_whitespace() && !quoted => {
                if started {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            _ => {
                current.push(character);
                started = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if started {
        arguments.push(current);
    }
    (!arguments.is_empty()).then_some(arguments)
}

fn is_current_managed_cleanup_command(
    command: &str,
    executable: &std::path::Path,
    task_name: &str,
) -> bool {
    // Compare against the canonical command builder so a task with appended
    // commands, a different task name, legacy flags, or an unknown feature is
    // never treated as a Rust-managed cleanup task.
    (1..(1usize << SCHEDULED_CLEANUP_FEATURE_ARGUMENTS.len())).any(|mask| {
        let features = SCHEDULED_CLEANUP_FEATURE_ARGUMENTS
            .iter()
            .enumerate()
            .filter_map(|(index, (feature, _))| (mask & (1 << index) != 0).then_some(*feature))
            .collect::<BTreeSet<_>>();
        [
            ScheduledCleanupDeletionMode::RustQuarantine,
            ScheduledCleanupDeletionMode::PermanentDelete,
            ScheduledCleanupDeletionMode::RecycleBin,
        ]
        .into_iter()
        .any(|mode| {
            build_cleanup_command(executable, task_name, &features, mode)
                .eq_ignore_ascii_case(command.trim())
        })
    })
}

pub(super) fn quote_windows_argument(argument: &str) -> String {
    let mut quoted = String::from("\"");
    let mut backslashes = 0usize;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.push_str(&"\\".repeat(backslashes));
                quoted.push(character);
                backslashes = 0;
            }
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

#[cfg(any(windows, test))]
fn parse_csv_records(input: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut closed_quote = false;
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        if in_quotes {
            match character {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => {
                    in_quotes = false;
                    closed_quote = true;
                }
                _ => field.push(character),
            }
        } else {
            match character {
                ',' => {
                    fields.push(std::mem::take(&mut field));
                    closed_quote = false;
                }
                '\r' if chars.peek() == Some(&'\n') => {
                    chars.next();
                    fields.push(std::mem::take(&mut field));
                    if fields.iter().any(|value| !value.is_empty()) {
                        records.push(std::mem::take(&mut fields));
                    } else {
                        fields.clear();
                    }
                    closed_quote = false;
                }
                '\n' => {
                    fields.push(std::mem::take(&mut field));
                    if fields.iter().any(|value| !value.is_empty()) {
                        records.push(std::mem::take(&mut fields));
                    } else {
                        fields.clear();
                    }
                    closed_quote = false;
                }
                '"' if field.is_empty() && !closed_quote => in_quotes = true,
                '"' => return Vec::new(),
                _ if closed_quote => return Vec::new(),
                _ => field.push(character),
            }
        }
    }
    if !in_quotes {
        fields.push(field);
        if fields.iter().any(|value| !value.is_empty()) {
            records.push(fields);
        }
    } else {
        return Vec::new();
    }
    records
}

#[cfg(any(windows, test))]
fn scheduled_task_info_from_csv(fields: &[String]) -> Option<ScheduledCleanupTaskInfo> {
    if fields.len() < 18 {
        return None;
    }
    let name = fields.get(1)?.trim();
    if name.is_empty() {
        return None;
    }
    let value = |index: usize| fields.get(index).map(|value| value.trim().to_owned());
    Some(ScheduledCleanupTaskInfo {
        name: name.to_owned(),
        next_run: value(2).unwrap_or_default(),
        state: value(3).unwrap_or_else(|| "Unknown".to_owned()),
        last_run: value(5).unwrap_or_default(),
        last_result: value(6).unwrap_or_default(),
        schedule: value(17).unwrap_or_default(),
        command: value(7).unwrap_or_default(),
        preset: None,
    })
}

fn validate_managed_task_name(name: &str) -> Result<String, AppError> {
    normalize_scheduled_cleanup_task_name(name)
}

fn cli_executable_path() -> Result<PathBuf, AppError> {
    let current = std::env::current_exe()
        .map_err(|error| AppError::new(format!("无法确定 Rust 程序路径：{error}")))?;
    let parent = current
        .parent()
        .ok_or_else(|| AppError::new("Rust 程序路径缺少父目录。"))?;
    let cli = parent.join("antidefender-cli.exe");
    if cli.is_file() {
        Ok(cli)
    } else if current
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("antidefender-cli.exe"))
    {
        Ok(current)
    } else {
        Err(AppError::new(format!(
            "未找到同目录的 Rust CLI：{}。",
            cli.display()
        )))
    }
}

#[cfg(windows)]
fn ensure_administrator() -> Result<(), AppError> {
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        Ok(())
    } else {
        Err(AppError::new(
            "创建或删除 C Cleaner Plus 计划任务需要以管理员身份运行。",
        ))
    }
}

#[cfg(not(windows))]
fn ensure_administrator() -> Result<(), AppError> {
    Err(AppError::new("C Cleaner Plus 计划任务仅支持 Windows。"))
}

#[cfg(windows)]
pub(crate) fn schtasks_path() -> Result<PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(AppError::new("无法通过 Windows API 获取系统目录。"));
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length])).join("schtasks.exe"))
}

#[cfg(not(windows))]
fn schtasks_path() -> Result<PathBuf, AppError> {
    Err(AppError::new("C Cleaner Plus 计划任务仅支持 Windows。"))
}

fn run_scheduler_command(mut command: Command, executable: &Path) -> Result<(), AppError> {
    let output = crate::run_hidden_output(&mut command, executable)
        .map_err(|error| AppError::new(format!("无法启动 Windows 计划任务工具：{error}")))?;
    if output.status.success() {
        return Ok(());
    }
    Err(scheduler_error(
        output.status.code(),
        &decode_scheduler_output(&output.stdout),
        &decode_scheduler_output(&output.stderr),
    ))
}

fn scheduler_error(code: Option<i32>, stdout: &str, stderr: &str) -> AppError {
    AppError::new(format!(
        "Windows 计划任务操作失败（退出码 {code:?}）：{} {}",
        stdout.trim(),
        stderr.trim()
    ))
    .with_process_exit_code(code.unwrap_or(-1))
}

pub(super) fn decode_scheduler_output(bytes: &[u8]) -> String {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
        if !bytes.is_empty() {
            let length =
                unsafe { MultiByteToWideChar(1, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None) };
            if length > 0 {
                let mut wide = vec![0u16; length as usize];
                let written = unsafe {
                    MultiByteToWideChar(1, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide))
                };
                if written == length {
                    if let Ok(text) = String::from_utf16(&wide) {
                        return text;
                    }
                }
            }
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        build_cleanup_command, is_current_managed_cleanup_command, is_legacy_c_cleaner_command,
        is_scheduled_cleanup_log_filename, legacy_c_cleaner_deletion_mode,
        legacy_c_cleaner_features, parse_csv_records, quote_windows_argument,
        scheduled_task_info_from_csv,
    };
    use app_core::scheduled_cleanup_task::{
        ScheduledCleanupDeletionMode, ScheduledCleanupSchedule, ScheduledCleanupWeekday,
    };
    use std::collections::BTreeSet;
    use std::path::Path;

    #[test]
    fn scheduled_log_reader_accepts_only_bare_generated_log_names() {
        assert!(is_scheduled_cleanup_log_filename(
            "scheduled_clean_20261022_120000_1234.log"
        ));
        assert!(!is_scheduled_cleanup_log_filename("other.log"));
        assert!(!is_scheduled_cleanup_log_filename("scheduled_clean_x.txt"));
        assert!(!is_scheduled_cleanup_log_filename(
            "..\\scheduled_clean_x.log"
        ));
        assert!(!is_scheduled_cleanup_log_filename(
            "scheduled_clean_x.log\n"
        ));
    }

    #[test]
    fn cleanup_command_quotes_executable_and_names_and_carries_confirmations() {
        let command = build_cleanup_command(
            Path::new(r"C:\Program Files\AntiDefender\antidefender-cli.exe"),
            "C盘强力清理工具 - 每夜任务",
            &["clean", "shortcuts"].into_iter().collect::<BTreeSet<_>>(),
            ScheduledCleanupDeletionMode::PermanentDelete,
        );
        assert!(command.starts_with("\"C:\\Program Files\\AntiDefender\\antidefender-cli.exe\""));
        assert!(command.contains("\"-ConfirmationPhrase\" \"SCHEDULED-CLEANUP\""));
        assert!(command.contains("\"-TaskName\" \"C盘强力清理工具 - 每夜任务\""));
        assert!(command.contains("\"-FeatureClean\""));
        assert!(command.contains("\"-FeatureShortcuts\""));
        assert!(!command.contains("-FeatureEmptyDirs"));
        let uninstall_command = build_cleanup_command(
            Path::new(r"C:\AntiDefender\antidefender-cli.exe"),
            "nightly",
            &BTreeSet::from(["uninstall_std"]),
            ScheduledCleanupDeletionMode::RecycleBin,
        );
        assert!(uninstall_command.contains("\"-FeatureUninstallStd\""));
        assert!(uninstall_command.contains("\"-RecycleBin\""));
    }

    #[test]
    fn csv_parser_handles_quoted_names_commas_and_escaped_quotes() {
        assert_eq!(
            parse_csv_records("\"host\",\"\\C Cleaner, nightly\",Ready"),
            vec![vec!["host", "\\C Cleaner, nightly", "Ready"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>(),]
        );
        assert_eq!(
            parse_csv_records("\"Task \"\"quoted\"\" name\",Ready"),
            vec![vec!["Task \"quoted\" name", "Ready"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()]
        );
        assert!(parse_csv_records("malformed \"value").is_empty());
        assert_eq!(
            parse_csv_records("\"first\",\"multi\nline\"\r\n\"second\",value"),
            vec![
                vec!["first", "multi\nline"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
                vec!["second", "value"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ]
        );
    }

    #[test]
    fn parses_verbose_task_status_and_run_fields_from_csv() {
        let mut fields = vec![String::new(); 28];
        fields[1] = "\\C盘强力清理工具 - night,ly".to_owned();
        fields[2] = "2026/10/23 03:00:00".to_owned();
        fields[3] = "Ready".to_owned();
        fields[5] = "Never".to_owned();
        fields[6] = "267011".to_owned();
        fields[7] = "\"C:\\Program Files\\AntiDefender\\antidefender-cli.exe\"".to_owned();
        fields[17] = "At 3:00 AM every day".to_owned();
        let task = scheduled_task_info_from_csv(&fields).unwrap();
        assert_eq!(task.name, "\\C盘强力清理工具 - night,ly");
        assert_eq!(task.state, "Ready");
        assert_eq!(task.next_run, "2026/10/23 03:00:00");
        assert_eq!(task.last_run_text(), "尚未运行");
        assert_eq!(task.schedule, "At 3:00 AM every day");
        assert_eq!(
            task.command,
            "\"C:\\Program Files\\AntiDefender\\antidefender-cli.exe\""
        );
    }

    #[test]
    fn only_accepts_exact_current_rust_cleanup_commands_for_manual_run_and_replace() {
        let executable = Path::new("C:\\Program Files\\AntiDefender\\antidefender-cli.exe");
        let task_name = "C盘强力清理工具 - nightly";
        let command = build_cleanup_command(
            executable,
            task_name,
            &BTreeSet::from(["clean", "shortcuts"]),
            ScheduledCleanupDeletionMode::PermanentDelete,
        );
        assert!(is_current_managed_cleanup_command(
            &command, executable, task_name
        ));
        assert!(is_current_managed_cleanup_command(
            &command.to_ascii_lowercase(),
            executable,
            task_name
        ));
        assert!(!is_current_managed_cleanup_command(
            &format!("{command} \"-Mode\" \"UpdateDefinitions\""),
            executable,
            task_name
        ));
        assert!(!is_current_managed_cleanup_command(
            &command,
            executable,
            "C盘强力清理工具 - another"
        ));
        assert!(!is_current_managed_cleanup_command(
            "powershell.exe -File legacy-cleanup.ps1",
            executable,
            task_name
        ));
        let prior_rust_command = build_cleanup_command(
            executable,
            task_name,
            &BTreeSet::from(["clean", "shortcuts"]),
            ScheduledCleanupDeletionMode::RustQuarantine,
        );
        assert!(is_current_managed_cleanup_command(
            &prior_rust_command,
            executable,
            task_name
        ));
    }

    #[test]
    fn legacy_conversion_accepts_known_features_and_preserves_recycle_mode() {
        let task_name = "C盘强力清理工具 - nightly";
        let legacy = format!(
            r#""C:\Program Files\C Cleaner Plus\c_cleaner_plus.exe" --scheduled-clean --scheduled-task-name "{task_name}" --feature-clean --feature-uninstall_std"#
        );
        assert!(is_legacy_c_cleaner_command(&legacy, task_name));
        assert_eq!(
            legacy_c_cleaner_features(&legacy, task_name).unwrap(),
            BTreeSet::from(["clean", "uninstall_std"])
        );
        let recycle = legacy.replace("--scheduled-clean", "--scheduled-clean --scheduled-recycle");
        assert!(is_legacy_c_cleaner_command(&recycle, task_name));
        assert_eq!(
            legacy_c_cleaner_deletion_mode(&legacy, task_name),
            Some(ScheduledCleanupDeletionMode::PermanentDelete)
        );
        assert_eq!(
            legacy_c_cleaner_deletion_mode(&recycle, task_name),
            Some(ScheduledCleanupDeletionMode::RecycleBin)
        );
        assert!(!is_legacy_c_cleaner_command(
            &legacy.replace("--feature-clean", "--unknown-write"),
            task_name
        ));
        assert!(!is_legacy_c_cleaner_command(
            &legacy.replace("c_cleaner_plus.exe", "other.exe"),
            task_name
        ));
        assert!(!is_legacy_c_cleaner_command(&legacy, "different task"));
        let python_legacy = format!(
            r#""C:\Python\pythonw.exe" "D:\Workspace\scripts\cCleanerPlus\upstream\main.py" --scheduled-clean --scheduled-task-name "{task_name}" --feature-empty_dirs"#
        );
        assert_eq!(
            legacy_c_cleaner_features(&python_legacy, task_name).unwrap(),
            BTreeSet::from(["empty_dirs"])
        );
    }

    #[test]
    fn validates_weekday_schedule_arguments_before_os_mutation() {
        assert!(ScheduledCleanupSchedule::Weekly {
            interval: 1,
            weekday: ScheduledCleanupWeekday::Monday,
            time: "08:00".to_owned()
        }
        .schtasks_arguments()
        .is_ok());
        assert_eq!(
            quote_windows_argument("C:\\folder with space\\"),
            r#""C:\folder with space\\""#
        );
    }
}
