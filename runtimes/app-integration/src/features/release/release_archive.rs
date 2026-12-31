use app_core::error::AppError;
use app_platform_windows::sha256_file;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const MAX_ARCHIVE_FILES: usize = 100_000;
const MAX_ARCHIVE_DEPTH: usize = 64;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseArchiveSummary {
    pub archive_path: PathBuf,
    pub sidecar_path: PathBuf,
    pub version: String,
    pub sha256: String,
    pub entries: usize,
    pub size_bytes: u64,
}

#[derive(Clone, Debug)]
struct StageFile {
    source: PathBuf,
    size: u64,
    sha256: String,
}

/// Creates a versioned ZIP from a previously validated release stage. The ZIP and its SHA-256
/// sidecar are verified before replacing the existing version; failures restore the previous pair.
pub fn create_release_archive(
    project_root: &Path,
    stage_root: &Path,
) -> Result<ReleaseArchiveSummary, AppError> {
    let root = canonical_directory(project_root, "发行项目根目录")?;
    let stage = canonical_directory(stage_root, "发行暂存目录")?;
    let stage_files = collect_stage_files(&stage)?;
    if stage_files.is_empty() || stage_files.len() > MAX_ARCHIVE_FILES {
        return Err(AppError::new("发行暂存文件数无效。"));
    }
    let stage_summary = crate::ReleasePackageService::validate_stage(&root, stage_root)?;

    let release_directory = root.join("releases");
    ensure_directory(&root, &release_directory)?;
    let archive_name = format!("AntiDefender-{}.zip", stage_summary.version);
    let archive_path = release_directory.join(&archive_name);
    let sidecar_path = release_directory.join(format!("{archive_name}.sha256"));
    ensure_replace_target(&root, &archive_path)?;
    ensure_replace_target(&root, &sidecar_path)?;

    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let suffix = format!("{}-{sequence}", std::process::id());
    let temporary_archive = release_directory.join(format!(".AntiDefender-{suffix}.tmp.zip"));
    let temporary_sidecar = release_directory.join(format!(".AntiDefender-{suffix}.tmp.sha256"));
    let archive_backup = release_directory.join(format!(".AntiDefender-{suffix}.zip.backup"));
    let sidecar_backup = release_directory.join(format!(".AntiDefender-{suffix}.sha256.backup"));

    let result = create_and_commit_archive(
        &root,
        &stage_files,
        &temporary_archive,
        &temporary_sidecar,
        &archive_path,
        &sidecar_path,
        &archive_backup,
        &sidecar_backup,
        &archive_name,
        &stage_summary.version,
    );
    if result.is_err() {
        remove_if_regular(&root, &temporary_archive);
        remove_if_regular(&root, &temporary_sidecar);
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn create_and_commit_archive(
    root: &Path,
    stage_files: &BTreeMap<String, StageFile>,
    temporary_archive: &Path,
    temporary_sidecar: &Path,
    archive_path: &Path,
    sidecar_path: &Path,
    archive_backup: &Path,
    sidecar_backup: &Path,
    archive_name: &str,
    version: &str,
) -> Result<ReleaseArchiveSummary, AppError> {
    write_archive(stage_files, temporary_archive)?;
    verify_archive(stage_files, temporary_archive)?;
    let archive_sha256 = sha256_file(temporary_archive)
        .map_err(|error| io_error("计算临时发行 ZIP 哈希失败", error))?;
    let sidecar = format!("{}  {}", archive_sha256.to_ascii_uppercase(), archive_name);
    write_new_file(temporary_sidecar, sidecar.as_bytes())?;
    let sidecar_sha256 = sha256_file(temporary_sidecar)
        .map_err(|error| io_error("计算临时发行哈希文件失败", error))?;
    let size_bytes = fs::metadata(temporary_archive)
        .map_err(|error| io_error("读取临时发行 ZIP 大小失败", error))?
        .len();

    let archive_original = backup_existing(root, archive_path, archive_backup)?;
    let sidecar_original = match backup_existing(root, sidecar_path, sidecar_backup) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            remove_if_regular(root, archive_backup);
            return Err(error);
        }
    };
    if let Err(error) = ensure_snapshot(root, archive_path, archive_original.as_deref()) {
        remove_if_regular(root, archive_backup);
        remove_if_regular(root, sidecar_backup);
        return Err(error);
    }
    if let Err(error) = ensure_snapshot(root, sidecar_path, sidecar_original.as_deref()) {
        remove_if_regular(root, archive_backup);
        remove_if_regular(root, sidecar_backup);
        return Err(error);
    }

    if let Err(error) = atomic_replace(temporary_archive, archive_path) {
        remove_if_regular(root, archive_backup);
        remove_if_regular(root, sidecar_backup);
        return Err(error);
    }
    if let Err(error) = atomic_replace(temporary_sidecar, sidecar_path) {
        return match restore_target(
            root,
            archive_path,
            archive_backup,
            archive_original.as_deref(),
            &archive_sha256,
        ) {
            Ok(()) => {
                remove_if_regular(root, archive_backup);
                remove_if_regular(root, sidecar_backup);
                Err(error)
            }
            Err(rollback) => Err(AppError::new(format!(
                "{error}；发行 ZIP 回滚不完整，备份保留于 {}：{rollback}",
                archive_backup.display()
            ))),
        };
    }

    let verification =
        verify_committed_pair(root, archive_path, sidecar_path, &archive_sha256, &sidecar);
    if let Err(error) = verification {
        return rollback_pair(
            root,
            archive_path,
            sidecar_path,
            archive_backup,
            sidecar_backup,
            archive_original.as_deref(),
            sidecar_original.as_deref(),
            &archive_sha256,
            &sidecar_sha256,
            error,
        );
    }

    remove_if_regular(root, archive_backup);
    remove_if_regular(root, sidecar_backup);
    Ok(ReleaseArchiveSummary {
        archive_path: archive_path.to_path_buf(),
        sidecar_path: sidecar_path.to_path_buf(),
        version: version.to_owned(),
        sha256: archive_sha256.to_ascii_uppercase(),
        entries: stage_files.len(),
        size_bytes,
    })
}

fn collect_stage_files(stage: &Path) -> Result<BTreeMap<String, StageFile>, AppError> {
    let mut files = BTreeMap::new();
    let mut folded_names = HashSet::new();
    let mut pending = vec![(stage.to_path_buf(), 0usize)];
    while let Some((directory, depth)) = pending.pop() {
        if depth > MAX_ARCHIVE_DEPTH {
            return Err(AppError::new("发行暂存目录层级过深。"));
        }
        let entries =
            fs::read_dir(&directory).map_err(|error| io_error("读取发行暂存目录失败", error))?;
        for entry in entries {
            let entry = entry.map_err(|error| io_error("读取发行暂存条目失败", error))?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| io_error("读取发行暂存条目元数据失败", error))?;
            if is_reparse(&metadata) {
                return Err(AppError::new("发行暂存目录中包含重解析点。"));
            }
            if metadata.is_dir() {
                pending.push((path, depth + 1));
                continue;
            }
            if !metadata.is_file() {
                return Err(AppError::new("发行暂存目录中包含非普通文件。"));
            }
            let relative = safe_relative_path(stage, &path)?;
            if !folded_names.insert(relative.to_ascii_lowercase()) {
                return Err(AppError::new("发行 ZIP 路径存在大小写不敏感的重复项。"));
            }
            if files.len() >= MAX_ARCHIVE_FILES {
                return Err(AppError::new("发行暂存文件数超过限制。"));
            }
            let sha256 =
                sha256_file(&path).map_err(|error| io_error("计算发行暂存文件哈希失败", error))?;
            files.insert(
                relative,
                StageFile {
                    source: path,
                    size: metadata.len(),
                    sha256,
                },
            );
        }
    }
    Ok(files)
}

fn write_archive(files: &BTreeMap<String, StageFile>, destination: &Path) -> Result<(), AppError> {
    let output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|error| io_error("创建临时发行 ZIP 失败", error))?;
    let mut archive = ZipWriter::new(output);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (relative, expected) in files {
        archive
            .start_file(relative, options)
            .map_err(|error| AppError::new(format!("添加发行 ZIP 条目失败：{error}")))?;
        let mut source = File::open(&expected.source)
            .map_err(|error| io_error("打开发行暂存文件失败", error))?;
        let copied = std::io::copy(&mut source, &mut archive)
            .map_err(|error| io_error("写入发行 ZIP 条目失败", error))?;
        if copied != expected.size {
            return Err(AppError::new("发行暂存文件大小在归档期间发生变化。"));
        }
    }
    let output = archive
        .finish()
        .map_err(|error| AppError::new(format!("完成发行 ZIP 失败：{error}")))?;
    output
        .sync_all()
        .map_err(|error| io_error("刷新临时发行 ZIP 失败", error))
}

fn verify_archive(
    expected: &BTreeMap<String, StageFile>,
    archive_path: &Path,
) -> Result<(), AppError> {
    let file =
        File::open(archive_path).map_err(|error| io_error("打开临时发行 ZIP 失败", error))?;
    let mut archive = ZipArchive::new(file)
        .map_err(|error| AppError::new(format!("临时发行 ZIP 结构无效：{error}")))?;
    if archive.len() != expected.len() {
        return Err(AppError::new("临时发行 ZIP 条目数与暂存目录不一致。"));
    }
    let mut seen = HashSet::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| AppError::new(format!("读取临时发行 ZIP 条目失败：{error}")))?;
        let name = entry.name().to_owned();
        validate_archive_entry_name(&name)?;
        if entry.is_dir()
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            || !seen.insert(name.to_ascii_lowercase())
        {
            return Err(AppError::new("临时发行 ZIP 包含目录、链接或重复条目。"));
        }
        let Some(expected_file) = expected.get(&name) else {
            return Err(AppError::new("临时发行 ZIP 包含暂存目录以外的条目。"));
        };
        if entry.size() != expected_file.size {
            return Err(AppError::new("临时发行 ZIP 条目大小与暂存文件不一致。"));
        }
        let mut source = File::open(&expected_file.source)
            .map_err(|error| io_error("打开暂存对照文件失败", error))?;
        compare_streams(&mut entry, &mut source)?;
        if !sha256_file(&expected_file.source)
            .map_err(|error| io_error("复核暂存对照文件哈希失败", error))?
            .eq_ignore_ascii_case(&expected_file.sha256)
        {
            return Err(AppError::new("暂存文件在 ZIP 校验期间发生变化。"));
        }
    }
    if seen.len() != expected.len() {
        return Err(AppError::new("临时发行 ZIP 缺少暂存文件。"));
    }
    Ok(())
}

fn compare_streams(left: &mut impl Read, right: &mut impl Read) -> Result<(), AppError> {
    let mut left_buffer = [0u8; 64 * 1024];
    let mut right_buffer = [0u8; 64 * 1024];
    loop {
        let left_count = left
            .read(&mut left_buffer)
            .map_err(|error| io_error("读取 ZIP 文件内容失败", error))?;
        if left_count == 0 {
            return match right.read(&mut right_buffer[..1]) {
                Ok(0) => Ok(()),
                Ok(_) => Err(AppError::new("ZIP 条目短于暂存文件。")),
                Err(error) => Err(io_error("检查暂存对照文件末尾失败", error)),
            };
        }
        // A deflate reader can return less than a full block before reaching EOF.
        right
            .read_exact(&mut right_buffer[..left_count])
            .map_err(|error| io_error("读取暂存对照文件失败", error))?;
        if left_buffer[..left_count] != right_buffer[..left_count] {
            return Err(AppError::new("ZIP 条目内容与暂存文件不一致。"));
        }
    }
}

fn validate_archive_entry_name(name: &str) -> Result<(), AppError> {
    if name.is_empty()
        || name.contains('\\')
        || name.contains(':')
        || name.starts_with('/')
        || name.chars().any(char::is_control)
        || name
            .split('/')
            .any(|part| part.is_empty() || matches!(part, "." | ".."))
        || Path::new(name)
            .components()
            .any(|component| !matches!(component, Component::Normal(value) if !value.is_empty()))
    {
        return Err(AppError::new("发行 ZIP 条目路径不安全。"));
    }
    Ok(())
}

fn safe_relative_path(root: &Path, path: &Path) -> Result<String, AppError> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| AppError::new("发行暂存文件逃逸出暂存目录。"))?;
    let parts = relative
        .components()
        .map(|component| match component {
            Component::Normal(part) if !part.is_empty() => {
                Some(part.to_string_lossy().into_owned())
            }
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| AppError::new("发行 ZIP 条目路径无效。"))?;
    let name = parts.join("/");
    validate_archive_entry_name(&name)?;
    Ok(name)
}

fn canonical_directory(path: &Path, label: &str) -> Result<PathBuf, AppError> {
    if !path.is_absolute() {
        return Err(AppError::new(format!("{label}必须使用绝对路径。")));
    }
    reject_reparse_ancestors(path)?;
    let canonical = path
        .canonicalize()
        .map_err(|error| io_error(&format!("解析{label}失败"), error))?;
    let metadata = fs::symlink_metadata(&canonical)
        .map_err(|error| io_error(&format!("读取{label}元数据失败"), error))?;
    if !metadata.is_dir() || is_reparse(&metadata) {
        return Err(AppError::new(format!("{label}不是普通目录。")));
    }
    Ok(canonical)
}

fn ensure_directory(root: &Path, directory: &Path) -> Result<(), AppError> {
    reject_reparse_ancestors(directory)?;
    fs::create_dir_all(directory).map_err(|error| io_error("创建 releases 目录失败", error))?;
    let canonical = canonical_directory(directory, "releases 目录")?;
    if !canonical.starts_with(root) {
        return Err(AppError::new("releases 目录逃逸出项目根目录。"));
    }
    Ok(())
}

fn ensure_replace_target(root: &Path, path: &Path) -> Result<(), AppError> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("发行目标路径没有父目录。"))?;
    reject_reparse_ancestors(parent)?;
    let canonical_parent = parent
        .canonicalize()
        .map_err(|error| io_error("解析发行目标目录失败", error))?;
    if !canonical_parent.starts_with(root) {
        return Err(AppError::new("发行目标路径逃逸出项目根目录。"));
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !is_reparse(&metadata) => Ok(()),
        Ok(_) => Err(AppError::new("拒绝替换非普通发行目标文件。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error("检查发行目标文件失败", error)),
    }
}

fn backup_existing(
    root: &Path,
    destination: &Path,
    backup: &Path,
) -> Result<Option<String>, AppError> {
    ensure_replace_target(root, destination)?;
    match fs::symlink_metadata(destination) {
        Ok(_) => {
            let original = sha256_file(destination)
                .map_err(|error| io_error("计算现有发行文件哈希失败", error))?;
            let mut source =
                File::open(destination).map_err(|error| io_error("打开现有发行文件失败", error))?;
            let mut target = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(backup)
                .map_err(|error| io_error("创建发行回滚备份失败", error))?;
            let copy_result = std::io::copy(&mut source, &mut target)
                .and_then(|_| target.sync_all())
                .map_err(|error| io_error("复制并刷新发行回滚备份失败", error));
            drop(target);
            if let Err(error) = copy_result {
                remove_if_regular(root, backup);
                return Err(error);
            }
            let backup_hash = match sha256_file(backup) {
                Ok(hash) => hash,
                Err(error) => {
                    remove_if_regular(root, backup);
                    return Err(io_error("复核发行回滚备份失败", error));
                }
            };
            if !backup_hash.eq_ignore_ascii_case(&original) {
                remove_if_regular(root, backup);
                return Err(AppError::new("发行回滚备份哈希不一致。"));
            }
            Ok(Some(original))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error("检查现有发行文件失败", error)),
    }
}

fn ensure_snapshot(root: &Path, path: &Path, expected: Option<&str>) -> Result<(), AppError> {
    ensure_replace_target(root, path)?;
    match (expected, fs::symlink_metadata(path)) {
        (Some(expected), Ok(_)) => {
            let actual =
                sha256_file(path).map_err(|error| io_error("复核发行目标快照失败", error))?;
            if actual.eq_ignore_ascii_case(expected) {
                Ok(())
            } else {
                Err(AppError::new("发行目标在准备期间被外部修改，停止覆盖。"))
            }
        }
        (None, Err(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(AppError::new("发行目标在准备期间发生变化，停止覆盖。")),
    }
}

fn rollback_pair(
    root: &Path,
    archive_path: &Path,
    sidecar_path: &Path,
    archive_backup: &Path,
    sidecar_backup: &Path,
    archive_original: Option<&str>,
    sidecar_original: Option<&str>,
    archive_new: &str,
    sidecar_new: &str,
    cause: AppError,
) -> Result<ReleaseArchiveSummary, AppError> {
    let mut errors = Vec::new();
    if let Err(error) = restore_target(
        root,
        archive_path,
        archive_backup,
        archive_original,
        archive_new,
    ) {
        errors.push(error.to_string());
    }
    if let Err(error) = restore_target(
        root,
        sidecar_path,
        sidecar_backup,
        sidecar_original,
        sidecar_new,
    ) {
        errors.push(error.to_string());
    }
    if errors.is_empty() {
        remove_if_regular(root, archive_backup);
        remove_if_regular(root, sidecar_backup);
        Err(cause)
    } else {
        Err(AppError::new(format!(
            "{cause}；发行文件回滚不完整，备份保留于 {} 与 {}：{}",
            archive_backup.display(),
            sidecar_backup.display(),
            errors.join("；")
        )))
    }
}

fn restore_target(
    root: &Path,
    destination: &Path,
    backup: &Path,
    original_hash: Option<&str>,
    expected_new_hash: &str,
) -> Result<(), AppError> {
    ensure_replace_target(root, destination)?;
    let metadata = match fs::symlink_metadata(destination) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && original_hash.is_none() => {
            return Ok(())
        }
        Err(error) => return Err(io_error("检查待回滚发行文件失败", error)),
    };
    if !metadata.is_file() || is_reparse(&metadata) {
        return Err(AppError::new("待回滚发行目标已变为非普通文件，拒绝覆盖。"));
    }
    let current =
        sha256_file(destination).map_err(|error| io_error("读取待回滚发行文件失败", error))?;
    if !current.eq_ignore_ascii_case(expected_new_hash) {
        return Err(AppError::new("发行目标在提交后被外部修改，拒绝覆盖回滚。"));
    }
    match original_hash {
        Some(expected) => {
            if !sha256_file(backup)
                .map_err(|error| io_error("读取发行回滚备份失败", error))?
                .eq_ignore_ascii_case(expected)
            {
                return Err(AppError::new("发行回滚备份哈希发生变化。"));
            }
            atomic_replace(backup, destination)
        }
        None => {
            ensure_replace_target(root, destination)?;
            fs::remove_file(destination).map_err(|error| io_error("移除本次发行文件失败", error))
        }
    }
}

fn verify_committed_pair(
    root: &Path,
    archive_path: &Path,
    sidecar_path: &Path,
    archive_sha256: &str,
    sidecar: &str,
) -> Result<(), AppError> {
    ensure_replace_target(root, archive_path)?;
    ensure_replace_target(root, sidecar_path)?;
    if !sha256_file(archive_path)
        .map_err(|error| io_error("复核最终发行 ZIP 失败", error))?
        .eq_ignore_ascii_case(archive_sha256)
    {
        return Err(AppError::new("最终发行 ZIP 哈希与临时文件不一致。"));
    }
    if fs::read(sidecar_path).map_err(|error| io_error("读取最终哈希文件失败", error))?
        != sidecar.as_bytes()
    {
        return Err(AppError::new("最终 ZIP 哈希文件内容不一致。"));
    }
    Ok(())
}

fn write_new_file(path: &Path, contents: &[u8]) -> Result<(), AppError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| io_error("创建临时发行哈希文件失败", error))?;
    file.write_all(contents)
        .map_err(|error| io_error("写入临时发行哈希文件失败", error))?;
    file.sync_all()
        .map_err(|error| io_error("刷新临时发行哈希文件失败", error))
}

fn atomic_replace(source: &Path, destination: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let source = source
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let destination = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let result = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(destination.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if result.as_bool() {
            Ok(())
        } else {
            Err(io_error(
                "原子替换发行文件失败",
                std::io::Error::last_os_error(),
            ))
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(source, destination).map_err(|error| io_error("替换发行文件失败", error))
    }
}

fn reject_reparse_ancestors(path: &Path) -> Result<(), AppError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| io_error("获取当前目录失败", error))?
            .join(path)
    };
    // A Windows verbatim drive prefix by itself is a device, not a directory.
    // Start with the complete volume root and inspect parents before children.
    let ancestors: Vec<_> = absolute.ancestors().collect();
    for current in ancestors.into_iter().rev() {
        match fs::symlink_metadata(current) {
            Ok(metadata) if is_reparse(&metadata) => {
                return Err(AppError::new("发行路径包含重解析点。"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(io_error(
                    &format!("检查发行路径 {} 失败", current.display()),
                    error,
                ));
            }
        }
    }
    Ok(())
}

fn remove_if_regular(root: &Path, path: &Path) {
    if ensure_replace_target(root, path).is_ok() {
        let _ = fs::remove_file(path);
    }
}

fn io_error(context: &str, error: impl std::fmt::Display) -> AppError {
    AppError::new(format!("{context}：{error}"))
}

#[cfg(windows)]
fn is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(test)]
mod tests {
    use super::{validate_archive_entry_name, verify_archive, write_archive, StageFile};
    use app_platform_windows::sha256_file;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn create() -> Self {
            let path = std::env::temp_dir().join(format!(
                "AntiDefender-release-archive-test-{}-{}",
                std::process::id(),
                TEST_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("create isolated release archive test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn archive_comparison_checks_bytes_and_length_across_short_reads() {
        use std::io::Read;
        let mut split = b"ab".as_slice().chain(b"cdef".as_slice());
        super::compare_streams(&mut split, &mut b"abcdef".as_slice()).unwrap();
        let mut split = b"abcd".as_slice().chain(b"ef".as_slice());
        super::compare_streams(&mut b"abcdef".as_slice(), &mut split).unwrap();
        for invalid in [b"abcde".as_slice(), b"abcdefg", b"abcDef"] {
            assert!(super::compare_streams(&mut b"abcdef".as_slice(), &mut &invalid[..]).is_err());
        }
    }

    #[test]
    fn canonical_windows_paths_are_checked_from_the_volume_root() {
        let directory = TestDirectory::create();
        let canonical = directory.0.canonicalize().expect("canonical release root");
        super::reject_reparse_ancestors(&canonical).expect("inspect existing directory");
        let archive = canonical.join("releases").join("test.zip");
        super::reject_reparse_ancestors(&archive).expect("inspect future archive path");
    }

    #[test]
    fn archive_entry_paths_reject_traversal_and_platform_paths() {
        assert!(validate_archive_entry_name("assets/icon.ico").is_ok());
        for unsafe_name in ["../outside.exe", "C:/outside.exe", "/outside.exe", "a\\b"] {
            assert!(
                validate_archive_entry_name(unsafe_name).is_err(),
                "{unsafe_name}"
            );
        }
    }

    #[test]
    fn rust_release_archive_round_trip_verifies_contents_and_rejects_hash_mismatch() {
        let directory = TestDirectory::create();
        let source = directory.0.join("source.json");
        let contents = b"{\"release\":true}\n";
        fs::write(&source, contents).expect("write release archive fixture");
        let file = StageFile {
            source: source.clone(),
            size: contents.len() as u64,
            sha256: sha256_file(&source).expect("hash release archive fixture"),
        };
        let files = BTreeMap::from([("configs/release.json".to_owned(), file)]);
        let archive_path = directory.0.join("release.zip");

        write_archive(&files, &archive_path).expect("write release ZIP");
        verify_archive(&files, &archive_path).expect("verify release ZIP");

        let mut tampered_expectations = files.clone();
        tampered_expectations
            .get_mut("configs/release.json")
            .expect("fixture entry exists")
            .sha256 = "0".repeat(64);
        assert!(verify_archive(&tampered_expectations, &archive_path).is_err());
    }
}
