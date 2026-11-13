use crate::android_usb_devices::{driver_sources, AndroidUsbDevice, WindowsAndroidUsbDevices};
use crate::sha256_file;
use crate::{append_system_process_log, SystemProcessLogCapture};
use app_core::cancellation::CancellationToken;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use zip::ZipArchive;

const SIGNATURE_TIMEOUT: Duration = Duration::from_secs(30);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(300);
const DRIVER_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_PROCESS_OUTPUT: usize = 256 * 1024;
const MAX_INF_BYTES: u64 = 1024 * 1024;
const MAX_DRIVER_ARCHIVE_BYTES: u64 = 100 * 1024 * 1024;
const MAX_DRIVER_ARCHIVE_ENTRIES: usize = 2_000;
const MAX_DRIVER_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DRIVER_UNPACKED_BYTES: u64 = 96 * 1024 * 1024;
const GOOGLE_VENDOR_ID: &str = "18D1";
const GOOGLE_OFFICIAL_SOURCE_URL: &str = "https://developer.android.com/studio/run/win-usb";
const GOOGLE_DRIVER_ARCHIVE_URL: &str =
    "https://dl.google.com/android/repository/latest_usb_driver_windows.zip";
const GOOGLE_ACCEPTED_SIGNERS: [&str; 2] = ["Google LLC", "Google Inc"];
static SIGNATURE_VERIFICATION_ACTIVE: AtomicBool = AtomicBool::new(false);
static DRIVER_STAGE_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TemporaryDirectory(PathBuf);

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct TemporaryFile(PathBuf);

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidUsbDriverInstallResult {
    pub vendor_name: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    pub succeeded: bool,
    pub process_wait_failed: bool,
    pub device_health_after: Option<String>,
    pub adb_interface_present_after: Option<bool>,
    pub rescan_error: Option<String>,
    pub process_log_saved: Option<bool>,
    /// Deliberately contains no device instance ID, serial, process output, or local path.
    pub message: String,
}

#[derive(Clone)]
pub struct WindowsAndroidUsbDriverInstaller {
    downloads_root: PathBuf,
    devices: WindowsAndroidUsbDevices,
}

impl WindowsAndroidUsbDriverInstaller {
    pub fn new(downloads_root: PathBuf) -> Self {
        Self {
            downloads_root,
            devices: WindowsAndroidUsbDevices,
        }
    }

    /// Downloads and verifies only the manifest-pinned Google USB driver package. This method
    /// stages files under downloads and never invokes PnPUtil or changes a device/system setting.
    pub fn download_google_official_package(
        &self,
        device: &AndroidUsbDevice,
        cancellation: &CancellationToken,
    ) -> Result<PathBuf, String> {
        if !device.vendor_id.eq_ignore_ascii_case(GOOGLE_VENDOR_ID) {
            return Err(
                "自动下载仅支持清单固定的 Google USB 驱动包；未下载其他厂商驱动。".to_owned(),
            );
        }
        if cancellation.is_cancelled() {
            return Err("Google USB 驱动下载已取消；没有安装驱动。".to_owned());
        }
        let source = google_driver_source()?;
        let current_device = self
            .devices
            .scan_with_cancellation(cancellation)?
            .into_iter()
            .find(|current| {
                current.instance_id == device.instance_id
                    && current.vendor_id.eq_ignore_ascii_case(GOOGLE_VENDOR_ID)
            })
            .ok_or_else(|| "原 Google USB 设备已断开或发生变化；未下载驱动包。".to_owned())?;
        if current_device.hardware_ids != device.hardware_ids {
            return Err("Google USB 设备硬件 ID 已变化；未下载驱动包。".to_owned());
        }

        let package_root = self
            .downloads_root
            .join("android-drivers")
            .join(GOOGLE_VENDOR_ID);
        create_directory_chain_no_reparse(&package_root)?;
        let stage_path = reserve_driver_stage(&package_root)?;
        let stage_guard = TemporaryDirectory(stage_path.clone());
        let archive_path = stage_path.join("google-usb-driver.zip");
        let mut archive_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&archive_path)
            .map_err(|_| "创建 Google USB 驱动暂存文件失败。".to_owned())?;
        let archive_guard = TemporaryFile(archive_path.clone());
        crate::download_https_to_writer_with_options(
            &source.driver_page_url,
            cancellation,
            MAX_DRIVER_ARCHIVE_BYTES as usize,
            "Google USB 驱动",
            DRIVER_DOWNLOAD_TIMEOUT,
            "AntiDefender",
            &mut archive_file,
        )
        .map_err(|_| "从固定 Google HTTPS 来源下载 USB 驱动失败。".to_owned())?;
        archive_file
            .flush()
            .map_err(|_| "刷新 Google USB 驱动暂存文件失败。".to_owned())?;
        drop(archive_file);
        let archive_metadata = fs::symlink_metadata(&archive_path)
            .map_err(|_| "读取 Google USB 驱动暂存文件失败。".to_owned())?;
        if !archive_metadata.is_file()
            || is_reparse_point(&archive_metadata)
            || archive_metadata.len() == 0
            || archive_metadata.len() > MAX_DRIVER_ARCHIVE_BYTES
        {
            return Err("Google USB 驱动 ZIP 类型或大小无效。".to_owned());
        }
        if cancellation.is_cancelled() {
            return Err("Google USB 驱动下载已取消；暂存内容已清理，未安装驱动。".to_owned());
        }

        let extract_root = stage_path.join("package");
        fs::create_dir(&extract_root)
            .map_err(|_| "创建 Google USB 驱动解压暂存目录失败。".to_owned())?;
        let inf_paths = extract_google_driver_archive(&archive_path, &extract_root, cancellation)?;
        drop(archive_guard);
        let _ = fs::remove_file(&archive_path);

        let inf_relative_path = verify_google_driver_package(
            &extract_root,
            &inf_paths,
            &current_device,
            &source.accepted_signer_names,
            cancellation,
        )?;
        if cancellation.is_cancelled() {
            return Err("Google USB 驱动下载已取消；暂存内容已清理，未安装驱动。".to_owned());
        }

        let published_path = package_root.join(format!("Google-{}", unique_driver_suffix()));
        fs::rename(&stage_path, &published_path)
            .map_err(|_| "发布 Google USB 驱动暂存包失败；没有安装驱动。".to_owned())?;
        drop(stage_guard);
        Ok(published_path.join("package").join(inf_relative_path))
    }

    pub fn install_signed_inf(
        &self,
        device: &AndroidUsbDevice,
        inf_path: &Path,
        confirmed: bool,
        cancellation: &CancellationToken,
    ) -> Result<AndroidUsbDriverInstallResult, String> {
        if !confirmed {
            return Err("Android USB 驱动安装需要用户明确确认；未执行安装。".to_owned());
        }
        if cancellation.is_cancelled() {
            return Ok(cancelled_result(&device.vendor_name));
        }
        if !is_administrator() {
            return Err("安装 Android USB 驱动需要管理员权限；未执行安装。".to_owned());
        }
        let source = driver_sources()?
            .into_iter()
            .find(|source| source.vendor_id.eq_ignore_ascii_case(&device.vendor_id))
            .ok_or_else(|| "设备厂商未列入 Android USB 驱动来源清单。".to_owned())?;
        if source.accepted_signer_names.is_empty() {
            return Err(format!(
                "{} 的官方驱动签名者尚未核实；请从厂商页面查看驱动，当前不允许自动安装。",
                source.display_name
            ));
        }
        let current_devices = self.devices.scan_with_cancellation(cancellation)?;
        let current_device = current_devices
            .iter()
            .find(|current| {
                current.instance_id == device.instance_id
                    && current.vendor_id.eq_ignore_ascii_case(&device.vendor_id)
            })
            .ok_or_else(|| "原 Android USB 设备已断开或发生变化；未执行安装。".to_owned())?;

        let package_root = self
            .downloads_root
            .join("android-drivers")
            .join(source.vendor_id.to_ascii_uppercase());
        let safe_inf = validate_package_path(&package_root, inf_path)?;
        let inf_bytes = fs::metadata(&safe_inf)
            .map_err(|error| format!("读取驱动 INF 元数据失败：{error}"))?
            .len();
        if inf_bytes == 0 || inf_bytes > MAX_INF_BYTES {
            return Err("驱动 INF 文件大小超出允许范围。".to_owned());
        }
        let inf_text = read_inf_text(&safe_inf)?;
        let expected_vendor_id = format!("VID_{}", source.vendor_id.to_ascii_uppercase());
        let inf_uppercase = inf_text.to_ascii_uppercase();
        if !inf_uppercase.contains(&expected_vendor_id)
            || !current_device
                .hardware_ids
                .iter()
                .any(|hardware_id| inf_uppercase.contains(&hardware_id.to_ascii_uppercase()))
        {
            return Err("所选 INF 不包含当前 Android USB 厂商 ID；未执行安装。".to_owned());
        }
        let catalog_path = find_architecture_catalog(&safe_inf, &inf_text)?;
        let initial_inf_hash = sha256_file(&safe_inf).map_err(|error| error.to_string())?;
        let initial_catalog_hash = sha256_file(&catalog_path).map_err(|error| error.to_string())?;
        let signer_name = match verify_catalog_signature(&catalog_path, cancellation) {
            Ok(signer_name) => signer_name,
            Err(_) if cancellation.is_cancelled() => {
                return Ok(cancelled_result(&source.display_name));
            }
            Err(error) => return Err(error),
        };
        if !signer_name.is_some_and(|signer_name| {
            source
                .accepted_signer_names
                .iter()
                .any(|expected| signer_name.eq_ignore_ascii_case(expected))
        }) {
            return Err(
                "驱动 catalog 签名无效，或签名者不匹配已核实的厂商；未执行安装。".to_owned(),
            );
        }
        if cancellation.is_cancelled() {
            return Ok(cancelled_result(&source.display_name));
        }
        if sha256_file(&safe_inf).map_err(|error| error.to_string())? != initial_inf_hash
            || sha256_file(&catalog_path).map_err(|error| error.to_string())?
                != initial_catalog_hash
        {
            return Err("签名验证期间驱动包文件发生变化；未执行安装。".to_owned());
        }

        let pnputil = windows_system_directory()?.join("pnputil.exe");
        if !pnputil.is_file() {
            return Err("Windows 系统目录中缺少 PnPUtil；未执行安装。".to_owned());
        }
        let process = run_bounded_process(
            &pnputil,
            &[
                OsString::from("/add-driver"),
                safe_inf.as_os_str().to_owned(),
                OsString::from("/install"),
            ],
            INSTALL_TIMEOUT,
            cancellation,
            MAX_PROCESS_OUTPUT,
            &[
                safe_inf.to_string_lossy().into_owned(),
                package_root.to_string_lossy().into_owned(),
                device.instance_id.clone(),
            ],
        )?;
        let succeeded = !process.cancelled && !process.timed_out && process.exit_code == Some(0);
        let post_scan = self.devices.scan();
        let (device_health_after, adb_interface_present_after, rescan_error) = match post_scan {
            Ok(devices) => match devices
                .iter()
                .find(|current| current.instance_id == device.instance_id)
            {
                Some(current) => (
                    Some(current.health.label()),
                    Some(current.adb_interface_present),
                    None,
                ),
                None => (None, None, None),
            },
            Err(_) => (
                None,
                None,
                Some("安装后无法读取 Android USB 设备状态。".to_owned()),
            ),
        };
        let mut message = if process.cancelled {
            "驱动安装进程已取消；系统可能已写入部分驱动包，请重新扫描设备状态。未自动重启设备或 Windows。".to_owned()
        } else if process.timed_out {
            "驱动安装超时；系统可能已写入部分驱动包，请重新扫描设备状态。".to_owned()
        } else if succeeded {
            match (
                device_health_after.as_deref(),
                adb_interface_present_after,
                rescan_error.is_some(),
            ) {
                (_, _, true) => "PnPUtil 已处理所选 INF，但安装后状态复扫失败。".to_owned(),
                (Some("设备正常"), Some(true), _) => {
                    "PnPUtil 已处理所选 INF，复扫确认设备正常且 ADB 接口可见。".to_owned()
                }
                (Some(_), Some(false), _) => {
                    "PnPUtil 已处理所选 INF，但复扫暂未发现 ADB 接口。".to_owned()
                }
                (Some(_), _, _) => "PnPUtil 已处理所选 INF；请检查复扫显示的设备状态。".to_owned(),
                _ => "PnPUtil 已处理所选 INF，但设备暂未重新出现；请重新连接后复扫。".to_owned(),
            }
        } else {
            "Windows 未能安装所选驱动；系统未自动重启。".to_owned()
        };
        if !process.log_saved {
            message.push_str(" 系统进程日志写入失败。");
        }
        if process.wait_failed {
            message.push_str(" 读取 Windows 系统工具状态失败。");
        }
        Ok(AndroidUsbDriverInstallResult {
            vendor_name: source.display_name,
            exit_code: process.exit_code,
            timed_out: process.timed_out,
            cancelled: process.cancelled,
            succeeded,
            process_wait_failed: process.wait_failed,
            device_health_after,
            adb_interface_present_after,
            rescan_error,
            process_log_saved: Some(process.log_saved),
            message,
        })
    }
}

fn google_driver_source() -> Result<crate::android_usb_devices::AndroidUsbDriverSource, String> {
    let mut matches = driver_sources()?
        .into_iter()
        .filter(|source| source.vendor_id.eq_ignore_ascii_case(GOOGLE_VENDOR_ID));
    let source = matches
        .next()
        .ok_or_else(|| "Android USB 来源清单缺少 Google 驱动项。".to_owned())?;
    if matches.next().is_some()
        || source.display_name != "Google"
        || source.official_source_url != GOOGLE_OFFICIAL_SOURCE_URL
        || source.driver_page_url != GOOGLE_DRIVER_ARCHIVE_URL
        || source.accepted_signer_names.len() != GOOGLE_ACCEPTED_SIGNERS.len()
        || GOOGLE_ACCEPTED_SIGNERS.iter().any(|expected| {
            !source
                .accepted_signer_names
                .iter()
                .any(|actual| actual.eq_ignore_ascii_case(expected))
        })
    {
        return Err("Google USB 驱动 URL 或签名者与固定授权清单不一致。".to_owned());
    }
    Ok(source)
}

fn create_directory_chain_no_reparse(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Google USB 驱动暂存目录必须是绝对路径。".to_owned());
    }
    let mut missing = Vec::new();
    let mut existing = path.to_path_buf();
    loop {
        match fs::symlink_metadata(&existing) {
            Ok(metadata) => {
                if !metadata.is_dir() || is_reparse_point(&metadata) {
                    return Err("Google USB 驱动暂存目录链含有非目录或重解析点。".to_owned());
                }
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing.push(existing.clone());
                existing = existing
                    .parent()
                    .ok_or_else(|| "Google USB 驱动暂存路径没有可用父目录。".to_owned())?
                    .to_path_buf();
            }
            Err(_) => return Err("读取 Google USB 驱动暂存目录链失败。".to_owned()),
        }
    }
    ensure_no_reparse_components(&existing)?;
    for directory in missing.into_iter().rev() {
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("创建 Google USB 驱动暂存目录失败。".to_owned()),
        }
        let metadata = fs::symlink_metadata(&directory)
            .map_err(|_| "读取 Google USB 驱动暂存目录失败。".to_owned())?;
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            return Err("Google USB 驱动暂存目录被替换或包含重解析点。".to_owned());
        }
    }
    ensure_no_reparse_components(path)
}

fn reserve_driver_stage(package_root: &Path) -> Result<PathBuf, String> {
    for _ in 0..32 {
        let candidate = package_root.join(format!(".google-usb-stage-{}", unique_driver_suffix()));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("创建 Google USB 驱动隔离暂存目录失败。".to_owned()),
        }
    }
    Err("无法分配唯一的 Google USB 驱动暂存目录。".to_owned())
}

fn unique_driver_suffix() -> String {
    let timestamp = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = DRIVER_STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{timestamp:x}-{sequence:x}", std::process::id())
}

fn extract_google_driver_archive(
    archive_path: &Path,
    destination: &Path,
    cancellation: &CancellationToken,
) -> Result<Vec<PathBuf>, String> {
    let mut archive = ZipArchive::new(
        File::open(archive_path).map_err(|_| "打开 Google USB 驱动 ZIP 失败。".to_owned())?,
    )
    .map_err(|_| "读取 Google USB 驱动 ZIP 失败。".to_owned())?;
    if archive.is_empty() || archive.len() > MAX_DRIVER_ARCHIVE_ENTRIES {
        return Err("Google USB 驱动 ZIP 条目数量超出限制。".to_owned());
    }
    ensure_no_reparse_components(destination)?;

    let mut total_size = 0u64;
    let mut seen = std::collections::HashSet::new();
    let mut inf_paths = Vec::new();
    for index in 0..archive.len() {
        if cancellation.is_cancelled() {
            return Err("Google USB 驱动解压已取消；暂存内容将清理。".to_owned());
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|_| "读取 Google USB 驱动 ZIP 条目失败。".to_owned())?;
        let relative = safe_driver_archive_path(&entry)?;
        if entry.is_symlink() || !valid_driver_archive_entry_type(&entry) {
            return Err("Google USB 驱动 ZIP 含有链接或特殊文件。".to_owned());
        }
        let collision_key = relative
            .to_str()
            .ok_or_else(|| "Google USB 驱动 ZIP 路径编码无效。".to_owned())?
            .replace('/', "\\")
            .to_ascii_lowercase();
        if !seen.insert(collision_key) {
            return Err("Google USB 驱动 ZIP 含有重复或大小写冲突的路径。".to_owned());
        }
        if entry.size() > MAX_DRIVER_ENTRY_BYTES {
            return Err("Google USB 驱动 ZIP 单个文件超过解压限制。".to_owned());
        }
        total_size = total_size.saturating_add(entry.size());
        if total_size > MAX_DRIVER_UNPACKED_BYTES {
            return Err("Google USB 驱动 ZIP 解压总大小超过限制。".to_owned());
        }

        let target = destination.join(&relative);
        if !target.starts_with(destination) {
            return Err("Google USB 驱动 ZIP 条目越过暂存目录边界。".to_owned());
        }
        if entry.is_dir() {
            fs::create_dir_all(&target)
                .map_err(|_| "创建 Google USB 驱动解压目录失败。".to_owned())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|_| "创建 Google USB 驱动解压目录失败。".to_owned())?;
        }
        let expected_size = entry.size();
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|_| "创建 Google USB 驱动解压文件失败。".to_owned())?;
        copy_driver_archive_entry(&mut entry, &mut output, expected_size, cancellation)?;
        output
            .flush()
            .map_err(|_| "刷新 Google USB 驱动解压文件失败。".to_owned())?;
        if target
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("inf"))
        {
            inf_paths.push(relative);
        }
    }
    if inf_paths.is_empty() {
        return Err("Google USB 驱动 ZIP 不包含 INF 文件。".to_owned());
    }
    Ok(inf_paths)
}

fn safe_driver_archive_path(entry: &zip::read::ZipFile<'_>) -> Result<PathBuf, String> {
    if entry.name().contains('\\') {
        return Err("Google USB 驱动 ZIP 使用了非规范路径分隔符。".to_owned());
    }
    let relative = entry
        .enclosed_name()
        .ok_or_else(|| "Google USB 驱动 ZIP 含有绝对路径或路径穿越条目。".to_owned())?;
    if relative.as_os_str().is_empty()
        || relative.components().any(|component| match component {
            std::path::Component::Normal(name) => {
                let Some(name) = name.to_str() else {
                    return true;
                };
                let base = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
                name.contains(':')
                    || name.ends_with('.')
                    || name.ends_with(' ')
                    || name
                        .chars()
                        .any(|character| matches!(character, '*' | '?' | '<' | '>' | '|' | '"'))
                    || matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                    || is_numbered_windows_device_name(&base, "COM")
                    || is_numbered_windows_device_name(&base, "LPT")
            }
            _ => true,
        })
    {
        return Err("Google USB 驱动 ZIP 含有不安全的 Windows 路径。".to_owned());
    }
    Ok(relative)
}

fn is_numbered_windows_device_name(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=9).contains(&number))
}

fn valid_driver_archive_entry_type(entry: &zip::read::ZipFile<'_>) -> bool {
    match entry.unix_mode().map(|mode| mode & 0o170000) {
        None | Some(0) => true,
        Some(0o040000) => entry.is_dir(),
        Some(0o100000) => !entry.is_dir(),
        _ => false,
    }
}

fn copy_driver_archive_entry(
    reader: &mut impl Read,
    writer: &mut impl Write,
    expected_size: u64,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    let mut copied = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancellation.is_cancelled() {
            return Err("Google USB 驱动解压已取消；暂存内容将清理。".to_owned());
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|_| "读取 Google USB 驱动 ZIP 条目失败。".to_owned())?;
        if read == 0 {
            break;
        }
        copied = copied.saturating_add(read as u64);
        if copied > expected_size || copied > MAX_DRIVER_ENTRY_BYTES {
            return Err("Google USB 驱动 ZIP 条目超过声明大小。".to_owned());
        }
        writer
            .write_all(&buffer[..read])
            .map_err(|_| "写入 Google USB 驱动解压文件失败。".to_owned())?;
    }
    if copied != expected_size {
        return Err("Google USB 驱动 ZIP 条目长度与声明值不符。".to_owned());
    }
    Ok(())
}

fn verify_google_driver_package(
    extract_root: &Path,
    inf_paths: &[PathBuf],
    device: &AndroidUsbDevice,
    accepted_signers: &[String],
    cancellation: &CancellationToken,
) -> Result<PathBuf, String> {
    let mut verified_inf = None;
    let expected_vendor_id = format!("VID_{}", GOOGLE_VENDOR_ID);
    for relative_path in inf_paths {
        if cancellation.is_cancelled() {
            return Err("Google USB 驱动签名核验已取消；暂存内容将清理。".to_owned());
        }
        let inf_path = extract_root.join(relative_path);
        let metadata = fs::symlink_metadata(&inf_path)
            .map_err(|_| "读取 Google USB 驱动 INF 失败。".to_owned())?;
        if !metadata.is_file() || is_reparse_point(&metadata) || metadata.len() == 0 {
            return Err("Google USB 驱动 INF 类型或大小无效。".to_owned());
        }
        if metadata.len() > MAX_INF_BYTES {
            return Err("Google USB 驱动 INF 超过大小限制。".to_owned());
        }
        let inf_text = read_inf_text(&inf_path)?;
        let normalized_inf = inf_text.to_ascii_uppercase();
        if !normalized_inf.contains(&expected_vendor_id)
            || !device
                .hardware_ids
                .iter()
                .any(|hardware_id| normalized_inf.contains(&hardware_id.to_ascii_uppercase()))
        {
            continue;
        }

        let catalog_path = find_architecture_catalog(&inf_path, &inf_text)?;
        let initial_inf_hash =
            sha256_file(&inf_path).map_err(|_| "计算 Google 驱动 INF 摘要失败。".to_owned())?;
        let initial_catalog_hash =
            sha256_file(&catalog_path).map_err(|_| "计算 Google 驱动 CAT 摘要失败。".to_owned())?;
        let signer_name = verify_catalog_signature(&catalog_path, cancellation)?
            .ok_or_else(|| "Google USB 驱动 CAT 未返回签名者。".to_owned())?;
        if !accepted_signers
            .iter()
            .any(|expected| signer_name.eq_ignore_ascii_case(expected))
        {
            return Err("Google USB 驱动 CAT 签名者不符合固定授权清单。".to_owned());
        }
        if sha256_file(&inf_path).map_err(|_| "复核 Google 驱动 INF 摘要失败。".to_owned())?
            != initial_inf_hash
            || sha256_file(&catalog_path)
                .map_err(|_| "复核 Google 驱动 CAT 摘要失败。".to_owned())?
                != initial_catalog_hash
        {
            return Err("签名核验期间 Google USB 驱动包文件发生变化。".to_owned());
        }
        if verified_inf.replace(relative_path.clone()).is_some() {
            return Err("Google USB 驱动包包含多个匹配当前设备的签名 INF。".to_owned());
        }
    }
    verified_inf.ok_or_else(|| "Google USB 驱动包没有匹配当前设备且通过签名核验的 INF。".to_owned())
}

struct ProcessOutput {
    exit_code: Option<i32>,
    timed_out: bool,
    cancelled: bool,
    log_saved: bool,
    wait_failed: bool,
}

struct CappedOutput {
    bytes: Vec<u8>,
    truncated: bool,
}

fn verify_catalog_signature(
    catalog_path: &Path,
    cancellation: &CancellationToken,
) -> Result<Option<String>, String> {
    if cancellation.is_cancelled() {
        return Err("驱动签名验证已取消；未执行安装。".to_owned());
    }
    if SIGNATURE_VERIFICATION_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("已有驱动签名验证尚未结束；未执行安装。".to_owned());
    }

    let (sender, receiver) = std::sync::mpsc::channel();
    let catalog_path = catalog_path.to_path_buf();
    if thread::Builder::new()
        .name("android-driver-authenticode".to_owned())
        .spawn(move || {
            let active_guard = SignatureVerificationActiveGuard;
            let result = verify_catalog_signature_with_windows(&catalog_path);
            drop(active_guard);
            let _ = sender.send(result);
        })
        .is_err()
    {
        SIGNATURE_VERIFICATION_ACTIVE.store(false, Ordering::Release);
        return Err("无法启动驱动签名验证；未执行安装。".to_owned());
    }

    let deadline = Instant::now() + SIGNATURE_TIMEOUT;
    loop {
        if cancellation.is_cancelled() {
            return Err("驱动签名验证已取消；未执行安装。".to_owned());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("驱动签名验证超时；未执行安装。".to_owned());
        }
        match receiver.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(result) => {
                if cancellation.is_cancelled() {
                    return Err("驱动签名验证已取消；未执行安装。".to_owned());
                }
                return result;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Windows 无法完成驱动签名验证；未执行安装。".to_owned());
            }
        }
    }
}

struct SignatureVerificationActiveGuard;

impl Drop for SignatureVerificationActiveGuard {
    fn drop(&mut self) {
        SIGNATURE_VERIFICATION_ACTIVE.store(false, Ordering::Release);
    }
}

#[cfg(windows)]
fn verify_catalog_signature_with_windows(catalog_path: &Path) -> Result<Option<String>, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
        WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY,
        WTD_UI_NONE,
    };

    let wide_path = catalog_path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: windows::core::PCWSTR::from_raw(wide_path.as_ptr()),
        hFile: Default::default(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let trust_result = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut _,
        )
    };
    let signer_result = if trust_result == 0 {
        unsafe { extract_signer_simple_name(data.hWVTStateData) }
    } else {
        Ok(None)
    };

    data.dwStateAction = WTD_STATEACTION_CLOSE;
    let close_result = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut _,
        )
    };
    if close_result != 0 {
        return Err("Windows 无法释放驱动签名验证状态；未执行安装。".to_owned());
    }
    if trust_result != 0 {
        return Ok(None);
    }
    signer_result
}

#[cfg(windows)]
unsafe fn extract_signer_simple_name(
    state_data: windows::Win32::Foundation::HANDLE,
) -> Result<Option<String>, String> {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Security::Cryptography::{
        CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE,
    };
    use windows::Win32::Security::WinTrust::{
        WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
        WTHelperProvDataFromStateData, CRYPT_PROVIDER_CERT, CRYPT_PROVIDER_SGNR,
    };

    if state_data.0 == 0 {
        return Err("Windows 未返回驱动签名者状态；未执行安装。".to_owned());
    }
    let provider_data = WTHelperProvDataFromStateData(state_data);
    if provider_data.is_null() {
        return Err("Windows 未返回驱动签名者数据；未执行安装。".to_owned());
    }
    let signer = WTHelperGetProvSignerFromChain(provider_data, 0, BOOL(0), 0);
    if signer.is_null() {
        return Err("Windows 未返回驱动 catalog 的签名者；未执行安装。".to_owned());
    }
    let signer_data: &CRYPT_PROVIDER_SGNR = &*signer;
    if signer_data.csCertChain == 0 || signer_data.pasCertChain.is_null() {
        return Err("Windows 驱动签名者证书链为空；未执行安装。".to_owned());
    }
    let signer_cert = WTHelperGetProvCertFromChain(signer, 0);
    if signer_cert.is_null() {
        return Err("Windows 未返回驱动签名者证书；未执行安装。".to_owned());
    }
    let signer_cert_data: &CRYPT_PROVIDER_CERT = &*signer_cert;
    if signer_cert_data.pCert.is_null() {
        return Err("Windows 驱动签名者证书为空；未执行安装。".to_owned());
    }
    let name_length = CertGetNameStringW(
        signer_cert_data.pCert,
        CERT_NAME_SIMPLE_DISPLAY_TYPE,
        0,
        None,
        None,
    );
    if !(2..=4096).contains(&name_length) {
        return Err("Windows 无法读取驱动签名者名称；未执行安装。".to_owned());
    }
    let mut name = vec![0u16; name_length as usize];
    let written = CertGetNameStringW(
        signer_cert_data.pCert,
        CERT_NAME_SIMPLE_DISPLAY_TYPE,
        0,
        None,
        Some(&mut name),
    );
    if written != name_length || name.last() != Some(&0) {
        return Err("Windows 驱动签名者名称不完整；未执行安装。".to_owned());
    }
    name.pop();
    String::from_utf16(&name)
        .map(Some)
        .map_err(|_| "Windows 驱动签名者名称编码无效；未执行安装。".to_owned())
}

#[cfg(not(windows))]
fn verify_catalog_signature_with_windows(_catalog_path: &Path) -> Result<Option<String>, String> {
    Err("Android USB 驱动签名验证仅支持 Windows。".to_owned())
}

fn validate_package_path(package_root: &Path, inf_path: &Path) -> Result<PathBuf, String> {
    ensure_no_reparse_components(package_root)?;
    ensure_no_reparse_components(inf_path)?;
    let root_metadata = fs::symlink_metadata(package_root)
        .map_err(|error| format!("读取驱动暂存目录失败：{error}"))?;
    if !root_metadata.is_dir() || is_reparse_point(&root_metadata) {
        return Err("Android USB 驱动暂存目录必须是普通目录。".to_owned());
    }
    if !inf_path.is_absolute() {
        return Err("驱动 INF 必须使用绝对路径。".to_owned());
    }
    let root = package_root
        .canonicalize()
        .map_err(|error| format!("规范化驱动暂存目录失败：{error}"))?;
    let inf = inf_path
        .canonicalize()
        .map_err(|error| format!("所选驱动 INF 不存在：{error}"))?;
    if !inf
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("inf"))
        || !path_is_within_case_insensitive(&root, &inf)
    {
        return Err("所选 INF 必须位于对应厂商的 downloads/android-drivers 子目录。".to_owned());
    }
    let mut current = inf.clone();
    loop {
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("检查驱动包目录链失败：{error}"))?;
        if is_reparse_point(&metadata) {
            return Err("驱动包路径包含符号链接或重解析点；未执行安装。".to_owned());
        }
        if current == root {
            break;
        }
        current = current
            .parent()
            .ok_or_else(|| "驱动包路径不在允许的目录链中。".to_owned())?
            .to_path_buf();
    }
    let metadata = fs::metadata(&inf).map_err(|error| format!("读取 INF 文件失败：{error}"))?;
    if !metadata.is_file() {
        return Err("所选 INF 必须是普通文件。".to_owned());
    }
    Ok(inf)
}

fn ensure_no_reparse_components(path: &Path) -> Result<(), String> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        if !current.exists() {
            continue;
        }
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("检查驱动包目录链失败：{error}"))?;
        if is_reparse_point(&metadata) {
            return Err("驱动包目录链包含符号链接或重解析点。".to_owned());
        }
    }
    Ok(())
}

fn find_architecture_catalog(inf_path: &Path, text: &str) -> Result<PathBuf, String> {
    let architecture_keys: &[&str] = if cfg!(target_arch = "aarch64") {
        &["catalogfile.ntarm64", "catalogfile"]
    } else if cfg!(target_arch = "x86") {
        &["catalogfile.ntx86", "catalogfile"]
    } else {
        &["catalogfile.ntamd64", "catalogfile"]
    };
    let mut section = String::new();
    let mut values = std::collections::HashMap::<String, String>::new();
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        if section != "version" {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        if name == "catalogfile" || name.starts_with("catalogfile.") {
            values.insert(name, value.trim().trim_matches('"').to_owned());
        }
    }
    let filename = architecture_keys
        .iter()
        .find_map(|key| values.get(*key))
        .filter(|value| valid_catalog_filename(value))
        .ok_or_else(|| "INF 未声明当前系统架构可用的 CatalogFile。".to_owned())?;
    let path = inf_path
        .parent()
        .ok_or_else(|| "INF 文件缺少驱动包目录。".to_owned())?
        .join(filename);
    let metadata = fs::symlink_metadata(&path)
        .map_err(|_| "驱动 INF 所引用的 catalog 文件不存在。".to_owned())?;
    if !metadata.is_file() || is_reparse_point(&metadata) {
        return Err("驱动 catalog 必须是普通文件。".to_owned());
    }
    Ok(path)
}

fn valid_catalog_filename(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.to_ascii_lowercase().ends_with(".cat")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn read_inf_text(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| format!("读取驱动 INF 失败：{error}"))?;
    if bytes.len() as u64 > MAX_INF_BYTES {
        return Err("驱动 INF 文件超过大小限制。".to_owned());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let wide = bytes[2..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect::<Vec<_>>();
        Ok(String::from_utf16_lossy(&wide))
    } else {
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

fn path_is_within_case_insensitive(root: &Path, child: &Path) -> bool {
    let root = root
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    let child = child.to_string_lossy().to_ascii_lowercase();
    child == root
        || child.starts_with(&format!("{root}\\"))
        || child.starts_with(&format!("{root}/"))
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0
        != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(windows)]
fn is_administrator() -> bool {
    use windows::Win32::UI::Shell::IsUserAnAdmin;
    unsafe { IsUserAnAdmin().as_bool() }
}

#[cfg(not(windows))]
fn is_administrator() -> bool {
    false
}

#[cfg(windows)]
fn windows_system_directory() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err("读取 Windows 系统目录失败。".to_owned());
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

#[cfg(not(windows))]
fn windows_system_directory() -> Result<PathBuf, String> {
    Err("Android USB 驱动安装仅支持 Windows。".to_owned())
}

fn run_bounded_process(
    executable: &Path,
    arguments: &[OsString],
    timeout: Duration,
    cancellation: &CancellationToken,
    output_limit: usize,
    redactions: &[String],
) -> Result<ProcessOutput, String> {
    let started_at = SystemTime::now();
    let started = Instant::now();
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            let log_saved = append_system_process_log(SystemProcessLogCapture {
                executable,
                started_at,
                exit_code: None,
                elapsed: started.elapsed(),
                timed_out: false,
                cancelled: false,
                stdout: "",
                stderr: "启动 Windows 系统工具失败。",
                stdout_truncated: false,
                stderr_truncated: false,
            })
            .is_ok();
            return Err(if log_saved {
                "启动 Windows 系统工具失败。".to_owned()
            } else {
                "启动 Windows 系统工具失败，且系统进程日志写入失败。".to_owned()
            });
        }
    };
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 Windows 系统工具输出。".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取 Windows 系统工具错误输出。".to_owned())?;
    let stdout_reader = thread::spawn(move || read_capped(stdout, output_limit));
    let stderr_reader = thread::spawn(move || read_capped(stderr, output_limit));
    let mut cancelled = false;
    let mut timed_out = false;
    let mut wait_failed = false;
    let exit_code = loop {
        if cancellation.is_cancelled() {
            cancelled = true;
            let _ = child.kill();
            break child.wait().ok().and_then(|status| status.code());
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            let _ = child.kill();
            break child.wait().ok().and_then(|status| status.code());
        }
        match child.try_wait() {
            Err(_) => {
                wait_failed = true;
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(Some(status)) => break status.code(),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| "读取 Windows 系统工具输出失败。".to_owned())?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "读取 Windows 系统工具错误输出失败。".to_owned())?;
    let elapsed = started.elapsed();
    let stdout_for_log = redact_process_output(&String::from_utf8_lossy(&stdout.bytes), redactions);
    let stderr_for_log = redact_process_output(&String::from_utf8_lossy(&stderr.bytes), redactions);
    let log_saved = append_system_process_log(SystemProcessLogCapture {
        executable,
        started_at,
        exit_code,
        elapsed,
        timed_out,
        cancelled,
        stdout: &stdout_for_log,
        stderr: &stderr_for_log,
        stdout_truncated: stdout.truncated,
        stderr_truncated: stderr.truncated,
    })
    .is_ok();
    Ok(ProcessOutput {
        exit_code,
        timed_out,
        cancelled,
        log_saved,
        wait_failed,
    })
}

fn read_capped(mut reader: impl Read, maximum: usize) -> CappedOutput {
    let mut kept = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        let Ok(read) = reader.read(&mut buffer) else {
            break;
        };
        if read == 0 {
            break;
        }
        let remaining = maximum.saturating_sub(kept.len());
        let retained = read.min(remaining);
        kept.extend_from_slice(&buffer[..retained]);
        truncated |= retained < read;
    }
    CappedOutput {
        bytes: kept,
        truncated,
    }
}

fn redact_process_output(output: &str, redactions: &[String]) -> String {
    redactions
        .iter()
        .fold(output.to_owned(), |current, secret| {
            replace_ascii_case_insensitive(&current, secret, "<redacted>")
        })
}

fn replace_ascii_case_insensitive(input: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return input.to_owned();
    }
    let input_lower = input.to_ascii_lowercase();
    let needle_lower = needle.to_ascii_lowercase();
    let mut output = String::with_capacity(input.len());
    let mut offset = 0;
    while let Some(relative) = input_lower[offset..].find(&needle_lower) {
        let match_start = offset + relative;
        let match_end = match_start + needle.len();
        output.push_str(&input[offset..match_start]);
        output.push_str(replacement);
        offset = match_end;
    }
    output.push_str(&input[offset..]);
    output
}

fn cancelled_result(vendor_name: &str) -> AndroidUsbDriverInstallResult {
    AndroidUsbDriverInstallResult {
        vendor_name: vendor_name.to_owned(),
        exit_code: None,
        timed_out: false,
        cancelled: true,
        succeeded: false,
        process_wait_failed: false,
        device_health_after: None,
        adb_interface_present_after: None,
        rescan_error: None,
        process_log_saved: None,
        message: "驱动安装已取消，尚未启动系统工具；未自动重启设备或 Windows。".to_owned(),
    }
}

impl std::fmt::Debug for WindowsAndroidUsbDriverInstaller {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowsAndroidUsbDriverInstaller")
            .field("downloads_root", &"<redacted>")
            .finish()
    }
}
