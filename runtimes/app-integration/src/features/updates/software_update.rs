use crate::{CommandSpec, ProcessRunner};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::software_update::{
    summarize_software_update_stages, SoftwareUpdateEngine, SoftwareUpdateOutcome,
    SoftwareUpdateProvider, SoftwareUpdateStage, SoftwareUpdateStatus,
};
use app_core::windows_version::{WindowsVersionProvider, WindowsVersionStatus};
use app_platform_windows::{WindowsAppInstallerBootstrap, WindowsVersion};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default)]
pub struct WindowsSoftwareUpdateProvider {
    chocolatey_path: Option<PathBuf>,
    report_path: Option<PathBuf>,
}

impl WindowsSoftwareUpdateProvider {
    pub fn with_paths(chocolatey_path: Option<PathBuf>, report_path: Option<PathBuf>) -> Self {
        Self {
            chocolatey_path,
            report_path,
        }
    }

    fn chocolatey_executable(&self) -> Result<PathBuf, AppError> {
        if let Some(path) = self.chocolatey_path.as_ref() {
            let is_chocolatey_executable = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("choco.exe"));
            if !path.is_absolute() || !path.is_file() || !is_chocolatey_executable {
                return Err(AppError::new(
                    "指定的 Chocolatey 路径必须是存在的绝对 choco.exe 文件。",
                )
                .at_stage("检查 Chocolatey"));
            }
            return Ok(path.clone());
        }
        find_chocolatey().ok_or_else(|| {
            AppError::new("未检测到 Chocolatey CLI。请先按 Chocolatey 官方说明安装。")
                .at_stage("检查 Chocolatey")
        })
    }
}

impl SoftwareUpdateProvider for WindowsSoftwareUpdateProvider {
    fn ensure_ready(&self, engine: SoftwareUpdateEngine) -> Result<(), AppError> {
        if !cfg!(windows) {
            return Err(AppError::new("软件更新目前只支持 Windows。").at_stage("平台检查"));
        }
        match engine {
            SoftwareUpdateEngine::WinGet => verify_winget_system_support(),
            SoftwareUpdateEngine::Chocolatey => self.chocolatey_executable().map(|_| ()),
            // Store-only uses the Store CLI or its msstore WinGet fallback. Do
            // not gate it on the availability of a regular package manager.
            SoftwareUpdateEngine::StoreOnly => Ok(()),
        }
    }

    fn update(
        &self,
        engine: SoftwareUpdateEngine,
        cancellation: &CancellationToken,
    ) -> Result<SoftwareUpdateOutcome, AppError> {
        if !cfg!(windows) {
            return Err(AppError::new("软件更新目前只支持 Windows。").at_stage("平台检查"));
        }

        let mut stages = Vec::new();
        let mut apply_outcomes = Vec::new();
        let store_check = WindowsAppInstallerBootstrap.ensure_store_registered(cancellation);
        let store_check_stage = match store_check {
            Ok(message) => SoftwareUpdateStage {
                name: "Microsoft Store 当前用户注册检查".to_owned(),
                status: SoftwareUpdateStatus::Success,
                exit_code: None,
                elapsed_milliseconds: 0,
                output: String::new(),
                message,
            },
            Err(message) => SoftwareUpdateStage {
                name: "Microsoft Store 当前用户注册检查".to_owned(),
                status: if cancellation.is_cancelled() {
                    SoftwareUpdateStatus::Cancelled
                } else {
                    SoftwareUpdateStatus::Skipped
                },
                exit_code: None,
                elapsed_milliseconds: 0,
                output: String::new(),
                message,
            },
        };
        if store_check_stage.status == SoftwareUpdateStatus::Cancelled {
            apply_outcomes.push(store_check_stage.clone());
        }
        stages.push(store_check_stage);
        if !cancellation.is_cancelled() {
            match engine {
                SoftwareUpdateEngine::WinGet => {
                    match verify_winget_system_support() {
                        Ok(()) => {
                            if !cancellation.is_cancelled() {
                                match find_or_install_winget(cancellation) {
                                    Ok(winget) => {
                                        let version_stage =
                                            run_version_stage(&winget, "WinGet 版本", cancellation);
                                        let winget_version_succeeded =
                                            version_check_allows_upgrade(version_stage.status);
                                        if !winget_version_succeeded {
                                            apply_outcomes.push(version_stage.clone());
                                        }
                                        stages.push(version_stage);
                                        if !cancellation.is_cancelled() && winget_version_succeeded
                                        {
                                            let source_result = run_winget_source_update(
                                                &winget,
                                                "winget",
                                                false,
                                                &[
                                                    "upgrade",
                                                    "--all",
                                                    "--source",
                                                    "winget",
                                                    "--force",
                                                    "--include-unknown",
                                                ],
                                                cancellation,
                                            );
                                            stages.extend(source_result.report_stages);
                                            apply_outcomes.extend(source_result.apply_outcomes);
                                        }
                                    }
                                    Err(message) => {
                                        let stage = software_update_error_stage(
                                            "WinGet 客户端",
                                            message,
                                            cancellation,
                                        );
                                        stages.push(stage.clone());
                                        apply_outcomes.push(stage);
                                    }
                                }
                            }
                        }
                        Err(error) => {
                            let stage = software_update_error_stage(
                                "WinGet 系统检查",
                                error.to_string(),
                                cancellation,
                            );
                            stages.push(stage.clone());
                            apply_outcomes.push(stage);
                        }
                    }
                    if !cancellation.is_cancelled() {
                        if let Some(store) =
                            find_store_cli().filter(|path| supports_store_apply(path, cancellation))
                        {
                            let stage = run_stage(
                                &store,
                                "Microsoft Store",
                                &["updates", "--apply"],
                                cancellation,
                            );
                            stages.push(stage.clone());
                            apply_outcomes.push(stage);
                        } else if !cancellation.is_cancelled() {
                            let store_result = run_store_winget_fallback(cancellation);
                            stages.extend(store_result.report_stages);
                            apply_outcomes.extend(store_result.apply_outcomes);
                        }
                    }
                }
                SoftwareUpdateEngine::Chocolatey => {
                    let choco = match self.chocolatey_executable() {
                        Ok(choco) => Some(choco),
                        Err(error) => {
                            let stage = software_update_error_stage(
                                "Chocolatey CLI",
                                error.to_string(),
                                cancellation,
                            );
                            stages.push(stage.clone());
                            apply_outcomes.push(stage);
                            None
                        }
                    };
                    if let Some(choco) = choco {
                        let version_stage =
                            run_version_stage(&choco, "Chocolatey 版本", cancellation);
                        if version_stage.status != SoftwareUpdateStatus::Success {
                            apply_outcomes.push(version_stage.clone());
                        }
                        stages.push(version_stage);
                        if !cancellation.is_cancelled() {
                            let inventory = run_stage(
                                &choco,
                                "Chocolatey 待更新清单",
                                &["outdated", "--limit-output", "--no-progress"],
                                cancellation,
                            );
                            let inventory_succeeded =
                                inventory.status == SoftwareUpdateStatus::Success;
                            if inventory_succeeded {
                                match parse_chocolatey_outdated_packages(&inventory.output) {
                                    Ok(packages) => {
                                        if inventory.exit_code == Some(2) && packages.is_empty() {
                                            let stage = SoftwareUpdateStage {
                                            name: "Chocolatey 待更新清单".to_owned(),
                                            status: SoftwareUpdateStatus::Failure,
                                            exit_code: inventory.exit_code,
                                            elapsed_milliseconds: inventory.elapsed_milliseconds,
                                            output: inventory.output,
                                            message: "Chocolatey 报告发现过期包，但没有可解析的包记录；未启动任何包更新。".to_owned(),
                                        };
                                            stages.push(stage.clone());
                                            apply_outcomes.push(stage);
                                        } else {
                                            let package_count = packages.len();
                                            let inventory_stage = SoftwareUpdateStage {
                                                name: "Chocolatey 待更新清单".to_owned(),
                                                status: SoftwareUpdateStatus::Success,
                                                exit_code: inventory.exit_code,
                                                elapsed_milliseconds: inventory
                                                    .elapsed_milliseconds,
                                                output: inventory.output,
                                                message: format!(
                                                    "识别到 {package_count} 个待更新软件包。"
                                                ),
                                            };
                                            stages.push(inventory_stage.clone());
                                            if packages.is_empty() {
                                                apply_outcomes.push(inventory_stage);
                                            }
                                            for package in packages {
                                                if cancellation.is_cancelled() {
                                                    break;
                                                }
                                                let stage_name = format!(
                                                    "Chocolatey 包更新：{}（{} → {}）",
                                                    package.id,
                                                    package.installed_version,
                                                    package.available_version
                                                );
                                                if package.pinned {
                                                    let stage = SoftwareUpdateStage {
                                                    name: stage_name,
                                                    status: SoftwareUpdateStatus::Skipped,
                                                    exit_code: None,
                                                    elapsed_milliseconds: 0,
                                                    output: String::new(),
                                                    message:
                                                        "软件包已固定，按 Chocolatey 固定策略跳过。"
                                                            .to_owned(),
                                                };
                                                    stages.push(stage.clone());
                                                    apply_outcomes.push(stage);
                                                    continue;
                                                }
                                                let stage = run_stage(
                                                    &choco,
                                                    &stage_name,
                                                    &[
                                                        "upgrade",
                                                        &package.id,
                                                        "--yes",
                                                        "--skip-if-not-installed",
                                                        "--limit-output",
                                                        "--no-progress",
                                                    ],
                                                    cancellation,
                                                );
                                                stages.push(stage.clone());
                                                apply_outcomes.push(stage);
                                            }
                                        }
                                    }
                                    Err(error) => {
                                        let stage = SoftwareUpdateStage {
                                        name: "Chocolatey 待更新清单".to_owned(),
                                        status: SoftwareUpdateStatus::Failure,
                                        exit_code: inventory.exit_code,
                                        elapsed_milliseconds: inventory.elapsed_milliseconds,
                                        output: inventory.output,
                                        message: format!(
                                            "无法安全解析 Chocolatey 待更新清单；没有启动包更新：{error}"
                                        ),
                                    };
                                        stages.push(stage.clone());
                                        apply_outcomes.push(stage);
                                    }
                                }
                            } else {
                                stages.push(inventory.clone());
                                apply_outcomes.push(inventory);
                            }
                        }
                    }
                    if !cancellation.is_cancelled() {
                        if let Some(store) =
                            find_store_cli().filter(|path| supports_store_apply(path, cancellation))
                        {
                            let stage = run_stage(
                                &store,
                                "Microsoft Store",
                                &["updates", "--apply"],
                                cancellation,
                            );
                            stages.push(stage.clone());
                            apply_outcomes.push(stage);
                        } else if !cancellation.is_cancelled() {
                            let store_result = run_store_winget_fallback(cancellation);
                            stages.extend(store_result.report_stages);
                            apply_outcomes.extend(store_result.apply_outcomes);
                        }
                    }
                }
                SoftwareUpdateEngine::StoreOnly => {
                    let store_result = run_store_only_update(cancellation);
                    stages.extend(store_result.report_stages);
                    apply_outcomes.extend(store_result.apply_outcomes);
                }
            }
        }

        if cancellation.is_cancelled()
            && stages
                .last()
                .is_some_and(|stage| stage.status != SoftwareUpdateStatus::Cancelled)
        {
            let stage = SoftwareUpdateStage {
                name: "后续更新阶段".to_owned(),
                status: SoftwareUpdateStatus::Cancelled,
                exit_code: None,
                elapsed_milliseconds: 0,
                output: String::new(),
                message: "用户取消，未启动后续阶段。".to_owned(),
            };
            stages.push(stage.clone());
            apply_outcomes.push(stage);
        }
        let status = summarize_software_update_stages(&apply_outcomes);
        let log_path = write_report(engine, status, &stages, self.report_path.as_deref())?;
        let message = match status {
            SoftwareUpdateStatus::Success => "所选更新流程已完成。".to_owned(),
            SoftwareUpdateStatus::Partial => "更新部分完成；请检查各来源结果和日志。".to_owned(),
            SoftwareUpdateStatus::Cancelled => "更新流程已取消。".to_owned(),
            SoftwareUpdateStatus::Failure => "更新流程失败；请检查各阶段错误和日志。".to_owned(),
            SoftwareUpdateStatus::Skipped => "更新流程已跳过。".to_owned(),
        };
        Ok(SoftwareUpdateOutcome {
            engine,
            status,
            stages,
            log_path: log_path.display().to_string(),
            message,
        })
    }
}

#[derive(Default)]
struct SoftwareUpdateStageResult {
    report_stages: Vec<SoftwareUpdateStage>,
    apply_outcomes: Vec<SoftwareUpdateStage>,
}

type SoftwareUpdateStageRunner<'runner> =
    dyn FnMut(&Path, &str, &[&str], &CancellationToken) -> SoftwareUpdateStage + 'runner;

fn verify_winget_system_support() -> Result<(), AppError> {
    let version = match WindowsVersion.collect() {
        WindowsVersionStatus::Available(version) => version,
        WindowsVersionStatus::Unavailable { reason } => {
            return Err(
                AppError::new(format!("无法确认 WinGet 系统支持状态：{reason}"))
                    .at_stage("WinGet 系统检查"),
            );
        }
    };
    let minimum_build = minimum_winget_build(version.is_server);
    if version.build_number < minimum_build {
        return Err(AppError::new(format!(
            "{} build {} 不满足 WinGet 更新要求（最低 build {}）。",
            version.product_name, version.build_number, minimum_build
        ))
        .at_stage("WinGet 系统检查"));
    }
    Ok(())
}

fn find_or_install_winget(cancellation: &CancellationToken) -> Result<PathBuf, String> {
    if cancellation.is_cancelled() {
        return Err("查找 WinGet 前已取消。".to_owned());
    }
    if let Some(path) = find_winget() {
        return Ok(path);
    }
    WindowsAppInstallerBootstrap.install_bundled(cancellation)?;
    if cancellation.is_cancelled() {
        return Err("部署随包 App Installer 后已取消。".to_owned());
    }
    find_winget()
        .ok_or_else(|| "App Installer 已部署，但当前用户仍未注册可运行的 WinGet。".to_owned())
}

fn software_update_error_stage(
    name: &str,
    message: String,
    cancellation: &CancellationToken,
) -> SoftwareUpdateStage {
    SoftwareUpdateStage {
        name: name.to_owned(),
        status: if cancellation.is_cancelled() {
            SoftwareUpdateStatus::Cancelled
        } else {
            SoftwareUpdateStatus::Failure
        },
        exit_code: None,
        elapsed_milliseconds: 0,
        output: String::new(),
        message,
    }
}

fn minimum_winget_build(is_server: bool) -> u32 {
    if is_server {
        26_100
    } else {
        17_763
    }
}

fn run_version_stage(
    executable: &Path,
    name: &str,
    cancellation: &CancellationToken,
) -> SoftwareUpdateStage {
    let arguments = match executable.file_name().and_then(|name| name.to_str()) {
        Some(name) if name.eq_ignore_ascii_case("winget.exe") => vec!["--version"],
        _ => vec!["--version"],
    };
    run_stage(executable, name, &arguments, cancellation)
}

fn version_check_allows_upgrade(status: SoftwareUpdateStatus) -> bool {
    status == SoftwareUpdateStatus::Success
}

fn resolve_store_fallback_winget(
    mut find: impl FnMut() -> Option<PathBuf>,
    install_bundled: impl FnOnce(&CancellationToken) -> Result<(), String>,
    cancellation: &CancellationToken,
) -> Result<PathBuf, String> {
    if cancellation.is_cancelled() {
        return Err("用户取消了 Store WinGet 回退。".to_owned());
    }
    if let Some(winget) = find() {
        return Ok(winget);
    }
    install_bundled(cancellation)?;
    if cancellation.is_cancelled() {
        return Err("用户取消了 Store WinGet 回退。".to_owned());
    }
    find().ok_or_else(|| "随包 App Installer 部署后，当前用户仍未注册可运行的 WinGet。".to_owned())
}

fn run_store_winget_fallback(cancellation: &CancellationToken) -> SoftwareUpdateStageResult {
    if cancellation.is_cancelled() {
        let stage = SoftwareUpdateStage {
            name: "Microsoft Store".to_owned(),
            status: SoftwareUpdateStatus::Cancelled,
            exit_code: None,
            elapsed_milliseconds: 0,
            output: String::new(),
            message: "用户取消，未启动 Microsoft Store WinGet 回退。".to_owned(),
        };
        return SoftwareUpdateStageResult {
            report_stages: vec![stage.clone()],
            apply_outcomes: vec![stage],
        };
    }
    let executable = match resolve_store_fallback_winget(
        find_winget_package_executable,
        |token| WindowsAppInstallerBootstrap.install_bundled(token),
        cancellation,
    ) {
        Ok(path) => path,
        Err(message) => {
            let stage = SoftwareUpdateStage {
                name: "Microsoft Store".to_owned(),
                status: if cancellation.is_cancelled() {
                    SoftwareUpdateStatus::Cancelled
                } else {
                    SoftwareUpdateStatus::Failure
                },
                exit_code: None,
                elapsed_milliseconds: 0,
                output: String::new(),
                message: format!("Store CLI 不可用，随包 WinGet 回退未就绪：{message}"),
            };
            return SoftwareUpdateStageResult {
                report_stages: vec![stage.clone()],
                apply_outcomes: vec![stage],
            };
        }
    };
    run_winget_source_update(
        &executable,
        "msstore",
        true,
        &[
            "upgrade",
            "--all",
            "--source",
            "msstore",
            "--force",
            "--include-unknown",
            "--accept-source-agreements",
            "--accept-package-agreements",
            "--disable-interactivity",
        ],
        cancellation,
    )
}

fn run_store_only_update(cancellation: &CancellationToken) -> SoftwareUpdateStageResult {
    if cancellation.is_cancelled() {
        return run_store_winget_fallback(cancellation);
    }
    if let Some(store) = find_store_cli().filter(|path| supports_store_apply(path, cancellation)) {
        let stage = run_stage(
            &store,
            "Microsoft Store",
            &["updates", "--apply"],
            cancellation,
        );
        SoftwareUpdateStageResult {
            report_stages: vec![stage.clone()],
            apply_outcomes: vec![stage],
        }
    } else {
        run_store_winget_fallback(cancellation)
    }
}

fn run_winget_source_update(
    executable: &Path,
    source: &str,
    refresh_catalog: bool,
    upgrade_arguments: &[&str],
    cancellation: &CancellationToken,
) -> SoftwareUpdateStageResult {
    let mut runner = |path: &Path, name: &str, arguments: &[&str], token: &CancellationToken| {
        run_stage(path, name, arguments, token)
    };
    run_winget_source_update_with_runner(
        executable,
        source,
        refresh_catalog,
        upgrade_arguments,
        cancellation,
        &mut runner,
    )
}

fn run_winget_source_update_with_runner(
    executable: &Path,
    source: &str,
    refresh_catalog: bool,
    upgrade_arguments: &[&str],
    cancellation: &CancellationToken,
    runner: &mut SoftwareUpdateStageRunner<'_>,
) -> SoftwareUpdateStageResult {
    let mut result = SoftwareUpdateStageResult::default();
    let mut source_check = runner(
        executable,
        "WinGet source list",
        &["source", "list", "--name", source],
        cancellation,
    );
    source_check.name = format!("WinGet 源探测：{source}");
    let source_is_available = source_check.status == SoftwareUpdateStatus::Success
        && source_check.exit_code == Some(0)
        && source_list_output_contains_source(&source_check.output, source);
    if cancellation.is_cancelled() || source_check.status == SoftwareUpdateStatus::Cancelled {
        source_check.status = SoftwareUpdateStatus::Cancelled;
    } else if !source_is_available {
        source_check.status = SoftwareUpdateStatus::Failure;
        source_check.message = format!(
            "WinGet source list 未确认来源 {source}；退出码 {:?}。{}",
            source_check.exit_code, source_check.message
        );
    }
    let source_check_succeeded = source_check.status == SoftwareUpdateStatus::Success;
    result.report_stages.push(source_check.clone());
    if !source_check_succeeded {
        result.apply_outcomes.push(source_check);
    }
    if !source_check_succeeded || cancellation.is_cancelled() {
        return result;
    }

    if refresh_catalog {
        let mut catalog_refresh = runner(
            executable,
            "WinGet source update",
            &[
                "source",
                "update",
                "--name",
                source,
                "--disable-interactivity",
            ],
            cancellation,
        );
        catalog_refresh.name = format!("WinGet 源目录刷新：{source}");
        if cancellation.is_cancelled() {
            catalog_refresh.status = SoftwareUpdateStatus::Cancelled;
        } else if catalog_refresh.status == SoftwareUpdateStatus::Failure {
            // The legacy script logs refresh errors but excludes them from its
            // update-result exit-code summary, so keep this stage non-blocking.
            catalog_refresh.status = SoftwareUpdateStatus::Partial;
            catalog_refresh.message = format!(
                "来源目录刷新失败；按旧行为继续升级。{}",
                catalog_refresh.message
            );
        }
        let refresh_was_cancelled = cancellation.is_cancelled()
            || catalog_refresh.status == SoftwareUpdateStatus::Cancelled;
        result.report_stages.push(catalog_refresh.clone());
        if refresh_was_cancelled {
            result.apply_outcomes.push(catalog_refresh);
        }
        if refresh_was_cancelled {
            return result;
        }
    }

    let mut upgrade = runner(
        executable,
        &format!("WinGet 源：{source}"),
        upgrade_arguments,
        cancellation,
    );
    upgrade.name = format!("WinGet 源：{source}");
    result.report_stages.push(upgrade.clone());
    result.apply_outcomes.push(upgrade);
    result
}

fn source_list_output_contains_source(output: &str, expected_source: &str) -> bool {
    output.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let Some(label) = fields.next() else {
            return false;
        };
        let Some(source) = fields.next() else {
            return false;
        };
        let label_matches = label.eq_ignore_ascii_case("Name")
            || label.eq_ignore_ascii_case("Source")
            || matches!(label, "名称" | "来源");
        label_matches && source.eq_ignore_ascii_case(expected_source) && fields.next().is_none()
    })
}

#[cfg(test)]
fn fixture_command_result(
    status: SoftwareUpdateStatus,
    exit_code: Option<i32>,
    output: &str,
) -> SoftwareUpdateStage {
    SoftwareUpdateStage {
        name: "fixture".to_owned(),
        status,
        exit_code,
        elapsed_milliseconds: 7,
        output: output.to_owned(),
        message: "fixture command".to_owned(),
    }
}

#[cfg(test)]
fn run_source_update_with_fixtures(
    source: &str,
    refresh_catalog: bool,
    responses: Vec<SoftwareUpdateStage>,
) -> (SoftwareUpdateStageResult, Vec<String>) {
    let mut responses = std::collections::VecDeque::from(responses);
    let mut calls = Vec::new();
    let token = CancellationToken::default();
    let executable = PathBuf::from("fixture-winget.exe");
    let mut runner = |_: &Path, _: &str, arguments: &[&str], _: &CancellationToken| {
        calls.push(arguments.join(" "));
        responses.pop_front().expect("fixture response for command")
    };
    let upgrade_arguments = [
        "upgrade",
        "--all",
        "--source",
        source,
        "--force",
        "--include-unknown",
    ];
    let stages = run_winget_source_update_with_runner(
        &executable,
        source,
        refresh_catalog,
        &upgrade_arguments,
        &token,
        &mut runner,
    );
    drop(runner);
    (stages, calls)
}

fn run_stage(
    executable: &Path,
    name: &str,
    arguments: &[&str],
    cancellation: &CancellationToken,
) -> SoftwareUpdateStage {
    let started = std::time::Instant::now();
    let result = ProcessRunner.run(
        &CommandSpec {
            executable: executable.to_path_buf(),
            arguments: arguments.iter().map(OsString::from).collect(),
            working_directory: None,
            timeout: Duration::from_secs(2 * 60 * 60),
            expected_sha256: None,
        },
        cancellation,
    );
    match result {
        Ok(result) => {
            let success = result.succeeded();
            let output = [result.stdout, result.stderr]
                .into_iter()
                .filter(|text| !text.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let accepted_exit = match name {
                "Chocolatey 待更新清单" => matches!(result.exit_code, Some(0 | 2)),
                name if name.starts_with("Chocolatey 包更新：") => {
                    matches!(result.exit_code, Some(0 | 1605 | 1614 | 1641 | 3010))
                }
                _ => false,
            };
            let status = if result.cancelled {
                SoftwareUpdateStatus::Cancelled
            } else if success || accepted_exit {
                SoftwareUpdateStatus::Success
            } else {
                SoftwareUpdateStatus::Failure
            };
            let message = if result.timed_out {
                format!("命令超时。执行路径：{}", executable.display())
            } else if result.cancelled {
                format!("命令已取消。执行路径：{}", executable.display())
            } else if status == SoftwareUpdateStatus::Success {
                format!("命令成功。执行路径：{}", executable.display())
            } else {
                format!(
                    "命令退出码：{:?}；执行路径：{}",
                    result.exit_code,
                    executable.display()
                )
            };
            SoftwareUpdateStage {
                name: name.to_owned(),
                status,
                exit_code: result.exit_code,
                elapsed_milliseconds: result.elapsed.as_millis(),
                output,
                message,
            }
        }
        Err(error) => SoftwareUpdateStage {
            name: name.to_owned(),
            status: if cancellation.is_cancelled() {
                SoftwareUpdateStatus::Cancelled
            } else {
                SoftwareUpdateStatus::Failure
            },
            exit_code: None,
            elapsed_milliseconds: started.elapsed().as_millis(),
            output: String::new(),
            message: format!("{}；执行路径：{}", error, executable.display()),
        },
    }
}

#[derive(Debug, Eq, PartialEq)]
struct ChocolateyOutdatedPackage {
    id: String,
    installed_version: String,
    available_version: String,
    pinned: bool,
}

fn parse_chocolatey_outdated_packages(
    output: &str,
) -> Result<Vec<ChocolateyOutdatedPackage>, String> {
    let mut packages = Vec::new();
    for (line_number, line) in output.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || !line.contains('|') {
            continue;
        }
        let fields = line.split('|').map(str::trim).collect::<Vec<_>>();
        if fields.len() == 4
            && matches!(
                fields[0].to_ascii_lowercase().replace(' ', "").as_str(),
                "packagename" | "packageid"
            )
            && matches!(
                fields[1].to_ascii_lowercase().replace(' ', "").as_str(),
                "currentversion" | "installedversion"
            )
        {
            continue;
        }
        if fields.len() != 4 {
            return Err(format!("第 {} 行字段数量不是预期的四列。", line_number + 1));
        }
        if !is_valid_chocolatey_package_id(fields[0]) {
            return Err(format!("第 {} 行软件包 ID 无效。", line_number + 1));
        }
        if fields[1].is_empty() || fields[2].is_empty() {
            return Err(format!("第 {} 行缺少版本信息。", line_number + 1));
        }
        if !matches!(fields[3].to_ascii_lowercase().as_str(), "true" | "false") {
            return Err(format!("第 {} 行 pinned 字段无效。", line_number + 1));
        }
        packages.push(ChocolateyOutdatedPackage {
            id: fields[0].to_owned(),
            installed_version: fields[1].to_owned(),
            available_version: fields[2].to_owned(),
            pinned: fields[3].eq_ignore_ascii_case("true"),
        });
    }
    Ok(packages)
}

fn is_valid_chocolatey_package_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

fn find_winget() -> Option<PathBuf> {
    find_in_path("winget.exe").or_else(|| {
        find_windows_apps_package_executable("Microsoft.DesktopAppInstaller_", "winget.exe")
    })
}

pub fn find_winget_package_executable() -> Option<PathBuf> {
    find_windows_apps_package_executable("Microsoft.DesktopAppInstaller_", "winget.exe")
}

fn find_chocolatey() -> Option<PathBuf> {
    find_in_path("choco.exe").or_else(|| {
        std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .map(|root| root.join("chocolatey\\bin\\choco.exe"))
            .filter(|path| path.is_file())
    })
}

fn find_store_cli() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|root| root.join("Microsoft\\WindowsApps\\store.exe"))
        .filter(|path| path.is_file())
        .or_else(|| find_in_path("store.exe"))
}

fn supports_store_apply(executable: &Path, cancellation: &CancellationToken) -> bool {
    ProcessRunner
        .run(
            &CommandSpec {
                executable: executable.to_path_buf(),
                arguments: ["updates", "--help"]
                    .into_iter()
                    .map(OsString::from)
                    .collect(),
                working_directory: None,
                timeout: Duration::from_secs(20),
                expected_sha256: None,
            },
            cancellation,
        )
        .is_ok_and(|result| {
            result.succeeded()
                && format!("{}\n{}", result.stdout, result.stderr).contains("--apply")
        })
}

fn find_in_path(file_name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH")?
        .to_string_lossy()
        .split(';')
        .map(|entry| PathBuf::from(entry.trim_matches('"')).join(file_name))
        .find(|path| path.is_absolute() && path.is_file())
}

fn find_windows_apps_package_executable(prefix: &str, executable: &str) -> Option<PathBuf> {
    let root = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)?
        .join("WindowsApps");
    fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(prefix))
        })
        .map(|path| path.join(executable))
        .filter(|path| path.is_file())
        .max_by_key(|path| {
            fs::metadata(path)
                .and_then(|metadata| metadata.modified())
                .unwrap_or(UNIX_EPOCH)
        })
}

fn write_report(
    engine: SoftwareUpdateEngine,
    status: SoftwareUpdateStatus,
    stages: &[SoftwareUpdateStage],
    requested_path: Option<&Path>,
) -> Result<PathBuf, AppError> {
    let (path, mut file) = if let Some(path) = requested_path {
        if path.as_os_str().is_empty() {
            return Err(AppError::new("更新报告路径不能为空。").at_stage("写入更新报告"));
        }
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| {
                AppError::new(format!("创建更新报告目录失败：{error}")).at_stage("写入更新报告")
            })?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|error| {
                AppError::new(format!("打开更新报告失败：{error}")).at_stage("写入更新报告")
            })?;
        (path.to_path_buf(), file)
    } else {
        let root = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(std::env::temp_dir);
        let directory = root.join("reports");
        fs::create_dir_all(&directory).map_err(|error| {
            AppError::new(format!("创建更新报告目录失败：{error}")).at_stage("写入更新报告")
        })?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = directory.join(format!("SoftwareUpdate-{timestamp}.log"));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|error| {
                AppError::new(format!("创建更新报告失败：{error}")).at_stage("写入更新报告")
            })?;
        (path, file)
    };
    if requested_path.is_some() {
        writeln!(file, "\n========== 软件更新运行 ==========").map_err(|error| {
            AppError::new(format!("写入更新报告失败：{error}")).at_stage("写入更新报告")
        })?;
    }
    writeln!(file, "引擎：{}\n状态：{}", engine.as_str(), status.as_str())
        .and_then(|_| {
            for stage in stages {
                writeln!(
                    file,
                    "\n[{}] {:?} exit={:?} elapsed={}ms\n{}\n{}",
                    stage.name,
                    stage.status,
                    stage.exit_code,
                    stage.elapsed_milliseconds,
                    stage.message,
                    stage.output
                )?;
            }
            Ok(())
        })
        .map_err(|error| {
            AppError::new(format!("写入更新报告失败：{error}")).at_stage("写入更新报告")
        })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{
        fixture_command_result, minimum_winget_build, parse_chocolatey_outdated_packages,
        resolve_store_fallback_winget, run_source_update_with_fixtures,
        source_list_output_contains_source, version_check_allows_upgrade,
        ChocolateyOutdatedPackage,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::software_update::{summarize_software_update_stages, SoftwareUpdateStatus};
    use std::cell::Cell;
    use std::path::PathBuf;

    #[test]
    fn recognizes_legacy_english_and_chinese_source_list_labels() {
        for label in ["Name", "Source", "名称", "来源"] {
            assert!(source_list_output_contains_source(
                &format!("{label} msstore\n"),
                "msstore"
            ));
        }
        assert!(source_list_output_contains_source(
            "nAmE MSSTORE\n",
            "msstore"
        ));
        assert!(!source_list_output_contains_source(
            "Name winget\n",
            "msstore"
        ));
        assert!(!source_list_output_contains_source(
            "Name msstore extra\n",
            "msstore"
        ));
        assert!(!source_list_output_contains_source("msstore\n", "msstore"));
    }

    #[test]
    fn source_probe_refreshes_catalog_then_runs_update_with_legacy_arguments() {
        let (stages, calls) = run_source_update_with_fixtures(
            "msstore",
            true,
            vec![
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "名称 msstore\n"),
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "refreshed"),
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "updated"),
            ],
        );
        assert_eq!(
            calls,
            vec![
                "source list --name msstore".to_owned(),
                "source update --name msstore --disable-interactivity".to_owned(),
                "upgrade --all --source msstore --force --include-unknown".to_owned(),
            ]
        );
        assert_eq!(stages.report_stages.len(), 3);
        assert_eq!(stages.report_stages[0].name, "WinGet 源探测：msstore");
        assert_eq!(stages.report_stages[1].name, "WinGet 源目录刷新：msstore");
        assert_eq!(stages.report_stages[2].name, "WinGet 源：msstore");
        assert!(stages
            .report_stages
            .iter()
            .all(|stage| stage.status == SoftwareUpdateStatus::Success));
    }

    #[test]
    fn source_probe_failure_or_wrong_name_stops_refresh_and_update() {
        let (nonzero, nonzero_calls) = run_source_update_with_fixtures(
            "msstore",
            true,
            vec![fixture_command_result(
                SoftwareUpdateStatus::Failure,
                Some(5),
                "Name msstore\n",
            )],
        );
        assert_eq!(nonzero_calls, vec!["source list --name msstore".to_owned()]);
        assert_eq!(nonzero.report_stages.len(), 1);
        assert_eq!(
            nonzero.report_stages[0].status,
            SoftwareUpdateStatus::Failure
        );
        assert_eq!(nonzero.report_stages[0].exit_code, Some(5));
        assert_eq!(
            summarize_software_update_stages(&nonzero.apply_outcomes),
            SoftwareUpdateStatus::Failure
        );

        for output in ["", "Name winget\n"] {
            let (wrong_source, calls) = run_source_update_with_fixtures(
                "msstore",
                true,
                vec![fixture_command_result(
                    SoftwareUpdateStatus::Success,
                    Some(0),
                    output,
                )],
            );
            assert_eq!(calls, vec!["source list --name msstore".to_owned()]);
            assert_eq!(wrong_source.report_stages.len(), 1);
            assert_eq!(
                wrong_source.report_stages[0].status,
                SoftwareUpdateStatus::Failure
            );
            assert_eq!(
                summarize_software_update_stages(&wrong_source.apply_outcomes),
                SoftwareUpdateStatus::Failure
            );
        }
    }

    #[test]
    fn failed_catalog_refresh_is_reported_but_does_not_block_upgrade_or_change_summary() {
        let (stages, calls) = run_source_update_with_fixtures(
            "msstore",
            true,
            vec![
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "Source msstore\n"),
                fixture_command_result(SoftwareUpdateStatus::Failure, Some(1), "refresh error"),
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "updated"),
            ],
        );
        assert_eq!(calls.len(), 3);
        assert_eq!(stages.report_stages.len(), 3);
        assert_eq!(
            stages.report_stages[1].status,
            SoftwareUpdateStatus::Partial
        );
        assert!(stages.report_stages[1].message.contains("刷新失败"));
        assert_eq!(stages.report_stages[1].exit_code, Some(1));
        assert_eq!(
            stages.report_stages[2].status,
            SoftwareUpdateStatus::Success
        );
        assert_eq!(
            summarize_software_update_stages(&stages.report_stages),
            SoftwareUpdateStatus::Success
        );
        assert_eq!(
            summarize_software_update_stages(&stages.apply_outcomes),
            SoftwareUpdateStatus::Success
        );

        let failed_probe = [fixture_command_result(
            SoftwareUpdateStatus::Failure,
            Some(1),
            "",
        )];
        assert_eq!(
            summarize_software_update_stages(&failed_probe),
            SoftwareUpdateStatus::Failure
        );
    }

    #[test]
    fn apply_outcomes_preserve_partial_and_all_failure_exit_semantics() {
        let (failed_winget, _) = run_source_update_with_fixtures(
            "winget",
            false,
            vec![
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "Name winget\n"),
                fixture_command_result(SoftwareUpdateStatus::Failure, Some(1), "upgrade error"),
            ],
        );
        assert_eq!(
            summarize_software_update_stages(&failed_winget.apply_outcomes),
            SoftwareUpdateStatus::Failure
        );

        let (failed_msstore, _) = run_source_update_with_fixtures(
            "msstore",
            true,
            vec![
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "Name msstore\n"),
                fixture_command_result(SoftwareUpdateStatus::Failure, Some(1), "refresh error"),
                fixture_command_result(SoftwareUpdateStatus::Failure, Some(1), "upgrade error"),
            ],
        );
        let all_failed = failed_winget
            .apply_outcomes
            .into_iter()
            .chain(failed_msstore.apply_outcomes)
            .collect::<Vec<_>>();
        assert_eq!(
            summarize_software_update_stages(&all_failed),
            SoftwareUpdateStatus::Failure
        );

        let (unavailable_winget, _) = run_source_update_with_fixtures(
            "winget",
            false,
            vec![fixture_command_result(
                SoftwareUpdateStatus::Success,
                Some(0),
                "Name absent\n",
            )],
        );
        let (successful_msstore, _) = run_source_update_with_fixtures(
            "msstore",
            true,
            vec![
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "Source msstore\n"),
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "refreshed"),
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "updated"),
            ],
        );
        let partial = unavailable_winget
            .apply_outcomes
            .into_iter()
            .chain(successful_msstore.apply_outcomes)
            .collect::<Vec<_>>();
        assert_eq!(
            summarize_software_update_stages(&partial),
            SoftwareUpdateStatus::Partial
        );
    }

    #[test]
    fn ordinary_winget_source_probe_does_not_refresh_the_catalog() {
        let (stages, calls) = run_source_update_with_fixtures(
            "winget",
            false,
            vec![
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "Name winget\n"),
                fixture_command_result(SoftwareUpdateStatus::Success, Some(0), "updated"),
            ],
        );
        assert_eq!(
            calls,
            vec![
                "source list --name winget".to_owned(),
                "upgrade --all --source winget --force --include-unknown".to_owned(),
            ]
        );
        assert_eq!(stages.report_stages.len(), 2);
        assert_eq!(
            stages.report_stages[0].status,
            SoftwareUpdateStatus::Success
        );
        assert_eq!(
            stages.report_stages[1].status,
            SoftwareUpdateStatus::Success
        );
        assert_eq!(
            summarize_software_update_stages(&stages.apply_outcomes),
            SoftwareUpdateStatus::Success
        );
    }

    #[test]
    fn failed_winget_version_probe_blocks_upgrade_commands() {
        assert!(version_check_allows_upgrade(SoftwareUpdateStatus::Success));
        assert!(!version_check_allows_upgrade(SoftwareUpdateStatus::Failure));
        assert!(!version_check_allows_upgrade(SoftwareUpdateStatus::Partial));
        assert!(!version_check_allows_upgrade(
            SoftwareUpdateStatus::Cancelled
        ));
        assert!(!version_check_allows_upgrade(SoftwareUpdateStatus::Skipped));
    }

    #[test]
    fn store_fallback_reuses_existing_winget_or_uses_bundled_provider_once() {
        let existing_path = PathBuf::from(r"C:\fixture\winget.exe");
        let token = CancellationToken::default();
        let existing = resolve_store_fallback_winget(
            || Some(existing_path.clone()),
            |_| panic!("existing WinGet must not trigger package deployment"),
            &token,
        )
        .expect("existing WinGet is reusable");
        assert_eq!(existing, existing_path);

        let installed = Cell::new(false);
        let expected_path = PathBuf::from(r"C:\fixture\bundled\winget.exe");
        let bundled = resolve_store_fallback_winget(
            || installed.get().then(|| expected_path.clone()),
            |_| {
                installed.set(true);
                Ok(())
            },
            &token,
        )
        .expect("mock bundled provider makes WinGet available");
        assert_eq!(bundled, expected_path);
        assert!(installed.get());

        let failed = resolve_store_fallback_winget(
            || None,
            |_| Err("fixture deployment failure".to_owned()),
            &token,
        );
        assert_eq!(failed.unwrap_err(), "fixture deployment failure");

        let cancelled = CancellationToken::default();
        cancelled.cancel();
        let cancelled_result = resolve_store_fallback_winget(
            || None,
            |_| panic!("cancelled fallback must not deploy a package"),
            &cancelled,
        );
        assert_eq!(
            cancelled_result.unwrap_err(),
            "用户取消了 Store WinGet 回退。"
        );
    }

    #[test]
    fn uses_the_server_and_client_minimum_builds_from_the_legacy_contract() {
        assert_eq!(minimum_winget_build(false), 17_763);
        assert_eq!(minimum_winget_build(true), 26_100);
    }

    #[test]
    fn parses_chocolatey_limited_outdated_rows_and_preserves_pin_state() {
        let output = "Package Name|Current Version|Available Version|Pinned\nalpha.tool|1.0|1.1|false\nbeta-tool|2.0|2.1|true\n";
        assert_eq!(
            parse_chocolatey_outdated_packages(output).expect("parse outdated rows"),
            vec![
                ChocolateyOutdatedPackage {
                    id: "alpha.tool".to_owned(),
                    installed_version: "1.0".to_owned(),
                    available_version: "1.1".to_owned(),
                    pinned: false,
                },
                ChocolateyOutdatedPackage {
                    id: "beta-tool".to_owned(),
                    installed_version: "2.0".to_owned(),
                    available_version: "2.1".to_owned(),
                    pinned: true,
                },
            ]
        );
    }

    #[test]
    fn accepts_an_empty_outdated_list() {
        assert!(
            parse_chocolatey_outdated_packages("Chocolatey has no outdated packages.\n")
                .expect("empty list")
                .is_empty()
        );
    }

    #[test]
    fn rejects_ambiguous_or_unsafe_outdated_rows() {
        assert!(parse_chocolatey_outdated_packages("unsafe id|1.0|1.1|false").is_err());
        assert!(parse_chocolatey_outdated_packages("alpha|1.0|1.1").is_err());
        assert!(parse_chocolatey_outdated_packages("alpha|1.0|1.1|maybe").is_err());
    }
}
