use app_core::cancellation::CancellationToken;
use app_core::kudu_system_cleaner::{
    managed_cleanup_authorized, KuduSystemManagedCleanupAction, KuduSystemManagedCleanupIdentity,
    KuduSystemManagedCleanupOutcome, KuduSystemManagedCleanupProvider,
    KuduSystemManagedCleanupTarget,
};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const MAX_MANAGED_CLEANUP_OUTPUT_BYTES: usize = 64 * 1024;

static RUNNING_MANAGED_CLEANUPS: OnceLock<Mutex<HashSet<KuduSystemManagedCleanupAction>>> =
    OnceLock::new();

struct ManagedCleanupRunGuard(KuduSystemManagedCleanupAction);

impl Drop for ManagedCleanupRunGuard {
    fn drop(&mut self) {
        if let Some(running) = RUNNING_MANAGED_CLEANUPS.get() {
            if let Ok(mut running) = running.lock() {
                running.remove(&self.0);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduSystemManagedCleanup;

impl KuduSystemManagedCleanupProvider for WindowsKuduSystemManagedCleanup {
    fn discover_app_actions(
        &self,
        cancellation: &CancellationToken,
    ) -> Vec<KuduSystemManagedCleanupTarget> {
        if cancellation.is_cancelled() {
            return Vec::new();
        }
        let mut targets = Vec::new();
        let native_actions_allowed =
            app_platform_windows::kudu_native_cleanup_allowed().unwrap_or(false);
        if native_actions_allowed {
            if let Some(target) = discover_docker_build_cache(cancellation) {
                targets.push(target);
            }
            for (action, label) in [
                (
                    KuduSystemManagedCleanupAction::PnpmUnusedPackages,
                    "pnpm Unused Packages",
                ),
                (
                    KuduSystemManagedCleanupAction::UvUnusedPackages,
                    "uv Unused Packages",
                ),
            ] {
                if cancellation.is_cancelled() {
                    break;
                }
                if let Some(target) = discover_package_cache(action, label, cancellation) {
                    targets.push(target);
                }
            }
        }
        if !cancellation.is_cancelled() {
            if let Ok(mut databases) =
                app_platform_windows::discover_kudu_database_actions(cancellation)
            {
                targets.append(&mut databases);
            }
        }
        if !cancellation.is_cancelled() {
            if let Ok(mut environment_entries) =
                app_platform_windows::discover_kudu_environment_actions(cancellation)
            {
                targets.append(&mut environment_entries);
            }
        }
        targets
    }

    fn execute(
        &self,
        target: &KuduSystemManagedCleanupTarget,
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
    ) -> Result<KuduSystemManagedCleanupOutcome, String> {
        let action = target.action;
        if !managed_cleanup_authorized(action, confirmed, confirmation) {
            return Err("Kudu 原生命令清理未通过确认门槛。".to_owned());
        }
        if matches!(
            action,
            KuduSystemManagedCleanupAction::DockerBuildCache
                | KuduSystemManagedCleanupAction::PnpmUnusedPackages
                | KuduSystemManagedCleanupAction::UvUnusedPackages
        ) && !app_platform_windows::kudu_native_cleanup_allowed()?
        {
            return Err("Kudu 存在路径排除规则；原生包管理器清理无法逐项遵守排除规则。".to_owned());
        }
        if matches!(
            action,
            KuduSystemManagedCleanupAction::DeliveryOptimization
                | KuduSystemManagedCleanupAction::WindowsComponents
        ) && !is_elevated()
        {
            return Err("Kudu 原生命令清理需要管理员权限。".to_owned());
        }
        let _run_guard = acquire_managed_cleanup(action)?;
        match action {
            KuduSystemManagedCleanupAction::WindowsComponents => {
                self.clean_windows_components(cancellation)
            }
            KuduSystemManagedCleanupAction::DeliveryOptimization => {
                self.clean_delivery_optimization(cancellation)
            }
            KuduSystemManagedCleanupAction::DockerBuildCache => {
                clean_docker_build_cache(target, cancellation)
            }
            KuduSystemManagedCleanupAction::PnpmUnusedPackages
            | KuduSystemManagedCleanupAction::UvUnusedPackages => {
                clean_package_cache(target, cancellation)
            }
            KuduSystemManagedCleanupAction::DatabaseOptimization => {
                clean_database(target, cancellation)
            }
            KuduSystemManagedCleanupAction::OrphanedEnvironmentEntry => {
                clean_environment_entry(target, cancellation)
            }
        }
    }
}

fn clean_database(
    target: &KuduSystemManagedCleanupTarget,
    cancellation: &CancellationToken,
) -> Result<KuduSystemManagedCleanupOutcome, String> {
    if cancellation.is_cancelled() {
        return Err("SQLite 优化已取消，数据库尚未打开。".to_owned());
    }
    let current = app_platform_windows::discover_kudu_database_actions(cancellation)?;
    if !current.iter().any(|candidate| candidate == target) {
        return Err("数据库候选已变化、已被排除或不再受支持，请重新扫描。".to_owned());
    }
    let started = std::time::Instant::now();
    let bytes_reclaimed = app_platform_windows::optimize_kudu_database(target, cancellation)?;
    let elapsed = started.elapsed();
    Ok(KuduSystemManagedCleanupOutcome {
        action: Some(target.action),
        success: true,
        exit_code: Some(0),
        elapsed_milliseconds: elapsed.as_millis().min(u64::MAX as u128) as u64,
        output: format!(
            "{}\nVACUUM 释放约 {bytes_reclaimed} 字节。",
            target.subcategory
        ),
        summary: format!("数据库优化完成，释放约 {bytes_reclaimed} 字节。"),
    })
}

fn clean_environment_entry(
    target: &KuduSystemManagedCleanupTarget,
    cancellation: &CancellationToken,
) -> Result<KuduSystemManagedCleanupOutcome, String> {
    if cancellation.is_cancelled() {
        return Err("环境变量清理已取消，注册表尚未修改。".to_owned());
    }
    let current = app_platform_windows::discover_kudu_environment_actions(cancellation)?;
    if !current.iter().any(|candidate| candidate == target) {
        return Err("环境变量候选已变化或对应目录已恢复，请重新扫描。".to_owned());
    }
    let started = std::time::Instant::now();
    app_platform_windows::remove_kudu_environment_entry(target, cancellation)?;
    let elapsed = started.elapsed();
    Ok(KuduSystemManagedCleanupOutcome {
        action: Some(target.action),
        success: true,
        exit_code: Some(0),
        elapsed_milliseconds: elapsed.as_millis().min(u64::MAX as u128) as u64,
        output: target.subcategory.clone(),
        summary: "已移除失效的环境变量注册表项，并广播环境变更。".to_owned(),
    })
}

fn acquire_managed_cleanup(
    action: KuduSystemManagedCleanupAction,
) -> Result<ManagedCleanupRunGuard, String> {
    let running = RUNNING_MANAGED_CLEANUPS.get_or_init(|| Mutex::new(HashSet::new()));
    let mut running = running
        .lock()
        .map_err(|_| "Kudu 原生维护运行状态不可用。".to_owned())?;
    if !running.insert(action) {
        return Err("相同的 Kudu 原生维护操作已在运行。".to_owned());
    }
    Ok(ManagedCleanupRunGuard(action))
}

fn discover_package_cache(
    action: KuduSystemManagedCleanupAction,
    label: &str,
    cancellation: &CancellationToken,
) -> Option<KuduSystemManagedCleanupTarget> {
    let probe = run_package_command(action, false, cancellation).ok()?;
    if !probe.succeeded() {
        return None;
    }
    let path = probe.stdout.trim().to_owned();
    if cancellation.is_cancelled() || path.contains(['\r', '\n']) || !Path::new(&path).is_absolute()
    {
        return None;
    }
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return None;
    }
    Some(KuduSystemManagedCleanupTarget {
        action,
        subcategory: format!("{label} — {}", path),
        identity: KuduSystemManagedCleanupIdentity::PackageCachePath(path),
    })
}

fn clean_package_cache(
    target: &KuduSystemManagedCleanupTarget,
    cancellation: &CancellationToken,
) -> Result<KuduSystemManagedCleanupOutcome, String> {
    let KuduSystemManagedCleanupIdentity::PackageCachePath(expected_path) = &target.identity else {
        return Err("包管理器清理目标缺少扫描时缓存路径。请重新扫描。".to_owned());
    };
    let probe = run_package_command(target.action, false, cancellation)?;
    if !probe.succeeded() {
        return Err("无法重新确认包管理器缓存位置，请检查命令输出后重新扫描。".to_owned());
    }
    let current_path = probe.stdout.trim().to_owned();
    if !Path::new(&current_path).is_absolute() || !windows_path_equal(&current_path, expected_path)
    {
        return Err("包管理器缓存位置已变化，请重新扫描。".to_owned());
    }
    let cache_metadata = std::fs::symlink_metadata(&current_path)
        .map_err(|_| "包管理器缓存目录已不可用，请重新扫描。".to_owned())?;
    if !cache_metadata.is_dir() || cache_metadata.file_type().is_symlink() {
        return Err("包管理器缓存路径已不再是普通目录，请重新扫描。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("包管理器清理已取消，尚未运行 prune。".to_owned());
    }
    let started = std::time::Instant::now();
    let result = run_package_command(target.action, true, cancellation)?;
    Ok(outcome_from_process(
        target.action,
        result,
        started.elapsed(),
        "包管理器缓存清理完成。",
    ))
}

fn run_package_command(
    action: KuduSystemManagedCleanupAction,
    prune: bool,
    cancellation: &CancellationToken,
) -> Result<crate::ProcessResult, String> {
    let timeout = if prune {
        Duration::from_secs(300)
    } else {
        Duration::from_secs(10)
    };
    let home = home_directory();
    match action {
        KuduSystemManagedCleanupAction::PnpmUnusedPackages => {
            let executable = resolve_path_executable("pnpm")
                .ok_or_else(|| "pnpm 未安装或不在 PATH 中。".to_owned())?;
            run_fixed_cmd(
                &pnpm_command_line(&executable, prune),
                timeout,
                &home,
                cancellation,
            )
        }
        KuduSystemManagedCleanupAction::UvUnusedPackages => {
            let executable = resolve_path_executable("uv")
                .ok_or_else(|| "uv 未安装或不在 PATH 中。".to_owned())?;
            let spec = crate::CommandSpec {
                executable,
                arguments: ["cache", if prune { "prune" } else { "dir" }]
                    .into_iter()
                    .map(OsString::from)
                    .collect(),
                working_directory: Some(home),
                timeout,
                expected_sha256: None,
            };
            run_external(&spec, cancellation)
        }
        _ => Err("该动作不是包管理器缓存清理。".to_owned()),
    }
}

fn discover_docker_build_cache(
    cancellation: &CancellationToken,
) -> Option<KuduSystemManagedCleanupTarget> {
    let executable = resolve_path_executable("docker")?;
    let home = home_directory();
    let context_result = run_spec(
        &executable,
        ["context", "show"],
        Duration::from_secs(10),
        &home,
        cancellation,
    )
    .ok()?;
    if !context_result.succeeded() {
        return None;
    }
    let context = context_result.stdout.trim().to_owned();
    if context.is_empty()
        || context.len() > 128
        || !context
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
    {
        return None;
    }
    let inspect_result = run_spec(
        &executable,
        ["context", "inspect", context.as_str()],
        Duration::from_secs(10),
        &home,
        cancellation,
    )
    .ok()?;
    if !inspect_result.succeeded() {
        return None;
    }
    let inspected = inspect_result.stdout;
    let endpoint = serde_json::from_str::<serde_json::Value>(&inspected)
        .ok()?
        .as_array()?
        .first()?
        .get("Endpoints")?
        .get("docker")?
        .get("Host")?
        .as_str()?
        .to_owned();
    if !local_docker_endpoint(&endpoint) {
        return None;
    }
    let daemon_result = run_spec(
        &executable,
        ["--host", endpoint.as_str(), "info", "--format", "{{.ID}}"],
        Duration::from_secs(10),
        &home,
        cancellation,
    )
    .ok()?;
    if !daemon_result.succeeded() {
        return None;
    }
    let daemon_id = daemon_result.stdout.trim().to_owned();
    if daemon_id.is_empty() || daemon_id.len() > 256 || daemon_id.chars().any(char::is_whitespace) {
        return None;
    }
    Some(KuduSystemManagedCleanupTarget {
        action: KuduSystemManagedCleanupAction::DockerBuildCache,
        subcategory: format!("Docker Build Cache — {context} (7 天未使用；保留 10 GB)"),
        identity: KuduSystemManagedCleanupIdentity::DockerEngine {
            context,
            endpoint,
            daemon_id,
        },
    })
}

fn clean_docker_build_cache(
    target: &KuduSystemManagedCleanupTarget,
    cancellation: &CancellationToken,
) -> Result<KuduSystemManagedCleanupOutcome, String> {
    let KuduSystemManagedCleanupIdentity::DockerEngine {
        context,
        endpoint,
        daemon_id,
    } = &target.identity
    else {
        return Err("Docker 清理目标缺少扫描时 engine 身份。请重新扫描。".to_owned());
    };
    let current = discover_docker_build_cache(cancellation).ok_or_else(|| {
        "无法重新确认本机 Docker engine，请检查 Docker 状态并重新扫描。".to_owned()
    })?;
    if current.identity
        != (KuduSystemManagedCleanupIdentity::DockerEngine {
            context: context.clone(),
            endpoint: endpoint.clone(),
            daemon_id: daemon_id.clone(),
        })
    {
        return Err("Docker context 或 engine 已变化，请重新扫描。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("Docker 缓存清理已取消，尚未运行 prune。".to_owned());
    }
    let executable = resolve_path_executable("docker")
        .ok_or_else(|| "docker 未安装或不在 PATH 中。".to_owned())?;
    let started = std::time::Instant::now();
    let result = run_spec(
        &executable,
        docker_prune_arguments(endpoint),
        Duration::from_secs(300),
        &home_directory(),
        cancellation,
    )?;
    Ok(outcome_from_process(
        target.action,
        result,
        started.elapsed(),
        "Docker build cache 清理完成；Docker 输出负责报告清理结果。",
    ))
}

fn run_fixed_cmd(
    command: &str,
    timeout: Duration,
    working_directory: &Path,
    cancellation: &CancellationToken,
) -> Result<crate::ProcessResult, String> {
    let executable = system_executable("cmd.exe")?;
    let spec = crate::CommandSpec {
        executable,
        arguments: ["/d", "/s", "/c", command]
            .into_iter()
            .map(OsString::from)
            .collect(),
        working_directory: Some(working_directory.to_path_buf()),
        timeout,
        expected_sha256: None,
    };
    run_external(&spec, cancellation)
}

fn run_spec<const N: usize>(
    executable: &Path,
    arguments: [&str; N],
    timeout: Duration,
    working_directory: &Path,
    cancellation: &CancellationToken,
) -> Result<crate::ProcessResult, String> {
    let spec = crate::CommandSpec {
        executable: executable.to_path_buf(),
        arguments: arguments.into_iter().map(OsString::from).collect(),
        working_directory: Some(working_directory.to_path_buf()),
        timeout,
        expected_sha256: None,
    };
    run_external(&spec, cancellation)
}

fn run_external(
    spec: &crate::CommandSpec,
    cancellation: &CancellationToken,
) -> Result<crate::ProcessResult, String> {
    let result = crate::ProcessRunner
        .run(spec, cancellation)
        .map_err(|error| error.to_string())?;
    Ok(result)
}

fn outcome_from_process(
    action: KuduSystemManagedCleanupAction,
    result: crate::ProcessResult,
    elapsed: std::time::Duration,
    success_summary: &str,
) -> KuduSystemManagedCleanupOutcome {
    let summary = if result.succeeded() {
        success_summary.to_owned()
    } else if result.cancelled {
        "清理命令已取消；请检查命令输出中报告的已完成步骤。".to_owned()
    } else if result.timed_out {
        "清理命令超时；请检查工具状态和命令输出。".to_owned()
    } else {
        "清理命令未成功；请检查命令输出和退出码。".to_owned()
    };
    KuduSystemManagedCleanupOutcome {
        action: Some(action),
        success: result.succeeded(),
        exit_code: result.exit_code,
        elapsed_milliseconds: elapsed.as_millis().min(u64::MAX as u128) as u64,
        output: truncate_output(format!("{}\n{}", result.stdout, result.stderr)),
        summary,
    }
}

fn resolve_path_executable(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        for extension in ["exe", "cmd", "bat", "com"] {
            let candidate = directory.join(format!("{name}.{extension}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn system_executable(name: &str) -> Result<PathBuf, String> {
    let executable = system_directory()?.join(name);
    if !executable.is_file() {
        return Err(format!("Windows 系统命令不存在：{}", executable.display()));
    }
    Ok(executable)
}

#[cfg(windows)]
fn system_directory() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err("无法通过 Windows API 获取系统目录。".to_owned());
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

#[cfg(not(windows))]
fn system_directory() -> Result<PathBuf, String> {
    Err("该系统清理命令仅支持 Windows。".to_owned())
}

fn home_directory() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(r"C:\")))
}

fn local_docker_endpoint(endpoint: &str) -> bool {
    !endpoint.chars().any(char::is_whitespace)
        && !endpoint.contains(['\r', '\n'])
        && (endpoint.starts_with("npipe:////./pipe/") || endpoint.starts_with("unix:///"))
}

fn docker_prune_arguments(endpoint: &str) -> [&str; 9] {
    [
        "--host",
        endpoint,
        "builder",
        "prune",
        "--force",
        "--filter",
        "until=168h",
        "--keep-storage",
        "10GB",
    ]
}

fn windows_path_equal(left: &str, right: &str) -> bool {
    left.trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.trim_end_matches(['\\', '/']))
}

fn pnpm_command_line(executable: &Path, prune: bool) -> String {
    let operation = if prune { "prune" } else { "path" };
    format!("\"\"{}\" store {operation}\"", executable.display())
}

impl WindowsKuduSystemManagedCleanup {
    fn clean_windows_components(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<KuduSystemManagedCleanupOutcome, String> {
        let provider = super::WindowsComponentStoreCleanup;
        let started = std::time::Instant::now();
        let analysis = provider
            .analyze_kudu_cancellable(cancellation)
            .map_err(|error| error.to_string())?;
        let mut output = format!(
            "DISM /AnalyzeComponentStore\n退出码：{:?}\n{}\n{}",
            analysis.exit_code, analysis.stdout, analysis.stderr
        );
        if !analysis.succeeded() {
            let summary = if analysis.cancelled {
                "组件存储分析已取消，未运行清理。"
            } else if analysis.timed_out {
                "组件存储分析超时，未运行清理。"
            } else {
                "组件存储分析未成功，未运行清理。"
            };
            return Ok(KuduSystemManagedCleanupOutcome {
                action: Some(KuduSystemManagedCleanupAction::WindowsComponents),
                success: false,
                exit_code: analysis.exit_code,
                elapsed_milliseconds: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
                output: truncate_output(output),
                summary: summary.to_owned(),
            });
        }
        if cancellation.is_cancelled() {
            return Ok(KuduSystemManagedCleanupOutcome {
                action: Some(KuduSystemManagedCleanupAction::WindowsComponents),
                success: false,
                exit_code: None,
                elapsed_milliseconds: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
                output: truncate_output(output),
                summary: "组件存储清理已取消，未运行清理。".to_owned(),
            });
        }
        let cleanup = provider
            .start_kudu_cleanup_cancellable(cancellation)
            .map_err(|error| error.to_string())?;
        output.push_str(&format!(
            "\nDISM /StartComponentCleanup /NoRestart\n退出码：{:?}\n{}\n{}",
            cleanup.exit_code, cleanup.stdout, cleanup.stderr
        ));
        let summary = if cleanup.succeeded() {
            "组件存储分析与清理命令成功完成。"
        } else if cleanup.cancelled {
            "组件存储清理已取消；请检查 DISM 输出了解已完成步骤。"
        } else if cleanup.timed_out {
            "组件存储清理超时；请检查 DISM 输出与系统状态。"
        } else {
            "组件存储清理未成功；请检查 DISM 输出与退出码。"
        };
        Ok(KuduSystemManagedCleanupOutcome {
            action: Some(KuduSystemManagedCleanupAction::WindowsComponents),
            success: cleanup.succeeded(),
            exit_code: cleanup.exit_code,
            elapsed_milliseconds: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
            output: truncate_output(output),
            summary: summary.to_owned(),
        })
    }

    fn clean_delivery_optimization(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<KuduSystemManagedCleanupOutcome, String> {
        let started = std::time::Instant::now();
        let cleanup = app_platform_windows::clean_delivery_optimization_cache(cancellation);
        let elapsed_milliseconds = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        match cleanup {
            Ok(cleanup) => Ok(KuduSystemManagedCleanupOutcome {
                action: Some(KuduSystemManagedCleanupAction::DeliveryOptimization),
                success: !cleanup.cancelled && !cleanup.timed_out,
                exit_code: if cleanup.cancelled || cleanup.timed_out {
                    None
                } else {
                    Some(0)
                },
                elapsed_milliseconds,
                output: truncate_output(format!(
                    "Windows 清理处理器报告可释放 {} 字节，回报已释放 {} 字节。",
                    cleanup.space_available, cleanup.space_freed
                )),
                summary: if cleanup.cancelled {
                    "Delivery Optimization 清理已取消；Windows 处理器保留已完成进度。".to_owned()
                } else if cleanup.timed_out {
                    "Delivery Optimization 清理超时；系统处理器已收到取消请求，已完成部分可能已生效。"
                        .to_owned()
                } else if cleanup.space_available == 0 {
                    "Windows 未发现可清理的 Delivery Optimization 缓存项目。".to_owned()
                } else {
                    "Delivery Optimization 系统清理处理器已完成清理。".to_owned()
                },
            }),
            Err(error) => Ok(KuduSystemManagedCleanupOutcome {
                action: Some(KuduSystemManagedCleanupAction::DeliveryOptimization),
                success: false,
                exit_code: None,
                elapsed_milliseconds,
                output: truncate_output(error.clone()),
                summary: format!("Delivery Optimization 系统清理处理器失败：{error}"),
            }),
        }
    }
}

fn truncate_output(mut output: String) -> String {
    if output.len() > MAX_MANAGED_CLEANUP_OUTPUT_BYTES {
        let mut end = MAX_MANAGED_CLEANUP_OUTPUT_BYTES;
        while !output.is_char_boundary(end) {
            end -= 1;
        }
        output.truncate(end);
        output.push_str("\n[输出已截断]");
    }
    output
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
        docker_prune_arguments, local_docker_endpoint, pnpm_command_line, windows_path_equal,
        KuduSystemManagedCleanupAction,
    };
    use std::path::Path;

    #[test]
    fn output_limit_preserves_utf8_boundaries() {
        let output = super::truncate_output(format!("{}完成", "x".repeat(65_535)));
        assert!(output.is_char_boundary(output.len()));
        assert!(output.ends_with("[输出已截断]"));
        assert!(output.len() <= super::MAX_MANAGED_CLEANUP_OUTPUT_BYTES + 32);
    }

    #[test]
    fn docker_discovery_only_accepts_local_endpoints_and_prune_is_bounded_to_build_cache() {
        assert!(local_docker_endpoint(
            "npipe:////./pipe/dockerDesktopLinuxEngine"
        ));
        assert!(local_docker_endpoint("unix:///var/run/docker.sock"));
        assert!(!local_docker_endpoint("tcp://192.0.2.1:2375"));
        assert!(!local_docker_endpoint("npipe:////./pipe/docker engine"));
        assert_eq!(
            docker_prune_arguments("npipe:////./pipe/docker_engine"),
            [
                "--host",
                "npipe:////./pipe/docker_engine",
                "builder",
                "prune",
                "--force",
                "--filter",
                "until=168h",
                "--keep-storage",
                "10GB"
            ]
        );
    }

    #[test]
    fn package_cache_identity_comparison_ignores_windows_case_and_trailing_separators() {
        assert!(windows_path_equal(
            r"C:\Users\Alice\AppData\Local\pnpm\store\",
            r"c:\users\alice\appdata\local\pnpm\store"
        ));
        assert!(!windows_path_equal(
            r"C:\Users\Alice\AppData\Local\uv",
            r"C:\Users\Alice\AppData\Local\pnpm"
        ));
    }

    #[test]
    fn pnpm_invocation_uses_the_resolved_script_and_fixed_operation() {
        let executable = Path::new(r"C:\Program Files\pnpm\pnpm.cmd");
        assert_eq!(
            pnpm_command_line(executable, false),
            format!("\"\"{}\" store path\"", executable.display())
        );
        assert_eq!(
            pnpm_command_line(executable, true),
            format!("\"\"{}\" store prune\"", executable.display())
        );
    }

    #[test]
    fn the_same_native_cleanup_action_cannot_run_concurrently() {
        let action = KuduSystemManagedCleanupAction::DockerBuildCache;
        let guard = super::acquire_managed_cleanup(action).unwrap();
        assert!(super::acquire_managed_cleanup(action).is_err());
        drop(guard);
        assert!(super::acquire_managed_cleanup(action).is_ok());
    }
}
