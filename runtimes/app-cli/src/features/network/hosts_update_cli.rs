use app_core::cancellation::CancellationToken;
use app_core::hosts_update::{HostsMapping, HostsUpdateProvider};
use app_platform_windows::{
    preview_hosts_update_from_entries, sha256_bytes, validate_hosts_update_request_path,
    validate_hosts_update_result_path, write_hosts_update_failure_report, WindowsHostsUpdater,
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_REQUEST_BYTES: u64 = 8 * 1024 * 1024;

struct CompatibilityResult {
    status: &'static str,
    message: String,
    backup_path: String,
    report_path: String,
    applied_count: usize,
    conflict_count: usize,
}

pub fn run(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    validate_parameters(params)?;
    let request_path = required_value(params, "RequestPath")?;
    let request_hash = required_value(params, "RequestHash")?;
    if !is_sha256(request_hash) {
        return Err((2, "-RequestHash 必须是 64 位十六进制 SHA-256。".to_owned()));
    }

    let tool_root = locate_tool_root().map_err(|error| (2, error))?;
    let request_path = validate_hosts_update_request_path(&tool_root, Path::new(request_path))
        .map_err(|error| (2, error.to_string()))?;
    let result_path = request_path.with_file_name("request.json.result.json");
    validate_result_path(&result_path).map_err(|error| (2, error))?;

    let execution = execute(&request_path, request_hash);
    let result = match execution {
        Ok(outcome) => CompatibilityResult {
            status: outcome.status.as_str(),
            message: outcome.message,
            backup_path: outcome.backup_path,
            report_path: outcome.report_path,
            applied_count: outcome.applied_count,
            conflict_count: outcome.conflict_count,
        },
        Err((exit_code, message, preview_counts)) => {
            let (message, report_path) =
                match write_hosts_update_failure_report(&tool_root, &message) {
                    Ok(report_path) => (message.clone(), report_path),
                    Err(error) => (
                        format!("{message}；操作报告写入失败：{error}"),
                        String::new(),
                    ),
                };
            let result = CompatibilityResult {
                status: "Failure",
                message: message.clone(),
                backup_path: String::new(),
                report_path,
                applied_count: preview_counts.map_or(0, |counts| counts.0),
                conflict_count: preview_counts.map_or(0, |counts| counts.1),
            };
            write_result(&result_path, &result).map_err(|error| (1, error))?;
            return Err((exit_code, message));
        }
    };
    write_result(&result_path, &result).map_err(|error| (1, error))?;
    println!("{}", result.message);
    println!("Hosts 更新结果：{}", result.status);
    if !result.backup_path.is_empty() {
        println!("原始备份：{}", result.backup_path);
    }
    if !result.report_path.is_empty() {
        println!("操作报告：{}", result.report_path);
    }
    Ok(())
}

fn execute(
    request_path: &Path,
    expected_request_hash: &str,
) -> Result<app_core::hosts_update::HostsUpdateOutcome, (u8, String, Option<(usize, usize)>)> {
    let metadata = fs::metadata(request_path)
        .map_err(|error| (1, format!("读取 Hosts 更新请求属性失败：{error}"), None))?;
    if metadata.len() > MAX_REQUEST_BYTES {
        return Err((1, "Hosts 更新请求文件超过 8 MiB。".to_owned(), None));
    }
    let file = File::open(request_path)
        .map_err(|error| (1, format!("读取 Hosts 更新请求失败：{error}"), None))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_REQUEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| (1, format!("读取 Hosts 更新请求失败：{error}"), None))?;
    if bytes.len() as u64 > MAX_REQUEST_BYTES {
        return Err((1, "Hosts 更新请求文件超过 8 MiB。".to_owned(), None));
    }
    let actual_request_hash = sha256_bytes(&bytes).map_err(|error| (1, error.to_string(), None))?;
    if !actual_request_hash.eq_ignore_ascii_case(expected_request_hash) {
        return Err((1, "Hosts 更新预览快照已变化，请重新预览。".to_owned(), None));
    }
    let request: Value = serde_json::from_slice(&bytes)
        .map_err(|error| (1, format!("Hosts 更新请求 JSON 无效：{error}"), None))?;
    let object = request
        .as_object()
        .ok_or_else(|| (1, "Hosts 更新请求必须是 JSON 对象。".to_owned(), None))?;
    let hosts_hash = required_json_string(object, "HostsHash").map_err(|error| (1, error, None))?;
    let result_hash =
        required_json_string(object, "ResultHash").map_err(|error| (1, error, None))?;
    if !is_sha256(hosts_hash) || !is_sha256(result_hash) {
        return Err((1, "Hosts 更新请求摘要格式无效。".to_owned(), None));
    }
    let entries = read_entries(object).map_err(|error| (1, error, None))?;
    let preview = preview_hosts_update_from_entries("兼容请求", &entries)
        .map_err(|error| (1, error.to_string(), None))?;
    if !preview.original_hash.eq_ignore_ascii_case(hosts_hash) {
        return Err((
            1,
            "系统 Hosts 已在预览后变化，请重新预览。".to_owned(),
            Some((preview.applied.len(), preview.conflicts.len())),
        ));
    }
    if !preview.result_hash.eq_ignore_ascii_case(result_hash) {
        return Err((
            1,
            "Hosts 更新内容与预览不一致，请重新预览。".to_owned(),
            Some((preview.applied.len(), preview.conflicts.len())),
        ));
    }
    if preview.applied.is_empty() {
        return Err((
            1,
            "来源条目均与现有 Hosts 冲突，没有可应用的映射。".to_owned(),
            Some((0, preview.conflicts.len())),
        ));
    }
    let counts = (preview.applied.len(), preview.conflicts.len());
    WindowsHostsUpdater
        .apply(&preview, &CancellationToken::default())
        .map_err(|error| (1, error.to_string(), Some(counts)))
}

fn read_entries(object: &Map<String, Value>) -> Result<Vec<HostsMapping>, String> {
    let entries = get_case_insensitive(object, "Entries")
        .and_then(Value::as_array)
        .ok_or_else(|| "Hosts 更新请求缺少 Entries 数组。".to_owned())?;
    if entries.is_empty() || entries.len() > 5_000 {
        return Err("Hosts 更新请求条目数量无效。".to_owned());
    }
    entries
        .iter()
        .map(|entry| {
            let entry = entry
                .as_object()
                .ok_or_else(|| "Hosts 更新请求条目格式无效。".to_owned())?;
            let address = required_json_string(entry, "Address")?;
            let hostname = required_json_string(entry, "Hostname")?;
            Ok(HostsMapping {
                address: address.to_owned(),
                hostname: hostname.to_owned(),
            })
        })
        .collect()
}

fn required_json_string<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    get_case_insensitive(object, key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Hosts 更新请求缺少有效的 {key} 字段。"))
}

fn get_case_insensitive<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
}

fn validate_parameters(params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    for name in params.keys() {
        if !name.eq_ignore_ascii_case("RequestPath") && !name.eq_ignore_ascii_case("RequestHash") {
            return Err((2, format!("ApplyHostsUpdate 不支持参数 -{name}。")));
        }
    }
    for name in ["RequestPath", "RequestHash"] {
        let count = params
            .keys()
            .filter(|actual| actual.eq_ignore_ascii_case(name))
            .count();
        if count != 1 {
            return Err((2, format!("ApplyHostsUpdate 需要且只能指定一次 -{name}。")));
        }
    }
    Ok(())
}

fn required_value<'a>(
    params: &'a BTreeMap<String, Option<String>>,
    name: &str,
) -> Result<&'a str, (u8, String)> {
    params
        .iter()
        .find(|(actual, _)| actual.eq_ignore_ascii_case(name))
        .and_then(|(_, value)| value.as_deref())
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| (2, format!("ApplyHostsUpdate 需要非空 -{name}。")))
}

fn validate_result_path(path: &Path) -> Result<(), String> {
    validate_hosts_update_result_path(path).map_err(|error| error.to_string())
}

fn write_result(path: &Path, result: &CompatibilityResult) -> Result<(), String> {
    validate_result_path(path)?;
    let json = serde_json::json!({
        "Status": result.status,
        "Message": result.message,
        "BackupPath": result.backup_path,
        "ReportPath": result.report_path,
        "AppliedCount": result.applied_count,
        "ConflictCount": result.conflict_count,
    });
    let json = serde_json::to_vec_pretty(&json)
        .map_err(|error| format!("序列化 Hosts 更新结果失败：{error}"))?;
    fs::write(path, json).map_err(|error| format!("写入 Hosts 更新结果失败：{error}"))
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn locate_tool_root() -> Result<PathBuf, String> {
    if let Some(root) = std::env::var_os("ANTI_DEFENDER_PROJECT_ROOT") {
        let root = PathBuf::from(root);
        return fs::canonicalize(&root)
            .map_err(|error| format!("项目目录无法访问：{}；{error}", root.display()));
    }
    let executable =
        std::env::current_exe().map_err(|error| format!("读取程序路径失败：{error}"))?;
    executable
        .ancestors()
        .find(|path| path.join("configs").is_dir() || path.join("config").is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| "无法从 Rust CLI 定位 AntiDefender 项目目录。".to_owned())
}
