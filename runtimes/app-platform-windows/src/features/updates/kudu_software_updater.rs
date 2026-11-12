use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::kudu_software_updater::{
    package_manager_for_source, parse_chocolatey_list_output, parse_chocolatey_outdated_output,
    parse_npm_installed_output, parse_npm_outdated_output, parse_scoop_export_output,
    parse_scoop_status_output, parse_winget_list_output, parse_winget_upgrade_output,
    validate_software_update_id, KuduSoftwareUpdaterProvider, SoftwarePackageManager,
    SoftwareUpdateCheckResult, SoftwareUpdateFailure, SoftwareUpdateProgress,
    SoftwareUpdateProgressPhase, SoftwareUpdateProgressStatus, SoftwareUpdateRequestItem,
    SoftwareUpdateRunResult, UpToDateSoftware, UpdatableSoftware, WINDOWS_SOFTWARE_MANAGERS,
};
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const PROBE_TIMEOUT: Duration = Duration::from_secs(15);
const WINGET_SCAN_TIMEOUT: Duration = Duration::from_secs(180);
const STANDARD_SCAN_TIMEOUT: Duration = Duration::from_secs(60);
const SCOOP_SCAN_TIMEOUT: Duration = Duration::from_secs(120);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_MANAGER_OUTPUT: usize = 10 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduSoftwareCommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl KuduSoftwareCommandOutput {
    fn succeeded(&self) -> bool {
        !self.timed_out && !self.cancelled && self.exit_code == Some(0)
    }

    fn combined_output(&self) -> String {
        if self.stderr.trim().is_empty() {
            self.stdout.clone()
        } else if self.stdout.trim().is_empty() {
            self.stderr.clone()
        } else {
            format!("{}\n{}", self.stdout, self.stderr)
        }
    }
}

pub trait KuduSoftwareUpdaterCommandRunner: Send + Sync {
    fn run(
        &self,
        manager: SoftwarePackageManager,
        arguments: &[String],
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<KuduSoftwareCommandOutput, AppError>;
}

#[derive(Clone)]
pub struct WindowsKuduSoftwareUpdater {
    runner: Arc<dyn KuduSoftwareUpdaterCommandRunner>,
}

impl Default for WindowsKuduSoftwareUpdater {
    fn default() -> Self {
        Self::new(Arc::new(WindowsSoftwareUpdaterCommandRunner))
    }
}

impl WindowsKuduSoftwareUpdater {
    pub fn new(runner: Arc<dyn KuduSoftwareUpdaterCommandRunner>) -> Self {
        Self { runner }
    }

    pub fn install_package(
        &self,
        item: &SoftwareUpdateRequestItem,
        cancellation: &CancellationToken,
    ) -> Result<(), AppError> {
        self.run_package_action(item, true, cancellation)
    }

    pub fn uninstall_package(
        &self,
        item: &SoftwareUpdateRequestItem,
        cancellation: &CancellationToken,
    ) -> Result<(), AppError> {
        self.run_package_action(item, false, cancellation)
    }

    fn run_package_action(
        &self,
        item: &SoftwareUpdateRequestItem,
        install: bool,
        cancellation: &CancellationToken,
    ) -> Result<(), AppError> {
        let manager = match item.source.as_str() {
            "winget" | "msstore" => SoftwarePackageManager::WinGet,
            "choco" => SoftwarePackageManager::Chocolatey,
            "scoop" => SoftwarePackageManager::Scoop,
            "npm" => SoftwarePackageManager::Npm,
            _ => return Err(AppError::new("不支持的 Windows 软件包来源。")),
        };
        if !validate_software_update_id(&item.id, &item.source) {
            return Err(AppError::new("软件包 ID 无效。"));
        }
        check_cancelled(cancellation)?;
        let mut arguments = match (manager, install) {
            (SoftwarePackageManager::WinGet, true) => vec![
                "install".to_owned(),
                "--id".to_owned(),
                item.id.clone(),
                "--exact".to_owned(),
                "--accept-source-agreements".to_owned(),
                "--accept-package-agreements".to_owned(),
                "--disable-interactivity".to_owned(),
            ],
            (SoftwarePackageManager::WinGet, false) => vec![
                "uninstall".to_owned(),
                "--id".to_owned(),
                item.id.clone(),
                "--exact".to_owned(),
                "--accept-source-agreements".to_owned(),
                "--disable-interactivity".to_owned(),
            ],
            (SoftwarePackageManager::Chocolatey, true) => vec![
                "install".to_owned(),
                item.id.clone(),
                "-y".to_owned(),
                "--no-progress".to_owned(),
            ],
            (SoftwarePackageManager::Chocolatey, false) => vec![
                "uninstall".to_owned(),
                item.id.clone(),
                "-y".to_owned(),
                "--no-progress".to_owned(),
            ],
            (SoftwarePackageManager::Scoop, true) => {
                vec!["install".to_owned(), item.id.clone()]
            }
            (SoftwarePackageManager::Scoop, false) => {
                vec!["uninstall".to_owned(), item.id.clone()]
            }
            (SoftwarePackageManager::Npm, true) => {
                vec!["install".to_owned(), "--global".to_owned(), item.id.clone()]
            }
            (SoftwarePackageManager::Npm, false) => vec![
                "uninstall".to_owned(),
                "--global".to_owned(),
                item.id.clone(),
            ],
            _ => return Err(AppError::new("该包管理器不支持此软件包操作。")),
        };
        if manager == SoftwarePackageManager::WinGet {
            let source = if item.source == "msstore" {
                "msstore"
            } else {
                "winget"
            };
            arguments.extend(["--source".to_owned(), source.to_owned()]);
        }
        let output = self
            .runner
            .run(manager, &arguments, UPDATE_TIMEOUT, cancellation)?;
        if output.cancelled || cancellation.is_cancelled() {
            return Err(AppError::new("软件包操作已取消。").at_stage("执行软件包操作"));
        }
        if output.timed_out {
            return Err(
                AppError::new(format!("{} 软件包操作超时。", manager.label()))
                    .at_stage("执行软件包操作"),
            );
        }
        if !output.succeeded() {
            let detail = last_output_line(&output);
            return Err(AppError::new(if detail.is_empty() {
                format!(
                    "{} 软件包操作失败（退出码 {:?}）。",
                    manager.label(),
                    output.exit_code
                )
            } else {
                truncate(&detail)
            })
            .at_stage("执行软件包操作"));
        }
        Ok(())
    }

    fn scan_manager(
        &self,
        manager: SoftwarePackageManager,
        cancellation: &CancellationToken,
    ) -> ManagerScan {
        let unavailable = |error: Option<String>| ManagerScan {
            manager,
            available: false,
            apps: Vec::new(),
            up_to_date: Vec::new(),
            error,
        };
        let probe = self.runner.run(
            manager,
            &["--version".to_owned()],
            PROBE_TIMEOUT,
            cancellation,
        );
        match probe {
            Err(error) if error.stage.as_deref() == Some("查找包管理器") => {
                return unavailable(None);
            }
            Err(error) => return unavailable(Some(truncate(&error.to_string()))),
            Ok(output) if output.cancelled || cancellation.is_cancelled() => {
                return unavailable(Some("检查已取消。".to_owned()));
            }
            Ok(output) if !output.succeeded() && output.stdout.trim().is_empty() => {
                return unavailable(Some("包管理器版本检查失败。".to_owned()));
            }
            Ok(_) => {}
        }

        match self.scan_available_manager(manager, cancellation) {
            Ok((apps, up_to_date)) => ManagerScan {
                manager,
                available: true,
                apps,
                up_to_date,
                error: None,
            },
            Err(_) if cancellation.is_cancelled() => unavailable(Some("检查已取消。".to_owned())),
            Err(error) => ManagerScan {
                manager,
                available: true,
                apps: Vec::new(),
                up_to_date: Vec::new(),
                error: Some(truncate(&error.to_string())),
            },
        }
    }

    fn scan_available_manager(
        &self,
        manager: SoftwarePackageManager,
        cancellation: &CancellationToken,
    ) -> Result<(Vec<UpdatableSoftware>, Vec<UpToDateSoftware>), AppError> {
        match manager {
            SoftwarePackageManager::WinGet => {
                let result = self.run(
                    manager,
                    &[
                        "upgrade",
                        "--accept-source-agreements",
                        "--disable-interactivity",
                    ],
                    WINGET_SCAN_TIMEOUT,
                    cancellation,
                )?;
                let apps = parse_winget_upgrade_output(&result.stdout);
                if let Some(error) = scan_process_error(manager, &result, apps.is_empty()) {
                    return Err(error);
                }
                let up_to_date = self
                    .run(
                        manager,
                        &[
                            "list",
                            "--source",
                            "winget",
                            "--accept-source-agreements",
                            "--disable-interactivity",
                        ],
                        WINGET_SCAN_TIMEOUT,
                        cancellation,
                    )
                    .ok()
                    .map(|list| parse_winget_list_output(&list.stdout))
                    .unwrap_or_default();
                let up_to_date = without_outdated(up_to_date, &apps);
                Ok((apps, up_to_date))
            }
            SoftwarePackageManager::Chocolatey => {
                let result = self.run(
                    manager,
                    &["outdated", "--limit-output"],
                    STANDARD_SCAN_TIMEOUT,
                    cancellation,
                )?;
                let apps = parse_chocolatey_outdated_output(&result.stdout);
                if let Some(error) = scan_process_error(manager, &result, apps.is_empty()) {
                    return Err(error);
                }
                let up_to_date = self
                    .run(
                        manager,
                        &["list", "--limit-output"],
                        STANDARD_SCAN_TIMEOUT,
                        cancellation,
                    )
                    .ok()
                    .map(|list| parse_chocolatey_list_output(&list.stdout))
                    .unwrap_or_default();
                Ok((apps.clone(), without_outdated(up_to_date, &apps)))
            }
            SoftwarePackageManager::Scoop => {
                // Upstream refreshes Scoop and bucket manifests before status; this may use the network
                // but does not upgrade installed apps.
                let _ = self.run(manager, &["update"], SCOOP_SCAN_TIMEOUT, cancellation);
                check_cancelled(cancellation)?;
                let status = self.run(manager, &["status"], SCOOP_SCAN_TIMEOUT, cancellation)?;
                let apps = parse_scoop_status_output(&status.stdout);
                if let Some(error) = scan_process_error(manager, &status, apps.is_empty()) {
                    return Err(error);
                }
                let up_to_date = self
                    .run(manager, &["export"], STANDARD_SCAN_TIMEOUT, cancellation)
                    .ok()
                    .map(|export| parse_scoop_export_output(&export.stdout))
                    .unwrap_or_default();
                Ok((apps.clone(), without_outdated(up_to_date, &apps)))
            }
            SoftwarePackageManager::Npm => {
                let outdated = self.run(
                    manager,
                    &["outdated", "-g", "--json"],
                    Duration::from_secs(90),
                    cancellation,
                )?;
                let apps = parse_npm_outdated_output(&outdated.stdout);
                if let Some(error) = scan_process_error(manager, &outdated, apps.is_empty()) {
                    return Err(error);
                }
                let installed = self
                    .run(
                        manager,
                        &["ls", "-g", "--depth=0", "--json"],
                        STANDARD_SCAN_TIMEOUT,
                        cancellation,
                    )
                    .ok()
                    .map(|result| parse_npm_installed_output(&result.stdout))
                    .unwrap_or_default();
                Ok((apps.clone(), without_outdated(installed, &apps)))
            }
            _ => {
                Err(AppError::new("当前 Windows 更新器不支持该包管理器。").at_stage("扫描软件更新"))
            }
        }
    }

    fn run(
        &self,
        manager: SoftwarePackageManager,
        arguments: &[&str],
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<KuduSoftwareCommandOutput, AppError> {
        self.runner.run(
            manager,
            &arguments
                .iter()
                .map(|argument| (*argument).to_owned())
                .collect::<Vec<_>>(),
            timeout,
            cancellation,
        )
    }

    fn update_one(
        &self,
        item: &SoftwareUpdateRequestItem,
        cancellation: &CancellationToken,
    ) -> Result<Result<(), (String, Vec<String>)>, AppError> {
        let manager = package_manager_for_source(&item.source);
        if !manager.is_windows_manager() || !validate_software_update_id(&item.id, &item.source) {
            return Ok(Err((
                "软件包标识无效或包管理器不受支持。".to_owned(),
                Vec::new(),
            )));
        }
        let mut result = match self.run_update_attempt(manager, &item.id, false, cancellation) {
            Ok(result) => result,
            Err(error) if cancellation.is_cancelled() => return Err(error),
            Err(error) => {
                return Ok(Err((
                    truncate(&error.to_string()),
                    suggested_commands(manager, &item.id, None),
                )));
            }
        };
        if !update_succeeded(manager, &result)
            && matches!(
                manager,
                SoftwarePackageManager::WinGet | SoftwarePackageManager::Chocolatey
            )
        {
            result = match self.run_update_attempt(manager, &item.id, true, cancellation) {
                Ok(result) => result,
                Err(error) if cancellation.is_cancelled() => return Err(error),
                Err(error) => {
                    return Ok(Err((
                        truncate(&error.to_string()),
                        suggested_commands(manager, &item.id, result.exit_code),
                    )));
                }
            };
        }
        if update_succeeded(manager, &result) {
            return Ok(Ok(()));
        }
        let reason = update_failure_reason(manager, &result);
        let commands = suggested_commands(manager, &item.id, result.exit_code);
        Ok(Err((reason, commands)))
    }

    fn run_update_attempt(
        &self,
        manager: SoftwarePackageManager,
        id: &str,
        force: bool,
        cancellation: &CancellationToken,
    ) -> Result<KuduSoftwareCommandOutput, AppError> {
        let args = match manager {
            SoftwarePackageManager::WinGet => {
                let mut args = vec![
                    "upgrade".to_owned(),
                    "--id".to_owned(),
                    id.to_owned(),
                    "--exact".to_owned(),
                    "--accept-source-agreements".to_owned(),
                    "--accept-package-agreements".to_owned(),
                    "--disable-interactivity".to_owned(),
                    "--silent".to_owned(),
                    "--include-unknown".to_owned(),
                ];
                if force {
                    args.push("--force".to_owned());
                }
                args
            }
            SoftwarePackageManager::Chocolatey => {
                let mut args = vec!["upgrade".to_owned(), id.to_owned(), "-y".to_owned()];
                if force {
                    args.push("--force".to_owned());
                }
                args
            }
            SoftwarePackageManager::Scoop => vec!["update".to_owned(), id.to_owned()],
            SoftwarePackageManager::Npm => {
                vec![
                    "install".to_owned(),
                    "-g".to_owned(),
                    format!("{id}@latest"),
                ]
            }
            _ => return Err(AppError::new("该包管理器不支持 Windows 更新。")),
        };
        self.runner
            .run(manager, &args, UPDATE_TIMEOUT, cancellation)
    }
}

impl KuduSoftwareUpdaterProvider for WindowsKuduSoftwareUpdater {
    fn check_for_updates(
        &self,
        managers: &[SoftwarePackageManager],
        cancellation: &CancellationToken,
    ) -> Result<SoftwareUpdateCheckResult, AppError> {
        check_cancelled(cancellation)?;
        let selected = WINDOWS_SOFTWARE_MANAGERS
            .into_iter()
            .filter(|manager| managers.contains(manager))
            .collect::<Vec<_>>();
        let scans = selected
            .into_iter()
            .map(|manager| self.scan_manager(manager, cancellation))
            .collect::<Vec<_>>();
        if cancellation.is_cancelled() {
            return Err(AppError::new("软件更新检查已取消。").at_stage("扫描软件更新"));
        }
        Ok(SoftwareUpdateCheckResult::from_managers(
            scans.into_iter().map(|scan| {
                (
                    scan.manager,
                    scan.available,
                    scan.apps,
                    scan.up_to_date,
                    scan.error,
                )
            }),
        ))
    }

    fn update_selected(
        &self,
        items: &[SoftwareUpdateRequestItem],
        cancellation: &CancellationToken,
        on_progress: &mut dyn FnMut(SoftwareUpdateProgress),
    ) -> Result<SoftwareUpdateRunResult, AppError> {
        if items.is_empty() {
            return Ok(SoftwareUpdateRunResult::default());
        }
        let total = items.len();
        let mut ordered = Vec::with_capacity(total);
        for manager in WINDOWS_SOFTWARE_MANAGERS {
            ordered.extend(
                items
                    .iter()
                    .filter(|item| package_manager_for_source(&item.source) == manager)
                    .cloned(),
            );
        }
        let mut outcome = SoftwareUpdateRunResult::default();
        for (index, item) in ordered.iter().enumerate() {
            check_cancelled(cancellation)?;
            let current = index + 1;
            on_progress(SoftwareUpdateProgress {
                phase: SoftwareUpdateProgressPhase::Updating,
                current,
                total,
                current_app: item.id.clone(),
                percent: percent(current - 1, total),
                status: SoftwareUpdateProgressStatus::InProgress,
            });
            let status = match self.update_one(item, cancellation)? {
                Ok(()) => {
                    outcome.succeeded += 1;
                    SoftwareUpdateProgressStatus::Done
                }
                Err((reason, suggested_commands)) => {
                    outcome.failed += 1;
                    outcome.errors.push(SoftwareUpdateFailure {
                        app_id: item.id.clone(),
                        name: item.id.clone(),
                        reason,
                        source: Some(item.source.clone()),
                        suggested_commands,
                    });
                    SoftwareUpdateProgressStatus::Failed
                }
            };
            on_progress(SoftwareUpdateProgress {
                phase: SoftwareUpdateProgressPhase::Updating,
                current,
                total,
                current_app: item.id.clone(),
                percent: percent(current, total),
                status,
            });
        }
        Ok(outcome)
    }
}

struct ManagerScan {
    manager: SoftwarePackageManager,
    available: bool,
    apps: Vec<UpdatableSoftware>,
    up_to_date: Vec<UpToDateSoftware>,
    error: Option<String>,
}

pub struct WindowsSoftwareUpdaterCommandRunner;

impl KuduSoftwareUpdaterCommandRunner for WindowsSoftwareUpdaterCommandRunner {
    fn run(
        &self,
        manager: SoftwarePackageManager,
        arguments: &[String],
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<KuduSoftwareCommandOutput, AppError> {
        check_cancelled(cancellation)?;
        let executable = find_manager_executable(manager).ok_or_else(|| {
            AppError::new(format!("未找到 {} 命令。", manager.label())).at_stage("查找包管理器")
        })?;
        let is_shim = executable
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|extension| {
                extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
            });
        if is_shim
            && arguments
                .iter()
                .any(|argument| !is_safe_cmd_argument(argument))
        {
            return Err(AppError::new("包管理器参数包含不安全字符。").at_stage("验证包管理器参数"));
        }
        let mut command = if is_shim {
            let command_shell = std::env::var_os("COMSPEC")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("cmd.exe"));
            let command_line = build_shim_command_line(&executable, arguments);
            let mut command = Command::new(command_shell);
            command.args(["/D", "/S", "/C"]).arg(command_line);
            command
        } else {
            let mut command = Command::new(&executable);
            command.args(arguments);
            command
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let executable_path = PathBuf::from(command.get_program());
        let log_started_at = SystemTime::now();
        let log_started = Instant::now();
        let mut child = command.spawn().map_err(|error| {
            let message = format!("启动 {} 失败：{error}", manager.label());
            let _ = crate::append_system_process_log(crate::SystemProcessLogCapture {
                executable: &executable_path,
                started_at: log_started_at,
                exit_code: None,
                elapsed: log_started.elapsed(),
                timed_out: false,
                cancelled: false,
                stdout: "",
                stderr: &message,
                stdout_truncated: false,
                stderr_truncated: false,
            });
            AppError::new(message).at_stage("启动包管理器")
        })?;
        wait_for_child(
            &mut child,
            timeout,
            cancellation,
            &executable_path,
            log_started_at,
            log_started,
        )
    }
}

fn find_manager_executable(manager: SoftwarePackageManager) -> Option<PathBuf> {
    let names: &[&str] = match manager {
        SoftwarePackageManager::WinGet => &["winget.exe"],
        SoftwarePackageManager::Chocolatey => &["choco.exe", "choco.cmd"],
        SoftwarePackageManager::Scoop => &["scoop.cmd", "scoop.exe", "scoop.bat"],
        SoftwarePackageManager::Npm => &["npm.cmd", "npm.exe", "npm.bat"],
        _ => return None,
    };
    if let Some(path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&path) {
            for name in names {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    match manager {
        SoftwarePackageManager::WinGet => find_winget_windows_apps(),
        SoftwarePackageManager::Chocolatey => std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .map(|path| path.join("chocolatey/bin/choco.exe"))
            .filter(|path| path.is_file()),
        SoftwarePackageManager::Scoop => std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|path| path.join("scoop/shims/scoop.cmd"))
            .filter(|path| path.is_file()),
        SoftwarePackageManager::Npm => std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("npm/npm.cmd"))
            .filter(|path| path.is_file()),
        _ => None,
    }
}

fn find_winget_windows_apps() -> Option<PathBuf> {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local_app_data).join("Microsoft/WindowsApps/winget.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let root = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)?
        .join("WindowsApps");
    fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("winget.exe"))
        .filter(|candidate| candidate.is_file())
        .max_by_key(|candidate| {
            fs::metadata(candidate)
                .and_then(|metadata| metadata.modified())
                .unwrap_or(std::time::UNIX_EPOCH)
        })
}

fn build_shim_command_line(executable: &Path, arguments: &[String]) -> String {
    // Package IDs are validated against manager-specific allowlists before updates;
    // scan arguments are fixed constants. Quoting the shim path keeps spaces intact.
    let mut command = format!("\"{}\"", executable.to_string_lossy());
    for argument in arguments {
        command.push(' ');
        command.push_str(argument);
    }
    command
}

fn is_safe_cmd_argument(argument: &str) -> bool {
    !argument.is_empty()
        && argument.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(character, '-' | '.' | '_' | '@' | '/' | '+' | '=' | ':')
        })
}

fn wait_for_child(
    child: &mut Child,
    timeout: Duration,
    cancellation: &CancellationToken,
    executable: &Path,
    log_started_at: SystemTime,
    log_started: Instant,
) -> Result<KuduSoftwareCommandOutput, AppError> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::new("未能读取包管理器标准输出。"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::new("未能读取包管理器错误输出。"))?;
    let stdout_reader = thread::spawn(move || read_capped(stdout));
    let stderr_reader = thread::spawn(move || read_capped(stderr));
    let started = Instant::now();
    let (timed_out, cancelled, status) = loop {
        if cancellation.is_cancelled() {
            let _ = child.kill();
            break (false, true, child.wait());
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            break (true, false, child.wait());
        }
        match child.try_wait() {
            Ok(Some(status)) => break (false, false, Ok(status)),
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(AppError::new(format!("读取包管理器进程状态失败：{error}"))
                    .at_stage("等待包管理器"));
            }
        }
        thread::sleep(Duration::from_millis(40));
    };
    let status = status.map_err(|error| AppError::new(format!("等待包管理器退出失败：{error}")))?;
    let stdout = join_capped_output(stdout_reader)?;
    let stderr = join_capped_output(stderr_reader)?;
    let output = KuduSoftwareCommandOutput {
        exit_code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        timed_out,
        cancelled,
    };
    let _ = crate::append_system_process_log(crate::SystemProcessLogCapture {
        executable,
        started_at: log_started_at,
        exit_code: output.exit_code,
        elapsed: log_started.elapsed(),
        timed_out: output.timed_out,
        cancelled: output.cancelled,
        stdout: &output.stdout,
        stderr: &output.stderr,
        stdout_truncated: false,
        stderr_truncated: false,
    });
    Ok(output)
}

fn read_capped(mut reader: impl Read) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let remaining = MAX_MANAGER_OUTPUT.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..read.min(remaining)]);
    }
    Ok(output)
}

fn join_capped_output(
    reader: thread::JoinHandle<std::io::Result<Vec<u8>>>,
) -> Result<Vec<u8>, AppError> {
    reader
        .join()
        .map_err(|_| AppError::new("包管理器输出线程异常退出。"))?
        .map_err(|error| AppError::new(format!("读取包管理器输出失败：{error}")))
}

fn scan_process_error(
    manager: SoftwarePackageManager,
    result: &KuduSoftwareCommandOutput,
    no_rows: bool,
) -> Option<AppError> {
    if result.cancelled {
        return Some(AppError::new("扫描已取消。"));
    }
    if result.timed_out {
        return Some(AppError::new(format!("{} 扫描超时。", manager.label())));
    }
    if !result.succeeded() && no_rows && !known_no_updates(manager, result.exit_code) {
        let detail = last_output_line(result);
        return Some(AppError::new(if detail.is_empty() {
            format!(
                "{} 扫描失败（退出码 {:?}）。",
                manager.label(),
                result.exit_code
            )
        } else {
            truncate(&detail)
        }));
    }
    None
}

fn known_no_updates(manager: SoftwarePackageManager, exit_code: Option<i32>) -> bool {
    match (manager, exit_code) {
        (SoftwarePackageManager::WinGet, Some(code)) => {
            matches!(code as u32, 0x8a15_0014 | 0x8a15_002b)
        }
        (SoftwarePackageManager::Chocolatey, Some(2)) => true,
        (SoftwarePackageManager::Npm, Some(1)) => true,
        _ => false,
    }
}

fn update_succeeded(manager: SoftwarePackageManager, result: &KuduSoftwareCommandOutput) -> bool {
    if result.timed_out || result.cancelled {
        return false;
    }
    if manager == SoftwarePackageManager::WinGet
        && result
            .exit_code
            .is_some_and(|code| matches!(code as u32, 0 | 0x8a15_0109 | 0x8a15_010b | 0x8a15_002b))
    {
        return true;
    }
    let output = result.combined_output().to_lowercase();
    match manager {
        SoftwarePackageManager::WinGet => {
            [
                "successfully installed",
                "successfully upgraded",
                "installer succeeded",
                "no available upgrade",
            ]
            .iter()
            .any(|pattern| output.contains(pattern))
                && ![
                    "installer failed",
                    "no package found",
                    "no applicable update",
                    "another version of this application",
                    "installer aborted",
                    "install technology is different",
                ]
                .iter()
                .any(|pattern| output.contains(pattern))
        }
        SoftwarePackageManager::Chocolatey => {
            ["was successful", "has been successfully", "upgraded 1/"]
                .iter()
                .any(|pattern| output.contains(pattern))
                && ![
                    "was not successful",
                    "not installed",
                    "cannot find path",
                    "unable to find",
                ]
                .iter()
                .any(|pattern| output.contains(pattern))
        }
        SoftwarePackageManager::Scoop => {
            if [
                "was updated",
                "was installed",
                "is already installed",
                "latest version",
            ]
            .iter()
            .any(|pattern| output.contains(pattern))
            {
                true
            } else {
                result.succeeded()
                    && !["error", "failed", "couldn't", "could not"]
                        .iter()
                        .any(|pattern| output.contains(pattern))
            }
        }
        _ => result.succeeded(),
    }
}

fn update_failure_reason(
    manager: SoftwarePackageManager,
    result: &KuduSoftwareCommandOutput,
) -> String {
    let output = last_output_line(result);
    if !output.is_empty() {
        return truncate(&output);
    }
    if result.timed_out {
        format!("{} 更新超时。", manager.label())
    } else if result.cancelled {
        "更新已取消。".to_owned()
    } else {
        format!(
            "{} 更新失败（退出码 {:?}）。",
            manager.label(),
            result.exit_code
        )
    }
}

fn suggested_commands(
    manager: SoftwarePackageManager,
    id: &str,
    exit_code: Option<i32>,
) -> Vec<String> {
    if !validate_software_update_id(id, manager.as_str()) {
        return Vec::new();
    }
    match manager {
        SoftwarePackageManager::WinGet => match exit_code.map(|code| code as u32) {
            Some(0x8a15_002b | 0x8a15_0014) => {
                vec![format!("winget install --id \"{id}\" --exact --force")]
            }
            Some(0x8a15_008e) => vec![
                format!("winget uninstall --id \"{id}\" --exact"),
                format!("winget install --id \"{id}\" --exact"),
            ],
            _ => vec![format!("winget upgrade --id \"{id}\" --exact")],
        },
        SoftwarePackageManager::Chocolatey => vec![format!("choco upgrade {id} -y")],
        SoftwarePackageManager::Scoop => vec![format!("scoop update {id}")],
        SoftwarePackageManager::Npm => vec![format!("npm install -g {id}@latest")],
        _ => Vec::new(),
    }
}

fn without_outdated(
    installed: Vec<UpToDateSoftware>,
    outdated: &[UpdatableSoftware],
) -> Vec<UpToDateSoftware> {
    installed
        .into_iter()
        .filter(|installed| {
            !outdated.iter().any(|outdated| {
                outdated.id.eq_ignore_ascii_case(&installed.id)
                    && outdated.source.eq_ignore_ascii_case(&installed.source)
            })
        })
        .collect()
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("软件更新操作已取消。"))
    } else {
        Ok(())
    }
}

fn last_output_line(result: &KuduSoftwareCommandOutput) -> String {
    result
        .stderr
        .lines()
        .chain(result.stdout.lines())
        .map(str::trim)
        .rev()
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

fn truncate(value: &str) -> String {
    let mut chars = value.chars();
    let shortened: String = chars.by_ref().take(200).collect();
    if chars.next().is_some() {
        format!("{shortened}…")
    } else {
        shortened
    }
}

fn percent(current: usize, total: usize) -> u8 {
    current
        .saturating_mul(100)
        .saturating_add(total / 2)
        .checked_div(total)
        .unwrap_or(100)
        .min(100) as u8
}

#[cfg(test)]
mod tests {
    use super::{
        is_safe_cmd_argument, suggested_commands, update_succeeded, without_outdated,
        KuduSoftwareCommandOutput, KuduSoftwareUpdaterCommandRunner, SoftwarePackageManager,
        UpToDateSoftware, UpdatableSoftware, WindowsKuduSoftwareUpdater,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::error::AppError;
    use app_core::kudu_software_updater::SoftwareUpdateSeverity;
    use app_core::kudu_software_updater::{KuduSoftwareUpdaterProvider, SoftwareUpdateRequestItem};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[derive(Default)]
    struct FakeRunner {
        calls: Mutex<Vec<(SoftwarePackageManager, Vec<String>)>>,
    }

    impl KuduSoftwareUpdaterCommandRunner for FakeRunner {
        fn run(
            &self,
            manager: SoftwarePackageManager,
            arguments: &[String],
            _timeout: Duration,
            _cancellation: &CancellationToken,
        ) -> Result<KuduSoftwareCommandOutput, AppError> {
            self.calls
                .lock()
                .expect("fake runner mutex")
                .push((manager, arguments.to_vec()));
            Ok(output(Some(0), "Package successfully upgraded", ""))
        }
    }

    fn output(code: Option<i32>, stdout: &str, stderr: &str) -> KuduSoftwareCommandOutput {
        KuduSoftwareCommandOutput {
            exit_code: code,
            stdout: stdout.to_owned(),
            stderr: stderr.to_owned(),
            timed_out: false,
            cancelled: false,
        }
    }

    #[test]
    fn applies_manager_specific_success_classification_without_locale_dependent_winget_text() {
        assert!(update_succeeded(
            SoftwarePackageManager::WinGet,
            &output(Some(0x8a15_0109_u32 as i32), "", "")
        ));
        assert!(update_succeeded(
            SoftwarePackageManager::Chocolatey,
            &output(Some(0), "Package was successful", "")
        ));
        assert!(!update_succeeded(
            SoftwarePackageManager::Chocolatey,
            &output(Some(0), "Package was not successful", "")
        ));
        assert!(update_succeeded(
            SoftwarePackageManager::Scoop,
            &output(Some(0), "foo was updated", "")
        ));
        assert!(!update_succeeded(
            SoftwarePackageManager::Npm,
            &output(Some(1), "", "failed")
        ));
    }

    #[test]
    fn suggested_commands_are_source_validated_and_winget_exit_codes_choose_remedies() {
        assert_eq!(
            suggested_commands(
                SoftwarePackageManager::WinGet,
                "pkg",
                Some(0x8a15_002b_u32 as i32)
            )
            .len(),
            1
        );
        assert_eq!(
            suggested_commands(
                SoftwarePackageManager::WinGet,
                "pkg",
                Some(0x8a15_008e_u32 as i32)
            )
            .len(),
            2
        );
        assert!(suggested_commands(SoftwarePackageManager::WinGet, "--source", None).is_empty());
    }

    #[test]
    fn removes_outdated_rows_from_installed_packages_by_source_and_id() {
        let installed = vec![
            UpToDateSoftware {
                id: "same".to_owned(),
                name: "same".to_owned(),
                version: "1".to_owned(),
                source: "choco".to_owned(),
            },
            UpToDateSoftware {
                id: "same".to_owned(),
                name: "same".to_owned(),
                version: "1".to_owned(),
                source: "scoop".to_owned(),
            },
        ];
        let outdated = vec![UpdatableSoftware {
            id: "same".to_owned(),
            name: "same".to_owned(),
            current_version: "1".to_owned(),
            available_version: "2".to_owned(),
            source: "choco".to_owned(),
            severity: SoftwareUpdateSeverity::Major,
            selected: true,
        }];
        let filtered = without_outdated(installed, &outdated);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].source, "scoop");
    }

    #[test]
    fn selected_updates_route_in_stable_order_through_the_fake_runner() {
        let runner = Arc::new(FakeRunner::default());
        let updater = WindowsKuduSoftwareUpdater::new(runner.clone());
        let items = [
            SoftwareUpdateRequestItem {
                id: "@scope/pkg".to_owned(),
                source: "npm".to_owned(),
            },
            SoftwareUpdateRequestItem {
                id: "Vendor.Tool".to_owned(),
                source: "winget".to_owned(),
            },
        ];
        let mut progress = Vec::new();
        let result = updater
            .update_selected(&items, &CancellationToken::default(), &mut |event| {
                progress.push(event);
            })
            .expect("mocked command results");
        assert_eq!(result.succeeded, 2);
        assert_eq!(result.failed, 0);
        assert_eq!(progress.len(), 4);
        let calls = runner.calls.lock().expect("fake runner mutex");
        assert_eq!(calls[0].0, SoftwarePackageManager::WinGet);
        assert_eq!(calls[0].1[0], "upgrade");
        assert_eq!(calls[0].1[2], "Vendor.Tool");
        assert_eq!(calls[1].0, SoftwarePackageManager::Npm);
        assert_eq!(calls[1].1[0], "install");
        assert_eq!(calls[1].1[2], "@scope/pkg@latest");
    }

    #[test]
    fn cmd_shim_arguments_reject_shell_metacharacters_and_spaces() {
        assert!(is_safe_cmd_argument("@scope/pkg@latest"));
        assert!(is_safe_cmd_argument("--depth=0"));
        assert!(!is_safe_cmd_argument("bad&command"));
        assert!(!is_safe_cmd_argument("two words"));
    }
}
