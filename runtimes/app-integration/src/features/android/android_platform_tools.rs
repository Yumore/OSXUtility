use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_platform_windows::sha256_file;
use serde::Deserialize;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use zip::ZipArchive;

use crate::android_adb::validate_adb_path_with_cancellation;

const PINNED_MANIFEST: &str = include_str!("../../../../../configs/android/platform-tools.json");
const MAX_ARCHIVE_BYTES: u64 = 100 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 2_000;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TOTAL_EXTRACTED_BYTES: u64 = 96 * 1024 * 1024;
const REQUIRED_FILE_SHA256: [(&str, &str); 3] = [
    (
        "platform-tools/adb.exe",
        "b4a6b455702684652cccf7b46258b29e653538904359a58fd4931cf3ef286b3f",
    ),
    (
        "platform-tools/AdbWinApi.dll",
        "c1d653030b4bde65d3e07e4d0b0979e17be56df1436cdd15528630f27808050d",
    ),
    (
        "platform-tools/AdbWinUsbApi.dll",
        "0710e894d9b40f71a670c13c694079d564c92c1279da382cfe4850983aaebe1b",
    ),
];

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AndroidPlatformToolsManifest {
    version: String,
    archive_file_name: String,
    official_url: String,
    sha256: String,
    adb_relative_path: String,
    required_files: Vec<String>,
    #[serde(rename = "requiredFilesSha256")]
    required_file_sha256: Vec<AndroidPlatformToolsFileHash>,
    minimum_adb_version: String,
    license: String,
    license_url: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AndroidPlatformToolsFileHash {
    path: String,
    sha256: String,
}

struct TemporaryFile(PathBuf);

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct TemporaryDirectory(PathBuf);

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Debug)]
pub struct AndroidPlatformToolsInstaller {
    app_root: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidPlatformToolsReleaseInfo {
    pub version: String,
    pub official_url: String,
    pub sha256: String,
    pub license: String,
    pub license_url: String,
}

impl AndroidPlatformToolsInstaller {
    pub fn new(app_root: PathBuf) -> Self {
        Self { app_root }
    }

    pub fn pinned_release_info() -> Result<AndroidPlatformToolsReleaseInfo, AppError> {
        let manifest = load_pinned_manifest()?;
        validate_manifest(&manifest)?;
        Ok(AndroidPlatformToolsReleaseInfo {
            version: manifest.version,
            official_url: manifest.official_url,
            sha256: manifest.sha256,
            license: manifest.license,
            license_url: manifest.license_url,
        })
    }

    /// Downloads the pinned Google Platform-Tools archive, verifies it, and installs only the
    /// ADB files needed by AntiDefender. Existing version directories are never overwritten.
    pub fn install_pinned(&self, cancellation: &CancellationToken) -> Result<PathBuf, AppError> {
        let manifest = load_pinned_manifest()?;
        validate_manifest(&manifest)?;
        if !self.app_root.is_absolute() {
            return Err(AppError::new("AntiDefender 安装根目录必须是绝对路径。"));
        }

        let runtime_directory = self
            .app_root
            .join("runtimes")
            .join("android")
            .join("platform-tools")
            .join(&manifest.version);
        let adb_path = runtime_directory.join("adb.exe");
        if runtime_directory.exists() {
            ensure_safe_directory(&runtime_directory)?;
            verify_required_files(&runtime_directory, &manifest)?;
            validate_adb_path_with_cancellation(&adb_path, cancellation).map_err(|_| {
                AppError::new("已存在的 Platform-Tools 目录不可用；为避免覆盖，安装已停止。")
            })?;
            return Ok(adb_path);
        }

        let downloads = self.app_root.join("downloads").join("android");
        ensure_safe_directory(&downloads)?;
        let stamp = unique_suffix();
        let archive_path = downloads.join(format!("{}.{}.part", manifest.archive_file_name, stamp));
        reserve_temporary_file(&archive_path)?;
        let archive_guard = TemporaryFile(archive_path.clone());
        download_archive(cancellation, &manifest.official_url, &archive_path)?;
        let archive_metadata = fs::metadata(&archive_path)
            .map_err(|error| AppError::new(format!("读取 Platform-Tools 下载包失败：{error}")))?;
        if !archive_metadata.is_file() || archive_metadata.len() > MAX_ARCHIVE_BYTES {
            return Err(AppError::new("Platform-Tools 下载包类型或大小无效。"));
        }
        let actual_hash = sha256_file(&archive_path)?;
        if !actual_hash.eq_ignore_ascii_case(&manifest.sha256) {
            return Err(AppError::new("Platform-Tools 下载包 SHA-256 校验失败。"));
        }
        if cancellation.is_cancelled() {
            return Err(AppError::new("Platform-Tools 安装已取消。"));
        }

        let stage_path = downloads.join(format!(".platform-tools-stage-{stamp}"));
        fs::create_dir(&stage_path)
            .map_err(|error| AppError::new(format!("创建 Platform-Tools 暂存目录失败：{error}")))?;
        let stage_guard = TemporaryDirectory(stage_path.clone());
        extract_required_files(&archive_path, &stage_path, &manifest, cancellation)?;

        let staged_adb = stage_path.join("adb.exe");
        verify_required_files(&stage_path, &manifest)?;
        validate_adb_path_with_cancellation(&staged_adb, cancellation).map_err(|error| {
            AppError::new(format!("Platform-Tools 安装后版本校验失败：{error}"))
        })?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Platform-Tools 安装已取消。"));
        }
        fs::write(
            stage_path.join("install-receipt.json"),
            format!(
                "{{\"version\":\"{}\",\"archiveSha256\":\"{}\",\"license\":\"{}\",\"licenseUrl\":\"{}\"}}\n",
                manifest.version, manifest.sha256, manifest.license, manifest.license_url
            ),
        )
        .map_err(|error| AppError::new(format!("写入 Platform-Tools 安装记录失败：{error}")))?;

        ensure_safe_directory(
            runtime_directory
                .parent()
                .expect("runtime directory has a parent"),
        )?;
        if runtime_directory.exists() {
            return Err(AppError::new(
                "Platform-Tools 版本目录已存在；未覆盖现有文件。",
            ));
        }
        fs::rename(&stage_path, &runtime_directory)
            .map_err(|error| AppError::new(format!("发布 Platform-Tools 文件失败：{error}")))?;
        drop(stage_guard);
        drop(archive_guard);
        Ok(adb_path)
    }
}

fn load_pinned_manifest() -> Result<AndroidPlatformToolsManifest, AppError> {
    serde_json::from_str(PINNED_MANIFEST)
        .map_err(|error| AppError::new(format!("Platform-Tools 固定清单无效：{error}")))
}

fn validate_manifest(manifest: &AndroidPlatformToolsManifest) -> Result<(), AppError> {
    let required_files = [
        "platform-tools/adb.exe",
        "platform-tools/AdbWinApi.dll",
        "platform-tools/AdbWinUsbApi.dll",
    ];
    if manifest.version != "37.0.1"
        || manifest.archive_file_name != "platform-tools_r37.0.1-win.zip"
        || manifest.official_url
            != "https://dl.google.com/android/repository/platform-tools_r37.0.1-win.zip"
        || manifest.adb_relative_path != "platform-tools/adb.exe"
        || manifest
            .required_files
            .iter()
            .map(String::as_str)
            .ne(required_files)
        || manifest
            .required_file_sha256
            .iter()
            .map(|file| (file.path.as_str(), file.sha256.as_str()))
            .ne(REQUIRED_FILE_SHA256)
        || manifest.minimum_adb_version != "1.0.41"
        || !manifest.sha256.eq_ignore_ascii_case(
            "45f4d63113e895ebde0c90f194099a4676b6ac653bd28d54314a9e022bbc1a99",
        )
        || manifest.license != "Google Android SDK License"
        || !manifest
            .license_url
            .starts_with("https://developer.android.com/")
    {
        return Err(AppError::new(
            "Platform-Tools 固定来源或哈希清单不符合允许值。",
        ));
    }
    if !manifest
        .required_files
        .iter()
        .any(|file| file == &manifest.adb_relative_path)
    {
        return Err(AppError::new("Platform-Tools 清单缺少 ADB 可执行文件。"));
    }
    for file in &manifest.required_files {
        validate_archive_relative_path(file)?;
    }
    Ok(())
}

pub(crate) fn validate_managed_platform_tools_candidate(
    app_root: &Path,
    candidate: &Path,
) -> Result<(), AppError> {
    let manifest = load_pinned_manifest()?;
    validate_manifest(&manifest)?;
    if !app_root.is_absolute() {
        return Err(AppError::new("AntiDefender 安装根目录必须是绝对路径。"));
    }
    let runtime_directory = app_root
        .join("runtimes")
        .join("android")
        .join("platform-tools")
        .join(&manifest.version);
    let expected_adb = runtime_directory.join("adb.exe");
    if !same_windows_path(candidate, &expected_adb) {
        return Err(AppError::new(
            "AntiDefender 管理的 ADB 路径不符合固定版本。",
        ));
    }
    ensure_existing_safe_directory(&runtime_directory)?;
    verify_required_files(&runtime_directory, &manifest)
}

fn same_windows_path(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

fn verify_required_files(
    directory: &Path,
    manifest: &AndroidPlatformToolsManifest,
) -> Result<(), AppError> {
    for relative_path in &manifest.required_files {
        let file_name = Path::new(relative_path)
            .file_name()
            .ok_or_else(|| AppError::new("Platform-Tools 清单文件名无效。"))?;
        let expected_hash = manifest
            .required_file_sha256
            .iter()
            .find(|file| file.path == *relative_path)
            .ok_or_else(|| AppError::new("Platform-Tools 清单缺少文件摘要。"))?;
        let installed_path = directory.join(file_name);
        ensure_plain_file(&installed_path)?;
        let actual_hash = sha256_file(&installed_path)?;
        if !actual_hash.eq_ignore_ascii_case(&expected_hash.sha256) {
            return Err(AppError::new(
                "Platform-Tools 已安装文件与固定官方版本摘要不一致。",
            ));
        }
    }
    Ok(())
}

fn ensure_existing_safe_directory(path: &Path) -> Result<(), AppError> {
    if !path.is_absolute() {
        return Err(AppError::new("Platform-Tools 目录必须使用绝对路径。"));
    }
    let mut ancestors: Vec<PathBuf> = path.ancestors().map(Path::to_owned).collect();
    ancestors.reverse();
    for directory in ancestors {
        let metadata = fs::symlink_metadata(&directory)
            .map_err(|_| AppError::new("Platform-Tools 管理目录链不存在或无法读取。"))?;
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            return Err(AppError::new(
                "Platform-Tools 管理目录链包含非目录或重解析项。",
            ));
        }
    }
    Ok(())
}

fn download_archive(
    cancellation: &CancellationToken,
    uri: &str,
    destination: &Path,
) -> Result<(), AppError> {
    if !uri.starts_with("https://dl.google.com/android/repository/") {
        return Err(AppError::new("Platform-Tools HTTPS 官方地址无效。"));
    }
    let mut output = OpenOptions::new()
        .write(true)
        .open(destination)
        .map_err(|error| AppError::new(format!("创建 Platform-Tools 暂存文件失败：{error}")))?;
    app_platform_windows::download_https_to_writer_with_options(
        uri,
        cancellation,
        MAX_ARCHIVE_BYTES as usize,
        "Platform-Tools",
        Duration::from_secs(600),
        "AntiDefender",
        &mut output,
    )?;
    output
        .flush()
        .map_err(|error| AppError::new(format!("刷新 Platform-Tools 暂存文件失败：{error}")))?;
    Ok(())
}

fn extract_required_files(
    archive_path: &Path,
    destination: &Path,
    manifest: &AndroidPlatformToolsManifest,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    let mut archive = ZipArchive::new(
        File::open(archive_path)
            .map_err(|error| AppError::new(format!("打开 Platform-Tools ZIP 失败：{error}")))?,
    )
    .map_err(|error| AppError::new(format!("读取 Platform-Tools ZIP 失败：{error}")))?;
    if archive.is_empty() || archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(AppError::new("Platform-Tools ZIP 条目数量超出限制。"));
    }
    let mut total_size = 0u64;
    for relative_path in &manifest.required_files {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Platform-Tools 解压已取消。"));
        }
        let mut entry = archive
            .by_name(relative_path)
            .map_err(|_| AppError::new("Platform-Tools ZIP 缺少必需文件。"))?;
        let safe_name = entry
            .enclosed_name()
            .ok_or_else(|| AppError::new("Platform-Tools ZIP 包含越界路径。"))?;
        if safe_name != Path::new(relative_path)
            || entry.is_dir()
            || is_zip_symlink(entry.unix_mode())
            || entry.size() > MAX_FILE_BYTES
        {
            return Err(AppError::new("Platform-Tools ZIP 必需文件路径或类型无效。"));
        }
        total_size = total_size.saturating_add(entry.size());
        if total_size > MAX_TOTAL_EXTRACTED_BYTES {
            return Err(AppError::new("Platform-Tools ZIP 解压总大小超出限制。"));
        }
        let file_name = safe_name
            .file_name()
            .ok_or_else(|| AppError::new("Platform-Tools ZIP 文件名无效。"))?;
        let output_path = destination.join(file_name);
        let expected_size = entry.size();
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)
            .map_err(|error| AppError::new(format!("创建 Platform-Tools 文件失败：{error}")))?;
        copy_limited(&mut entry, &mut output, expected_size, cancellation)?;
        output
            .flush()
            .map_err(|error| AppError::new(format!("写入 Platform-Tools 文件失败：{error}")))?;
    }
    Ok(())
}

fn copy_limited(
    reader: &mut impl Read,
    writer: &mut impl Write,
    expected_size: u64,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    let mut copied = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Platform-Tools 解压已取消。"));
        }
        let read = reader
            .read(&mut buffer)
            .map_err(|error| AppError::new(format!("读取 Platform-Tools ZIP 条目失败：{error}")))?;
        if read == 0 {
            break;
        }
        copied = copied.saturating_add(read as u64);
        if copied > expected_size || copied > MAX_FILE_BYTES {
            return Err(AppError::new("Platform-Tools ZIP 条目解压大小超出声明值。"));
        }
        writer
            .write_all(&buffer[..read])
            .map_err(|error| AppError::new(format!("写入 Platform-Tools 文件失败：{error}")))?;
    }
    if copied != expected_size {
        return Err(AppError::new("Platform-Tools ZIP 条目长度与声明值不一致。"));
    }
    Ok(())
}

fn validate_archive_relative_path(value: &str) -> Result<(), AppError> {
    let path = Path::new(value);
    if value.is_empty()
        || value.contains('\\')
        || path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(AppError::new("Platform-Tools 清单包含不安全 ZIP 路径。"));
    }
    Ok(())
}

fn ensure_safe_directory(path: &Path) -> Result<(), AppError> {
    if !path.is_absolute() {
        return Err(AppError::new("Platform-Tools 目录必须使用绝对路径。"));
    }
    let mut ancestors: Vec<PathBuf> = path.ancestors().map(Path::to_owned).collect();
    ancestors.reverse();
    for directory in ancestors {
        match fs::symlink_metadata(&directory) {
            Ok(metadata) => {
                if !metadata.is_dir() || is_reparse_point(&metadata) {
                    return Err(AppError::new("Platform-Tools 目录链包含非目录或重解析项。"));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&directory).map_err(|error| {
                    AppError::new(format!("创建 Platform-Tools 目录失败：{error}"))
                })?;
                let metadata = fs::symlink_metadata(&directory).map_err(|error| {
                    AppError::new(format!("复核 Platform-Tools 目录失败：{error}"))
                })?;
                if !metadata.is_dir() || is_reparse_point(&metadata) {
                    return Err(AppError::new("Platform-Tools 目录创建后变成了重解析项。"));
                }
            }
            Err(error) => {
                return Err(AppError::new(format!(
                    "检查 Platform-Tools 目录失败：{error}"
                )));
            }
        }
    }
    Ok(())
}

fn ensure_plain_file(path: &Path) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("检查已安装 ADB 文件失败：{error}")))?;
    if !metadata.is_file() || is_reparse_point(&metadata) {
        return Err(AppError::new("已安装 ADB 不是普通文件或属于重解析项。"));
    }
    Ok(())
}

fn reserve_temporary_file(path: &Path) -> Result<(), AppError> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
        .map_err(|error| AppError::new(format!("创建 Platform-Tools 下载暂存文件失败：{error}")))
}

fn unique_suffix() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{timestamp}", std::process::id())
}

fn is_zip_symlink(unix_mode: Option<u32>) -> bool {
    unix_mode.is_some_and(|mode| mode & 0o170000 == 0o120000)
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x0400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}
