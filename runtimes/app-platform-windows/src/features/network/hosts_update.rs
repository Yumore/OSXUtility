use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::hosts_backup::{self, Kind};
use app_core::hosts_update::{
    parse_hosts_source, plan_hosts_update, HostsMapping, HostsUpdateOutcome, HostsUpdatePreview,
    HostsUpdateProvider, HostsUpdateStatus, MAX_HOST_ENTRIES, MAX_SOURCE_BYTES,
};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use url::Url;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Storage::FileSystem::{
    GetFileAttributesW, ReplaceFileW, SetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAGS_AND_ATTRIBUTES, INVALID_FILE_ATTRIBUTES, REPLACE_FILE_FLAGS,
};
use windows::Win32::UI::Shell::IsUserAnAdmin;

const MAX_URL_LENGTH: usize = 2048;
const MAX_REDIRECTS: usize = 3;
const DEFAULT_HTTPS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const DEFAULT_HTTP_USER_AGENT: &str = "AntiDefender/1.0";
const KUDU_YARA_RULES_URL: &str = "https://cloud.usekudu.com/api/yara-rules";

pub struct WindowsHostsUpdater;

pub fn validate_hosts_update_request_path(
    tool_root: &Path,
    request_path: &Path,
) -> Result<PathBuf, AppError> {
    let root = fs::canonicalize(tool_root)
        .map_err(|error| AppError::new(format!("规范化项目目录失败：{error}")))?;
    let downloads = root.join("downloads");
    reject_request_reparse_point(&downloads, "downloads 目录")?;
    let downloads = fs::canonicalize(&downloads)
        .map_err(|error| AppError::new(format!("读取 downloads 目录失败：{error}")))?;

    let absolute_request = if request_path.is_absolute() {
        request_path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| AppError::new(format!("读取当前目录失败：{error}")))?
            .join(request_path)
    };
    let request_directory = absolute_request
        .parent()
        .ok_or_else(|| AppError::new("Hosts 更新请求路径缺少父目录。"))?;
    let directory_name = request_directory
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::new("Hosts 更新请求目录名称无效。"))?;
    let prefix = "HostsUpdate-";
    let guid = directory_name
        .get(prefix.len()..)
        .filter(|_| {
            directory_name
                .get(..prefix.len())
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(prefix))
        })
        .ok_or_else(|| AppError::new("Hosts 更新请求目录名称无效。"))?;
    if guid.len() != 32 || !guid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(AppError::new("Hosts 更新请求目录名称无效。"));
    }
    let filename = absolute_request
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::new("Hosts 更新请求文件名无效。"))?;
    if !filename.eq_ignore_ascii_case("request.json") {
        return Err(AppError::new("Hosts 更新请求文件名必须为 request.json。"));
    }

    reject_request_reparse_point(request_directory, "Hosts 更新请求目录")?;
    reject_request_reparse_point(&absolute_request, "Hosts 更新请求文件")?;
    let canonical_directory = fs::canonicalize(request_directory)
        .map_err(|error| AppError::new(format!("读取 Hosts 更新请求目录失败：{error}")))?;
    let canonical_file = fs::canonicalize(&absolute_request)
        .map_err(|error| AppError::new(format!("读取 Hosts 更新请求文件失败：{error}")))?;
    if !paths_equal(
        canonical_directory.parent().unwrap_or(Path::new("")),
        &downloads,
    ) || !paths_equal(
        canonical_file.parent().unwrap_or(Path::new("")),
        &canonical_directory,
    ) {
        return Err(AppError::new(
            "Hosts 更新请求必须位于 downloads/HostsUpdate-{GUID}/request.json。",
        ));
    }
    let metadata = fs::metadata(&canonical_file)
        .map_err(|error| AppError::new(format!("读取 Hosts 更新请求属性失败：{error}")))?;
    if !metadata.is_file() {
        return Err(AppError::new("Hosts 更新请求必须是普通文件。"));
    }
    Ok(canonical_file)
}

pub fn write_hosts_update_failure_report(
    tool_root: &Path,
    message: &str,
) -> Result<String, AppError> {
    let date = timestamp();
    let report_dir = tool_root.join("reports").join(&date[..8]);
    fs::create_dir_all(&report_dir)
        .map_err(|error| AppError::new(format!("创建 Hosts 报告目录失败：{error}")))?;
    let report = report_dir.join(format!("HostsUpdate-{date}-{}.log", simple_guid()));
    let safe_message = message.replace(['\r', '\n'], " ");
    fs::write(
        &report,
        format!("Status=Failure\r\nMessage={safe_message}\r\n"),
    )
    .map_err(|error| AppError::new(format!("写入 Hosts 操作报告失败：{error}")))?;
    Ok(report.display().to_string())
}

pub fn validate_hosts_update_result_path(path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            reject_request_reparse_point(path, "Hosts 更新结果文件")?;
            if !metadata.is_file() {
                return Err(AppError::new("Hosts 更新结果路径不是普通文件。"));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(AppError::new(format!(
                "读取 Hosts 更新结果文件属性失败：{error}"
            )))
        }
    }
    Ok(())
}

pub fn read_local_hosts_file() -> Result<(String, String), AppError> {
    let path = system_hosts_path()?;
    reject_reparse_point(&path)?;
    let size = fs::metadata(&path)
        .map_err(|error| AppError::new(format!("读取系统 Hosts 文件属性失败：{error}")))?
        .len();
    if size > MAX_SOURCE_BYTES as u64 {
        return Err(AppError::new("本机 Hosts 文件超过 1 MiB，已停止读取。"));
    }
    let bytes = fs::read(&path)
        .map_err(|error| AppError::new(format!("读取系统 Hosts 文件失败：{error}")))?;
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(AppError::new("本机 Hosts 文件超过 1 MiB，已停止读取。"));
    }
    let document = decode_hosts(&bytes)?;
    Ok((path.display().to_string(), document.text))
}

pub fn preview_hosts_update_from_entries(
    source_label: &str,
    entries: &[HostsMapping],
) -> Result<HostsUpdatePreview, AppError> {
    if entries.is_empty() || entries.len() > MAX_HOST_ENTRIES {
        return Err(AppError::new("Hosts 更新请求条目数量无效。"));
    }
    let source_text = entries
        .iter()
        .map(|entry| format!("{} {}", entry.address, entry.hostname))
        .collect::<Vec<_>>()
        .join("\n");
    if source_text.len() > MAX_SOURCE_BYTES {
        return Err(AppError::new("Hosts 更新请求超过 1 MiB。"));
    }
    let parsed_entries = parse_hosts_source(source_text.as_bytes(), &source_text)?;
    if parsed_entries.len() != entries.len() {
        return Err(AppError::new("Hosts 更新请求包含重复映射。"));
    }

    let hosts_path = system_hosts_path()?;
    reject_reparse_point(&hosts_path)?;
    let original_bytes = fs::read(&hosts_path)
        .map_err(|error| AppError::new(format!("读取系统 Hosts 文件失败：{error}")))?;
    if original_bytes.len() > MAX_SOURCE_BYTES {
        return Err(AppError::new("本机 Hosts 文件超过 1 MiB，已停止读取。"));
    }
    let document = recoverable_document(&original_bytes)?;
    let plan = plan_hosts_update(&document.text, &parsed_entries)?;
    let result_bytes = document.encode(&plan.result_text)?;
    recoverable_document(&result_bytes)?;
    Ok(HostsUpdatePreview {
        source_label: source_label.to_owned(),
        hosts_path: hosts_path.display().to_string(),
        original_hash: crate::sha256_bytes(&original_bytes)?,
        result_hash: crate::sha256_bytes(&result_bytes)?,
        source_hash: crate::sha256_bytes(source_text.as_bytes())?,
        source_entries: parsed_entries,
        result_bytes,
        applied: plan.applied,
        conflicts: plan.conflicts,
        replaced: plan.replaced,
    })
}

/// Download the fixed Kudu YARA bundle endpoint without following redirects.
/// The caller still must validate the bundle and compile it before activation.
pub fn download_kudu_yara_rule_bundle(
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, AppError> {
    match download_kudu_yara_rule_bundle_with_version(cancellation, None)? {
        KuduYaraRuleBundleDownload::Body(payload) => Ok(payload),
        KuduYaraRuleBundleDownload::NotModified => Err(AppError::new(
            "Kudu YARA 规则来源在未发送版本条件时返回了 HTTP 304。",
        )),
    }
}

#[derive(Debug)]
pub enum KuduYaraRuleBundleDownload {
    NotModified,
    Body(Vec<u8>),
}

/// Download the fixed Kudu YARA endpoint, optionally asking the server to
/// return HTTP 304 when the supplied validated cache version is still current.
pub fn download_kudu_yara_rule_bundle_with_version(
    cancellation: &CancellationToken,
    current_version: Option<&str>,
) -> Result<KuduYaraRuleBundleDownload, AppError> {
    let url = validate_https_url(KUDU_YARA_RULES_URL)?;
    if url.host_str() != Some("cloud.usekudu.com") || url.path() != "/api/yara-rules" {
        return Err(AppError::new("Kudu YARA 规则来源与固定地址不匹配。"));
    }
    let mut request_headers = "Accept: application/json\r\n"
        .encode_utf16()
        .collect::<Vec<_>>();
    if let Some(version) = current_version {
        if version.is_empty()
            || version.encode_utf16().count() > 100
            || version.chars().any(char::is_control)
        {
            return Err(AppError::new("Kudu YARA 当前缓存版本无效。"));
        }
        request_headers.extend(format!("X-Kudu-Rules-Version: {version}\r\n").encode_utf16());
    }
    let started = std::time::Instant::now();
    let mut payload = Vec::new();
    let (status, _) = http_get(
        &url,
        cancellation,
        started,
        app_core::kudu_malware_rules::MAX_RULE_BUNDLE_BYTES,
        "Kudu YARA 规则",
        std::time::Duration::from_secs(60),
        DEFAULT_HTTP_USER_AGENT,
        Some(&request_headers),
        &mut |chunk| {
            payload.extend_from_slice(chunk);
            Ok(())
        },
    )
    .map_err(|error| {
        if cancellation.is_cancelled() {
            AppError::new("Kudu YARA 规则更新已取消；活动规则缓存未切换。")
        } else {
            error
        }
    })?;
    if status == 304 {
        return if current_version.is_some() {
            Ok(KuduYaraRuleBundleDownload::NotModified)
        } else {
            Err(AppError::new(
                "Kudu YARA 规则来源在未发送版本条件时返回了 HTTP 304。",
            ))
        };
    }
    if !(200..300).contains(&status) {
        return Err(AppError::new(format!(
            "Kudu YARA 规则来源返回 HTTP {status}；已拒绝重定向或非成功响应。"
        )));
    }
    Ok(KuduYaraRuleBundleDownload::Body(payload))
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("Hosts 更新已取消。"))
    } else {
        Ok(())
    }
}

fn check_download_cancelled(
    cancellation: &CancellationToken,
    source_label: &str,
) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new(format!("{source_label}下载已取消。")))
    } else {
        Ok(())
    }
}

impl HostsUpdateProvider for WindowsHostsUpdater {
    fn preview(
        &self,
        source_label: &str,
        source_url: &str,
        cancellation: &CancellationToken,
    ) -> Result<HostsUpdatePreview, AppError> {
        check_cancelled(cancellation)?;
        let body = download_hosts(source_url, cancellation)?;
        let text = std::str::from_utf8(&body)
            .map_err(|_| AppError::new("Hosts 来源必须是有效 UTF-8 文本。"))?;
        let entries = parse_hosts_source(&body, text)?;
        let hosts_path = system_hosts_path()?;
        reject_reparse_point(&hosts_path)?;
        let original_bytes = fs::read(&hosts_path)
            .map_err(|error| AppError::new(format!("读取系统 Hosts 文件失败：{error}")))?;
        let document = recoverable_document(&original_bytes)?;
        let plan = plan_hosts_update(&document.text, &entries)?;
        let result_bytes = document.encode(&plan.result_text)?;
        recoverable_document(&result_bytes)?;
        Ok(HostsUpdatePreview {
            source_label: source_label.to_owned(),
            hosts_path: hosts_path.display().to_string(),
            original_hash: crate::sha256_bytes(&original_bytes)?,
            result_hash: crate::sha256_bytes(&result_bytes)?,
            source_hash: crate::sha256_bytes(&body)?,
            source_entries: entries,
            result_bytes,
            applied: plan.applied,
            conflicts: plan.conflicts,
            replaced: plan.replaced,
        })
    }

    fn apply(
        &self,
        preview: &HostsUpdatePreview,
        cancellation: &CancellationToken,
    ) -> Result<HostsUpdateOutcome, AppError> {
        check_cancelled(cancellation)?;
        if unsafe { !IsUserAnAdmin().as_bool() } {
            return Err(AppError::new(
                "写入系统 Hosts 需要管理员权限，请以管理员身份重新运行主程序。",
            ));
        }
        let hosts_path = PathBuf::from(&preview.hosts_path);
        if hosts_path != system_hosts_path()? {
            return Err(AppError::new(
                "预览中的系统 Hosts 路径已失效，请重新生成预览。",
            ));
        }
        reject_reparse_point(&hosts_path)?;
        let original_bytes = fs::read(&hosts_path)
            .map_err(|error| AppError::new(format!("读取系统 Hosts 文件失败：{error}")))?;
        if crate::sha256_bytes(&original_bytes)? != preview.original_hash {
            return Err(AppError::new(
                "Hosts 文件在预览后发生变化，请重新生成预览。",
            ));
        }
        if crate::sha256_bytes(&preview.result_bytes)? != preview.result_hash {
            return Err(AppError::new("预览数据校验失败，已停止写入。"));
        }
        let current_document = decode_hosts(&original_bytes)?;
        let current_plan = plan_hosts_update(&current_document.text, &preview.source_entries)?;
        if current_document.encode(&current_plan.result_text)? != preview.result_bytes
            || current_plan.applied != preview.applied
            || current_plan.conflicts != preview.conflicts
            || current_plan.replaced != preview.replaced
        {
            return Err(AppError::new(
                "预览内容与当前 Hosts 文件或来源映射不一致，请重新生成预览。",
            ));
        }
        check_cancelled(cancellation)?;
        let root = locate_tool_root()?;
        let (backup_path, status, message) = replace_checked(
            &original_bytes,
            &preview.result_bytes,
            Kind::Update,
            cancellation,
        )?;
        let (status, message, report_path) =
            match write_report(&root, preview, &backup_path, status, &message) {
                Ok(path) => (status, message, path.display().to_string()),
                Err(error) => (
                    HostsUpdateStatus::PartialSuccess,
                    format!("{message} 操作已完成，但日志报告写入失败：{error}"),
                    String::new(),
                ),
            };
        Ok(HostsUpdateOutcome {
            status,
            message,
            backup_path: backup_path.display().to_string(),
            report_path,
            applied_count: preview.applied.len(),
            conflict_count: preview.conflicts.len(),
        })
    }
}

pub fn hosts_backup_directory() -> Result<PathBuf, AppError> {
    Ok(locate_tool_root()?
        .join("runtimes")
        .join("backups")
        .join("hosts"))
}

pub fn hosts_system_file() -> Result<PathBuf, AppError> {
    let path = system_hosts_path()?;
    reject_reparse_point(&path)?;
    Ok(path)
}

fn recoverable_document(bytes: &[u8]) -> Result<HostsDocument, AppError> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(AppError::new("Hosts 文件超过 1 MiB，无法安全恢复。"));
    }
    let document = decode_hosts(bytes)?;
    hosts_backup::validate(&document.text)
        .map_err(|e| AppError::new(format!("Hosts 无法安全恢复，请先手动备份并修正内容。{e}")))?;
    Ok(document)
}

pub fn decode_hosts_backup(bytes: &[u8]) -> Result<String, AppError> {
    Ok(decode_hosts(bytes)?.text)
}

pub fn restore_hosts_backup(
    name: &str,
    original: &[u8],
    expected: &[u8],
) -> Result<String, AppError> {
    let bytes = hosts_backup::load(&hosts_backup_directory()?, name).map_err(AppError::new)?;
    if bytes != expected || bytes == original || bytes.is_empty() {
        return Err(AppError::new("备份或当前 Hosts 内容已变化，请重新预览。"));
    }
    decode_hosts(&bytes)?;
    let (backup, _, message) = replace_checked(
        original,
        &bytes,
        Kind::Restore,
        &CancellationToken::default(),
    )?;
    Ok(format!("{message} Backup: {}", backup.display()))
}

fn replace_checked(
    original_bytes: &[u8],
    bytes: &[u8],
    kind: Kind,
    cancellation: &CancellationToken,
) -> Result<(PathBuf, HostsUpdateStatus, String), AppError> {
    if unsafe { !IsUserAnAdmin().as_bool() } {
        return Err(AppError::new(
            "写入系统 Hosts 需要管理员权限，请以管理员身份重新运行主程序。",
        ));
    }
    let hosts_path = hosts_system_file()?;
    recoverable_document(original_bytes)?;
    recoverable_document(bytes)?;
    let original_attributes = get_file_attributes(&hosts_path)?;
    let original_hash = crate::sha256_bytes(original_bytes)?;
    let result_hash = crate::sha256_bytes(bytes)?;
    verify_file_hash(&hosts_path, &original_hash)?;
    let backup_path = hosts_backup::save(&hosts_backup_directory()?, kind, original_bytes)
        .map_err(AppError::new)?;
    let parent = hosts_path
        .parent()
        .ok_or_else(|| AppError::new("系统 Hosts 路径无父目录。"))?;
    let temp_path = parent.join(format!("hosts.antidefender-{}.tmp", simple_guid()));
    write_new_file(&temp_path, bytes)?;
    let prepare = || {
        verify_file_hash(&temp_path, &result_hash)?;
        reject_reparse_point(&hosts_path)?;
        verify_file_hash(&hosts_path, &original_hash)?;
        check_cancelled(cancellation)
    };
    if let Err(error) = prepare() {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    let replace_result = replace_file(&hosts_path, &temp_path);
    if let Err(error) = replace_result {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    let verify_result = set_file_attributes(&hosts_path, original_attributes)
        .and_then(|_| verify_file_hash(&hosts_path, &result_hash));
    if let Err(verify_error) = verify_result {
        let rollback_path =
            parent.join(format!("hosts.antidefender-rollback-{}.tmp", simple_guid()));
        let rollback = write_new_file(&rollback_path, original_bytes)
            .and_then(|_| replace_file(&hosts_path, &rollback_path))
            .and_then(|_| set_file_attributes(&hosts_path, original_attributes))
            .and_then(|_| verify_file_hash(&hosts_path, &original_hash));
        let detail = match rollback {
            Ok(()) => "原始 Hosts 内容已恢复。".to_owned(),
            Err(error) => format!(
                "自动恢复失败：{error}。原始备份：{}。",
                backup_path.display()
            ),
        };
        return Err(AppError::new(format!(
            "写入后校验失败：{verify_error}。{detail}"
        )));
    }

    let ipconfig = system_ipconfig_path()?;
    let dns_result = crate::run_hidden_output(Command::new(&ipconfig).arg("/flushdns"), &ipconfig);
    let (status, message) = match dns_result {
        Ok(output) if output.status.success() => (
            HostsUpdateStatus::Success,
            "Hosts 已更新，DNS 缓存已刷新。".to_owned(),
        ),
        Ok(output) => (
            HostsUpdateStatus::PartialSuccess,
            format!(
                "Hosts 已更新，但 DNS 缓存刷新失败（退出码 {:?}）。",
                output.status.code()
            ),
        ),
        Err(error) => (
            HostsUpdateStatus::PartialSuccess,
            format!("Hosts 已更新，但无法启动 DNS 缓存刷新命令：{error}"),
        ),
    };

    Ok((backup_path, status, message))
}

struct HostsDocument {
    text: String,
    encoding: HostsEncoding,
}

#[derive(Clone, Copy)]
enum HostsEncoding {
    Utf8 { bom: bool },
    Utf16Le,
    Utf16Be,
    Gb18030,
}

impl HostsDocument {
    fn encode(&self, text: &str) -> Result<Vec<u8>, AppError> {
        let (mut bytes, preamble) = match self.encoding {
            HostsEncoding::Utf8 { bom } => (
                text.as_bytes().to_vec(),
                if bom {
                    vec![0xef, 0xbb, 0xbf]
                } else {
                    Vec::new()
                },
            ),
            HostsEncoding::Utf16Le => (
                text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                vec![0xff, 0xfe],
            ),
            HostsEncoding::Utf16Be => (
                text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                vec![0xfe, 0xff],
            ),
            HostsEncoding::Gb18030 => (encode_windows_code_page(text, 54936)?, Vec::new()),
        };
        let mut result = preamble;
        result.append(&mut bytes);
        Ok(result)
    }
}

fn decode_hosts(bytes: &[u8]) -> Result<HostsDocument, AppError> {
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Ok(HostsDocument {
            text: std::str::from_utf8(&bytes[3..])
                .map_err(|_| AppError::new("Hosts 文件 UTF-8 内容无效。"))?
                .to_owned(),
            encoding: HostsEncoding::Utf8 { bom: true },
        });
    }
    if bytes.starts_with(&[0xff, 0xfe]) {
        return decode_utf16(&bytes[2..], true, HostsEncoding::Utf16Le);
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return decode_utf16(&bytes[2..], false, HostsEncoding::Utf16Be);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(HostsDocument {
            text: text.to_owned(),
            encoding: HostsEncoding::Utf8 { bom: false },
        });
    }
    let text = decode_windows_code_page(bytes, 54936).ok_or_else(|| {
        AppError::new("Hosts 文件既不是有效 UTF-8/UTF-16，也无法按 GB18030 无损解码。")
    })?;
    if encode_windows_code_page(&text, 54936)? != bytes {
        return Err(AppError::new(
            "Hosts 文件 GB18030 编码无法无损往返，已停止修改。",
        ));
    }
    Ok(HostsDocument {
        text,
        encoding: HostsEncoding::Gb18030,
    })
}

fn decode_utf16(
    bytes: &[u8],
    little_endian: bool,
    encoding: HostsEncoding,
) -> Result<HostsDocument, AppError> {
    if bytes.len() % 2 != 0 {
        return Err(AppError::new("Hosts 文件 UTF-16 字节长度无效。"));
    }
    let words = bytes
        .chunks_exact(2)
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect::<Vec<_>>();
    let text =
        String::from_utf16(&words).map_err(|_| AppError::new("Hosts 文件 UTF-16 内容无效。"))?;
    Ok(HostsDocument { text, encoding })
}

pub(crate) fn decode_windows_code_page(bytes: &[u8], code_page: u32) -> Option<String> {
    use windows::Win32::Globalization::{MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    if bytes.is_empty() {
        return Some(String::new());
    }
    let length =
        unsafe { MultiByteToWideChar(code_page, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(8), bytes, None) };
    if length <= 0 {
        return None;
    }
    let mut wide = vec![0u16; length as usize];
    let written = unsafe {
        MultiByteToWideChar(
            code_page,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(8),
            bytes,
            Some(&mut wide),
        )
    };
    (written == length)
        .then(|| String::from_utf16(&wide).ok())
        .flatten()
}

fn encode_windows_code_page(text: &str, code_page: u32) -> Result<Vec<u8>, AppError> {
    use windows::Win32::Globalization::WideCharToMultiByte;
    let wide = text.encode_utf16().collect::<Vec<_>>();
    if wide.is_empty() {
        return Ok(Vec::new());
    }
    let length = unsafe { WideCharToMultiByte(code_page, 0, &wide, None, None, None) };
    if length <= 0 {
        return Err(AppError::new("Hosts 文本无法编码为原始代码页。"));
    }
    let mut bytes = vec![0u8; length as usize];
    let written = unsafe { WideCharToMultiByte(code_page, 0, &wide, Some(&mut bytes), None, None) };
    if written != length {
        return Err(AppError::new("Hosts 文本编码长度不一致。"));
    }
    Ok(bytes)
}

fn download_hosts(
    initial_url: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, AppError> {
    download_https_payload(initial_url, cancellation, MAX_SOURCE_BYTES, "Hosts 来源")
}

pub(crate) fn download_https_payload(
    initial_url: &str,
    cancellation: &CancellationToken,
    maximum_bytes: usize,
    source_label: &str,
) -> Result<Vec<u8>, AppError> {
    let mut payload = Vec::new();
    download_https_stream(
        initial_url,
        cancellation,
        maximum_bytes,
        source_label,
        DEFAULT_HTTPS_TIMEOUT,
        DEFAULT_HTTP_USER_AGENT,
        |chunk| {
            payload.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    Ok(payload)
}

pub(crate) fn download_https_to_writer<W: Write>(
    initial_url: &str,
    cancellation: &CancellationToken,
    maximum_bytes: usize,
    source_label: &str,
    writer: &mut W,
) -> Result<(), AppError> {
    download_https_to_writer_with_options(
        initial_url,
        cancellation,
        maximum_bytes,
        source_label,
        std::time::Duration::from_secs(15 * 60),
        DEFAULT_HTTP_USER_AGENT,
        writer,
    )
}

/// Streams a bounded HTTPS response to a writer, following at most three HTTPS redirects.
/// The caller is responsible for validating and atomically publishing the staged file.
pub fn download_https_to_writer_with_options<W: Write>(
    initial_url: &str,
    cancellation: &CancellationToken,
    maximum_bytes: usize,
    source_label: &str,
    timeout: std::time::Duration,
    user_agent: &str,
    writer: &mut W,
) -> Result<(), AppError> {
    if maximum_bytes == 0 || maximum_bytes > 2 * 1024 * 1024 * 1024 {
        return Err(AppError::new("HTTPS 下载字节上限无效。"));
    }
    if timeout.is_zero() || timeout > std::time::Duration::from_secs(15 * 60) {
        return Err(AppError::new("HTTPS 下载超时范围无效。"));
    }
    if user_agent.is_empty()
        || user_agent.len() > 256
        || user_agent
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b'\r' || byte == b'\n')
    {
        return Err(AppError::new("HTTPS 请求 User-Agent 无效。"));
    }
    download_https_stream(
        initial_url,
        cancellation,
        maximum_bytes,
        source_label,
        timeout,
        user_agent,
        |chunk| {
            writer
                .write_all(chunk)
                .map_err(|error| AppError::new(format!("写入{source_label}临时文件失败：{error}")))
        },
    )
}

fn download_https_stream(
    initial_url: &str,
    cancellation: &CancellationToken,
    maximum_bytes: usize,
    source_label: &str,
    timeout: std::time::Duration,
    user_agent: &str,
    mut write_chunk: impl FnMut(&[u8]) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let started = std::time::Instant::now();
    let mut url = validate_https_url(initial_url)?;
    for redirect_count in 0..=MAX_REDIRECTS {
        if started.elapsed() >= timeout {
            return Err(AppError::new(format!(
                "{source_label}请求超过 {} 秒。",
                timeout.as_secs()
            )));
        }
        check_download_cancelled(cancellation, source_label)?;
        let (status, location) = http_get(
            &url,
            cancellation,
            started,
            maximum_bytes,
            source_label,
            timeout,
            user_agent,
            None,
            &mut write_chunk,
        )?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if redirect_count == MAX_REDIRECTS {
                return Err(AppError::new(format!("{source_label}重定向超过 3 次。")));
            }
            let location = location
                .ok_or_else(|| AppError::new(format!("{source_label}重定向缺少 Location。")))?;
            url = validate_https_url(
                url.join(&location)
                    .map_err(|_| AppError::new(format!("{source_label}重定向地址无效。")))?
                    .as_str(),
            )?;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(AppError::new(format!("{source_label}返回 HTTP {status}。")));
        }
        return Ok(());
    }
    Err(AppError::new(format!("{source_label}下载失败。")))
}

fn validate_https_url(value: &str) -> Result<Url, AppError> {
    if value.chars().count() > MAX_URL_LENGTH {
        return Err(AppError::new("HTTPS 来源 URL 超过 2048 个字符。"));
    }
    let url = Url::parse(value).map_err(|_| AppError::new("HTTPS 来源 URL 无效。"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(AppError::new("来源仅允许不含凭据的 HTTPS URL。"));
    }
    Ok(url)
}

struct WinHttpHandle(*mut std::ffi::c_void);
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn http_get(
    url: &Url,
    cancellation: &CancellationToken,
    started: std::time::Instant,
    maximum_bytes: usize,
    source_label: &str,
    timeout: std::time::Duration,
    user_agent: &str,
    request_headers: Option<&[u16]>,
    write_chunk: &mut impl FnMut(&[u8]) -> Result<(), AppError>,
) -> Result<(u32, Option<String>), AppError> {
    use std::ffi::c_void;
    let host = url
        .host_str()
        .ok_or_else(|| AppError::new(format!("{source_label}主机名缺失。")))?;
    let path = format!(
        "{}{}",
        url.path(),
        url.query()
            .map(|query| format!("?{query}"))
            .unwrap_or_default()
    );
    let wide = |value: &str| {
        value
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let agent = wide(user_agent);
    let host_w = wide(host);
    let path_w = wide(&path);
    let get = wide("GET");
    let version = wide("HTTP/1.1");
    let empty = wide("");
    let session = WinHttpHandle(unsafe {
        WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err(last_http_error(&format!(
            "启动{source_label} HTTPS 会话失败"
        )));
    }
    let remaining = timeout
        .checked_sub(started.elapsed())
        .ok_or_else(|| AppError::new(format!("{source_label}请求超时。")))?;
    let remaining_milliseconds = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
    let connect_timeout_milliseconds = remaining_milliseconds.min(30_000);
    let receive_timeout_milliseconds = remaining_milliseconds.min(60_000);
    unsafe {
        WinHttpSetTimeouts(
            session.0,
            connect_timeout_milliseconds,
            connect_timeout_milliseconds,
            connect_timeout_milliseconds,
            receive_timeout_milliseconds,
        )
    }
    .ok()
    .map_err(|error| AppError::new(format!("设置 {source_label}下载超时失败：{error}")))?;
    let connect = WinHttpHandle(unsafe {
        WinHttpConnect(
            session.0,
            PCWSTR(host_w.as_ptr()),
            url.port_or_known_default().unwrap_or(443),
            0,
        )
    });
    if connect.0.is_null() {
        return Err(last_http_error(&format!("连接{source_label}失败")));
    }
    let request = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            PCWSTR(get.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR(version.as_ptr()),
            PCWSTR(empty.as_ptr()),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if request.0.is_null() {
        return Err(last_http_error(&format!(
            "创建 {source_label} HTTPS 请求失败"
        )));
    }
    let disable_redirects = WINHTTP_DISABLE_REDIRECTS.to_ne_bytes();
    if unsafe {
        !WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable_redirects),
        )
        .as_bool()
    } {
        return Err(last_http_error(&format!(
            "禁用{source_label}自动重定向失败"
        )));
    }
    check_download_cancelled(cancellation, source_label)?;
    unsafe {
        WinHttpSendRequest(request.0, request_headers, None, 0, 0, 0)
            .ok()
            .map_err(|error| AppError::new(format!("发送{source_label}请求失败：{error}")))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .ok()
            .map_err(|error| AppError::new(format!("接收{source_label}响应失败：{error}")))?;
    }
    let status = query_numeric_header(request.0, WINHTTP_QUERY_STATUS_CODE, source_label)?;
    let location = query_string_header(request.0, WINHTTP_QUERY_LOCATION, source_label).ok();
    if !(200..300).contains(&status) {
        return Ok((status, location));
    }
    let mut total_bytes = 0usize;
    loop {
        if started.elapsed() >= timeout {
            return Err(AppError::new(format!(
                "{source_label}请求超过 {} 秒。",
                timeout.as_secs()
            )));
        }
        check_download_cancelled(cancellation, source_label)?;
        let mut available = 0u32;
        unsafe {
            WinHttpQueryDataAvailable(request.0, &mut available)
                .ok()
                .map_err(|error| {
                    AppError::new(format!("读取{source_label}响应长度失败：{error}"))
                })?;
        }
        if available == 0 {
            break;
        }
        let remaining = maximum_bytes.saturating_add(1).saturating_sub(total_bytes);
        if remaining == 0 {
            return Err(AppError::new(size_limit_error(source_label, maximum_bytes)));
        }
        let count = (available as usize).min(remaining).min(64 * 1024);
        let mut buffer = vec![0u8; count];
        let mut read = 0u32;
        unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast::<c_void>(),
                count as u32,
                &mut read,
            )
            .ok()
            .map_err(|error| AppError::new(format!("读取{source_label}响应失败：{error}")))?;
        }
        if read == 0 {
            return Err(AppError::new(format!(
                "读取{source_label}响应时未取得数据。"
            )));
        }
        let chunk = &buffer[..read as usize];
        total_bytes = total_bytes.saturating_add(chunk.len());
        if total_bytes > maximum_bytes {
            return Err(AppError::new(size_limit_error(source_label, maximum_bytes)));
        }
        write_chunk(chunk)?;
    }
    Ok((status, location))
}

fn size_limit_error(source_label: &str, maximum_bytes: usize) -> String {
    const MIB: usize = 1024 * 1024;
    if maximum_bytes % MIB == 0 {
        format!("{source_label}超过 {} MiB。", maximum_bytes / MIB)
    } else {
        format!("{source_label}超过 {maximum_bytes} 字节。")
    }
}

fn query_numeric_header(
    handle: *mut std::ffi::c_void,
    header: u32,
    source_label: &str,
) -> Result<u32, AppError> {
    let mut value = 0u32;
    let mut length = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            handle,
            header | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut value as *mut u32).cast()),
            &mut length,
            std::ptr::null_mut(),
        )
        .ok()
        .map_err(|error| AppError::new(format!("读取{source_label} HTTP 状态失败：{error}")))?;
    }
    Ok(value)
}

fn query_string_header(
    handle: *mut std::ffi::c_void,
    header: u32,
    source_label: &str,
) -> Result<String, AppError> {
    let mut length = 0u32;
    unsafe {
        let _ = WinHttpQueryHeaders(
            handle,
            header,
            PCWSTR::null(),
            None,
            &mut length,
            std::ptr::null_mut(),
        );
    }
    if length == 0 {
        return Err(AppError::new(format!("{source_label} HTTP 响应头不存在。")));
    }
    let mut value = vec![0u16; length as usize / 2 + 1];
    unsafe {
        WinHttpQueryHeaders(
            handle,
            header,
            PCWSTR::null(),
            Some(value.as_mut_ptr().cast()),
            &mut length,
            std::ptr::null_mut(),
        )
        .ok()
        .map_err(|error| AppError::new(format!("读取{source_label}重定向响应头失败：{error}")))?;
    }
    Ok(String::from_utf16_lossy(&value)
        .trim_matches('\0')
        .trim()
        .to_owned())
}

fn last_http_error(action: &str) -> AppError {
    AppError::new(format!("{action}：{}", std::io::Error::last_os_error()))
}

fn system_hosts_path() -> Result<PathBuf, AppError> {
    if !cfg!(target_pointer_width = "64") {
        return Err(AppError::new("更新系统 Hosts 需要 64 位主程序。"));
    }
    Ok(system_directory()?.join(r"drivers\etc\hosts"))
}

fn system_ipconfig_path() -> Result<PathBuf, AppError> {
    Ok(system_directory()?.join("ipconfig.exe"))
}

fn system_directory() -> Result<PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = vec![0u16; 32768];
    let n = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if n == 0 || n >= buffer.len() {
        return Err(AppError::new("无法定位 Windows 系统目录。"));
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..n])))
}

fn reject_reparse_point(path: &Path) -> Result<(), AppError> {
    reject_request_reparse_point(path, "系统 Hosts 文件")
}

fn reject_request_reparse_point(path: &Path, label: &str) -> Result<(), AppError> {
    let attributes = get_file_attributes(path)?;
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(AppError::new(format!("{label}是重解析点，已停止处理。")));
    }
    Ok(())
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .replace('/', "\\")
        .eq_ignore_ascii_case(&right.to_string_lossy().replace('/', "\\"))
}

fn get_file_attributes(path: &Path) -> Result<u32, AppError> {
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(AppError::new(format!(
            "读取 Hosts 文件属性失败：{}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(attributes)
}

fn set_file_attributes(path: &Path, attributes: u32) -> Result<(), AppError> {
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attributes)) }
        .ok()
        .map_err(|error| AppError::new(format!("恢复 Hosts 文件属性失败：{error}")))
}

fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| AppError::new(format!("创建临时 Hosts 文件失败：{error}")))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| AppError::new(format!("写入临时 Hosts 文件失败：{error}")))
}

fn replace_file(original: &Path, replacement: &Path) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt;
    let original_w = original
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let replacement_w = replacement
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    unsafe {
        ReplaceFileW(
            PCWSTR(original_w.as_ptr()),
            PCWSTR(replacement_w.as_ptr()),
            PCWSTR::null(),
            REPLACE_FILE_FLAGS(0),
            None,
            None,
        )
        .ok()
        .map_err(|error| AppError::new(format!("原子替换系统 Hosts 文件失败：{error}")))
    }
}

fn verify_file_hash(path: &Path, expected: &str) -> Result<(), AppError> {
    if crate::sha256_file(path)? == expected {
        Ok(())
    } else {
        Err(AppError::new("文件 SHA-256 与预期值不一致。"))
    }
}

fn locate_tool_root() -> Result<PathBuf, AppError> {
    if let Ok(executable) = std::env::current_exe() {
        if let Some(root) = executable
            .parent()
            .into_iter()
            .flat_map(Path::ancestors)
            .find(|path| path.join("configs").is_dir() || path.join("config").is_dir())
        {
            return Ok(root.to_path_buf());
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or_else(|| AppError::new("无法定位程序目录。"))
}

fn write_report(
    root: &Path,
    preview: &HostsUpdatePreview,
    backup: &Path,
    status: HostsUpdateStatus,
    message: &str,
) -> Result<PathBuf, AppError> {
    let date = timestamp();
    let report_dir = root.join("reports").join(&date[..8]);
    fs::create_dir_all(&report_dir)
        .map_err(|error| AppError::new(format!("创建 Hosts 报告目录失败：{error}")))?;
    let report = report_dir.join(format!("HostsUpdate-{date}-{}.log", simple_guid()));
    let safe_message = message.replace(['\r', '\n'], " ");
    let mut lines = vec![
        format!("Status={}", status.as_str()),
        format!(
            "SourceLabel={}",
            preview.source_label.replace(['\r', '\n'], " ")
        ),
        format!("HostsPath={}", preview.hosts_path),
        format!("OriginalHash={}", preview.original_hash),
        format!("ResultHash={}", preview.result_hash),
        format!("BackupPath={}", backup.display()),
        format!("AppliedCount={}", preview.applied.len()),
        format!("ConflictCount={}", preview.conflicts.len()),
        format!("Message={safe_message}"),
    ];
    for item in &preview.conflicts {
        lines.push(format!(
            "Conflict={} Current={} Proposed={}",
            item.hostname, item.existing_address, item.proposed_address
        ));
    }
    fs::write(&report, lines.join("\r\n") + "\r\n")
        .map_err(|error| AppError::new(format!("写入 Hosts 操作报告失败：{error}")))?;
    Ok(report)
}

fn timestamp() -> String {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}{:02}{:02}{:02}{:02}{:02}{:03}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    )
}

fn simple_guid() -> String {
    format!(
        "{:x}-{:x}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

use std::os::windows::ffi::OsStrExt;

#[cfg(test)]
mod tests {
    use super::validate_https_url;

    #[test]
    fn accepts_only_bounded_https_urls_without_credentials() {
        assert!(validate_https_url("https://example.com/hosts").is_ok());
        assert!(validate_https_url("http://example.com/hosts").is_err());
        assert!(validate_https_url("https://user:secret@example.com/hosts").is_err());
        assert!(validate_https_url(&format!("https://example.com/{}", "a".repeat(2048))).is_err());
    }
}
