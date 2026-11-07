use std::{ffi::OsString, time::Duration};

use app_core::{
    cancellation::CancellationToken,
    win11_debloat::{
        Win11DebloatAppRemovalResult, Win11DebloatAppRemovalStatus,
        WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION,
    },
};

use crate::{find_winget_package_executable, CommandSpec, ProcessRunner};

const MAX_SELECTED_APP_IDS: usize = 141;
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
const UNINSTALL_TIMEOUT: Duration = Duration::from_secs(120);

pub fn list_installed_win11_debloat_winget_ids(
    cancellation: &CancellationToken,
) -> Result<Option<std::collections::BTreeSet<String>>, String> {
    let Some(winget) = find_winget_package_executable() else {
        return Ok(None);
    };
    let execution = run_winget(
        &winget,
        &[
            "list",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
        LIST_TIMEOUT,
        cancellation,
    )
    .map_err(|error| error.to_string())?;
    if execution.timed_out {
        return Err("WinGet 已安装清单查询超时。".to_owned());
    }
    if execution.cancelled || cancellation.is_cancelled() {
        return Err("WinGet 已安装清单查询已取消。".to_owned());
    }
    if !execution.succeeded() {
        return Err(format!(
            "WinGet 已安装清单查询退出码 {:?}：{}",
            execution.exit_code,
            trim_diagnostic(&execution.stdout, &execution.stderr)
        ));
    }
    parse_winget_list_ids(&execution.stdout).map(Some)
}

pub fn remove_selected_win11_debloat_winget_apps(
    app_ids: &[String],
    confirmed: bool,
    confirmation_phrase: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppRemovalResult>, String> {
    if !confirmed || confirmation_phrase != WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION {
        return Err("移除 Win11Debloat WinGet 应用需要勾选确认并输入完整确认短语。".to_owned());
    }
    if app_ids.is_empty() || app_ids.len() > MAX_SELECTED_APP_IDS {
        return Err("所选 WinGet 应用数量必须介于 1 和 141 项之间。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("Win11Debloat WinGet 移除已取消。".to_owned());
    }

    let resources = app_platform_windows::WindowsWin11DebloatCatalog
        .load()
        .map_err(|error| error.to_string())?;
    let mut unique_ids = std::collections::BTreeSet::new();
    for app_id in app_ids {
        if app_id.trim().is_empty()
            || app_id.len() > 256
            || !unique_ids.insert(app_id.to_ascii_lowercase())
        {
            return Err("Win11Debloat WinGet 应用 ID 为空、过长或重复。".to_owned());
        }
        let allowed = resources.apps.apps.iter().any(|app| {
            app.removal_method == "WinGet"
                && app.app_ids.iter().any(|catalog_id| catalog_id == app_id)
        });
        if !allowed {
            return Err(format!(
                "应用 ID {app_id} 不在冻结版 Win11Debloat WinGet 目录中。"
            ));
        }
    }

    let Some(winget) = find_winget_package_executable() else {
        return Ok(app_ids
            .iter()
            .map(|app_id| {
                result(
                    app_id,
                    Win11DebloatAppRemovalStatus::Failed,
                    "未找到 Microsoft App Installer 包中的 WinGet；未搜索 PATH 或自动安装替代程序。",
                )
            })
            .collect());
    };

    remove_apps(&winget, app_ids, cancellation)
}

fn remove_apps(
    winget: &std::path::Path,
    app_ids: &[String],
    cancellation: &CancellationToken,
) -> Result<Vec<Win11DebloatAppRemovalResult>, String> {
    let initial_inventory = query_installed_ids(winget, cancellation)?;
    let mut results = Vec::with_capacity(app_ids.len());
    let mut attempted = Vec::new();
    for (index, app_id) in app_ids.iter().enumerate() {
        if cancellation.is_cancelled() {
            results.extend(app_ids[index..].iter().map(|id| {
                result(
                    id,
                    Win11DebloatAppRemovalStatus::Cancelled,
                    "停止请求生效；未启动此应用的查询或卸载。",
                )
            }));
            break;
        }
        if !initial_inventory.contains(&app_id.to_ascii_lowercase()) {
            results.push(result(
                app_id,
                Win11DebloatAppRemovalStatus::AlreadyAbsent,
                "未找到当前用户范围内精确匹配的 WinGet 应用。",
            ));
            continue;
        }

        let uninstall = run_winget(
            winget,
            &[
                "uninstall",
                "--id",
                app_id,
                "--exact",
                "--scope",
                "user",
                "--accept-source-agreements",
                "--disable-interactivity",
            ],
            UNINSTALL_TIMEOUT,
            cancellation,
        );
        let cancelled = cancellation.is_cancelled()
            || uninstall
                .as_ref()
                .is_ok_and(|execution| execution.cancelled);
        let diagnostic = match &uninstall {
            Ok(execution) if execution.timed_out => {
                "WinGet 卸载命令超时；已继续查询实际安装状态。".to_owned()
            }
            Ok(execution) if execution.cancelled => format!(
                "停止 WinGet 请求已发送；第三方卸载器可能仍在运行。{}",
                summarize_process_result(Some(execution))
            ),
            Ok(execution) if execution.exit_code != Some(0) => format!(
                "WinGet 卸载退出码 {:?}；以复查状态为准。{}",
                execution.exit_code,
                summarize_process_result(Some(execution))
            ),
            Ok(execution) => format!(
                "WinGet 卸载命令已结束；以复查状态为准。{}",
                summarize_process_result(Some(execution))
            ),
            Err(error) => format!("WinGet 卸载命令启动失败；以复查状态为准：{error}"),
        };
        attempted.push((app_id.clone(), diagnostic, cancelled));
        if cancelled {
            results.extend(app_ids[index + 1..].iter().map(|id| {
                result(
                    id,
                    Win11DebloatAppRemovalStatus::Cancelled,
                    "停止请求生效；未启动此应用的查询或卸载。",
                )
            }));
            break;
        }
    }

    let verification_cancellation = if cancellation.is_cancelled() {
        CancellationToken::default()
    } else {
        cancellation.clone()
    };
    let final_inventory = query_installed_ids(winget, &verification_cancellation);
    for (app_id, diagnostic, was_cancelled) in attempted {
        let (status, message) = match &final_inventory {
            Ok(installed_ids) if !installed_ids.contains(&app_id.to_ascii_lowercase()) => (
                Win11DebloatAppRemovalStatus::Removed,
                format!("已通过 WinGet 安装清单复核为已移除。{diagnostic}"),
            ),
            Ok(_) if was_cancelled => (
                Win11DebloatAppRemovalStatus::Cancelled,
                format!("复核时应用仍安装；停止请求期间结果未完成。{diagnostic}"),
            ),
            Ok(_) => (
                Win11DebloatAppRemovalStatus::Failed,
                format!("复核后应用仍安装。{diagnostic}"),
            ),
            Err(error) if was_cancelled => (
                Win11DebloatAppRemovalStatus::Cancelled,
                format!("卸载后状态无法核实：{error}。{diagnostic}"),
            ),
            Err(error) => (
                Win11DebloatAppRemovalStatus::Failed,
                format!("卸载后无法可靠核实应用状态：{error}。{diagnostic}"),
            ),
        };
        results.push(result(&app_id, status, &message));
    }
    results.sort_by_key(|entry| {
        app_ids
            .iter()
            .position(|app_id| app_id.eq_ignore_ascii_case(&entry.app_id))
            .unwrap_or(usize::MAX)
    });
    Ok(results)
}

fn query_installed_ids(
    winget: &std::path::Path,
    cancellation: &CancellationToken,
) -> Result<std::collections::BTreeSet<String>, String> {
    let execution = run_winget(
        winget,
        &[
            "list",
            "--scope",
            "user",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
        LIST_TIMEOUT,
        cancellation,
    )
    .map_err(|error| error.to_string())?;
    if execution.timed_out {
        return Err("WinGet 清单查询超时。".to_owned());
    }
    if execution.cancelled {
        return Err("WinGet 清单查询已取消。".to_owned());
    }
    if !execution.succeeded() {
        return Err(format!(
            "WinGet 清单查询退出码 {:?}：{}",
            execution.exit_code,
            trim_diagnostic(&execution.stdout, &execution.stderr)
        ));
    }
    parse_winget_list_ids(&execution.stdout)
}

fn run_winget(
    executable: &std::path::Path,
    arguments: &[&str],
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<crate::ProcessResult, app_core::error::AppError> {
    ProcessRunner.run(
        &CommandSpec {
            executable: executable.to_path_buf(),
            arguments: arguments.iter().map(OsString::from).collect(),
            working_directory: None,
            timeout,
            expected_sha256: None,
        },
        cancellation,
    )
}

fn parse_winget_list_ids(output: &str) -> Result<std::collections::BTreeSet<String>, String> {
    let lines = output.lines().collect::<Vec<_>>();
    let separator = lines
        .iter()
        .position(|line| is_table_separator(line))
        .ok_or_else(|| "WinGet 清单响应缺少表格分隔行，不能判定已安装状态。".to_owned())?;
    let mut ids = std::collections::BTreeSet::new();
    for line in lines.iter().skip(separator + 1) {
        let fields = split_table_columns(line);
        if fields.len() >= 2 {
            ids.insert(fields[1].to_ascii_lowercase());
        }
    }
    Ok(ids)
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3 && trimmed.bytes().all(|byte| byte == b'-')
}

fn split_table_columns(line: &str) -> Vec<&str> {
    let mut columns = Vec::new();
    let mut start = 0;
    let mut run_start = None;
    let mut run_length = 0;
    for (index, character) in line.char_indices() {
        if character.is_whitespace() {
            if run_length == 0 {
                run_start = Some(index);
            }
            run_length += character.len_utf8();
        } else {
            if run_length >= 2 {
                if let Some(split) = run_start {
                    let value = line[start..split].trim();
                    if !value.is_empty() {
                        columns.push(value);
                    }
                    start = index;
                }
            }
            run_start = None;
            run_length = 0;
        }
    }
    let value = line[start..].trim();
    if !value.is_empty() {
        columns.push(value);
    }
    columns
}

fn trim_diagnostic(stdout: &str, stderr: &str) -> String {
    let text = [stdout.trim(), stderr.trim()]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let mut bounded = text.chars().take(2000).collect::<String>();
    if text.chars().count() > 2000 {
        bounded.push('…');
    }
    bounded
}

fn summarize_process_result(result: Option<&crate::ProcessResult>) -> String {
    match result {
        Some(result) => format!(
            "退出码 {:?}；输出：{}",
            result.exit_code,
            trim_diagnostic(&result.stdout, &result.stderr)
        ),
        None => "命令结果不可用。".to_owned(),
    }
}

fn result(
    app_id: &str,
    status: Win11DebloatAppRemovalStatus,
    message: &str,
) -> Win11DebloatAppRemovalResult {
    Win11DebloatAppRemovalResult {
        app_id: app_id.to_owned(),
        removed_packages: usize::from(status == Win11DebloatAppRemovalStatus::Removed),
        status,
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        parse_winget_list_ids, remove_selected_win11_debloat_winget_apps, CancellationToken,
        WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION,
    };

    #[test]
    fn parses_exact_ids_from_aligned_winget_table_rows() {
        let output = "\nName                  Id                  Version\n--------------------------------------------------\nMicrosoft Edge        Microsoft.Edge      120.0\n";
        let ids = parse_winget_list_ids(output).expect("table parsed");
        assert!(ids.contains("microsoft.edge"));
        assert!(!ids.contains("microsoft.edgedev"));
    }

    #[test]
    fn refuses_malformed_winget_inventory_instead_of_guessing_absent() {
        assert!(parse_winget_list_ids("No installed package found").is_err());
    }

    #[test]
    fn requires_confirmation_before_winget_catalog_or_process_access() {
        let error = remove_selected_win11_debloat_winget_apps(
            &["Microsoft.Copilot".to_owned()],
            false,
            WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("missing checkbox must block execution");
        assert!(error.contains("勾选确认"));
    }

    #[test]
    fn rejects_empty_winget_selection_after_confirmation() {
        let error = remove_selected_win11_debloat_winget_apps(
            &[],
            true,
            WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION,
            &CancellationToken::default(),
        )
        .expect_err("empty selection must be rejected");
        assert!(error.contains("1 和 141"));
    }
}
