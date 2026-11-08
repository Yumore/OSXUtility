use app_core::installed_applications::PortableMigrationCandidate;
use app_core::portable_migration::{PortableMigrationExecutor, PortableMigrationResult};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsPortableMigrationExecutor;

impl PortableMigrationExecutor for WindowsPortableMigrationExecutor {
    fn apply(
        &self,
        candidate: &PortableMigrationCandidate,
        run_id: &str,
    ) -> PortableMigrationResult {
        #[cfg(windows)]
        {
            apply_windows_portable_migration(candidate, run_id)
        }
        #[cfg(not(windows))]
        {
            let _ = run_id;
            PortableMigrationResult {
                name: candidate.name.clone(),
                source_path: candidate.source_path.clone(),
                target_path: candidate.target_path.clone(),
                quarantine_path: None,
                manifest_path: None,
                file_count: 0,
                byte_count: candidate.byte_count,
                succeeded: false,
                message: "便携应用迁移目前仅支持 Windows。".to_owned(),
            }
        }
    }

    fn restore(&self, manifest_path: &str) -> PortableMigrationResult {
        self.restore_with_config_directory(manifest_path, None)
    }

    fn restore_with_config_directory(
        &self,
        manifest_path: &str,
        config_directory: Option<&std::path::Path>,
    ) -> PortableMigrationResult {
        #[cfg(windows)]
        {
            restore_windows_portable_migration(manifest_path, config_directory)
        }
        #[cfg(not(windows))]
        {
            let _ = config_directory;
            PortableMigrationResult {
                name: String::new(),
                source_path: String::new(),
                target_path: String::new(),
                quarantine_path: None,
                manifest_path: Some(manifest_path.to_owned()),
                file_count: 0,
                byte_count: 0,
                succeeded: false,
                message: "便携应用迁移还原目前仅支持 Windows。".to_owned(),
            }
        }
    }
}

#[cfg(windows)]
fn apply_windows_portable_migration(
    candidate: &PortableMigrationCandidate,
    run_id: &str,
) -> PortableMigrationResult {
    let failure = |message: String| PortableMigrationResult {
        name: candidate.name.clone(),
        source_path: candidate.source_path.clone(),
        target_path: candidate.target_path.clone(),
        quarantine_path: None,
        manifest_path: None,
        file_count: 0,
        byte_count: candidate.byte_count,
        succeeded: false,
        message,
    };
    if !candidate.eligible {
        return failure(format!("迁移候选未通过审计：{}", candidate.reason));
    }
    if run_id.is_empty()
        || !run_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
    {
        return failure("迁移运行编号格式无效。".to_owned());
    }
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return failure("执行便携应用迁移需要以管理员身份运行。".to_owned());
    }
    let source = std::path::Path::new(&candidate.source_path);
    let target = std::path::Path::new(&candidate.target_path);
    if !source.is_dir() || target.exists() || paths_overlap(source, target) {
        return failure("源目录已变化、目标已存在或源目标路径重叠，迁移已阻止。".to_owned());
    }
    if let Err(error) = ensure_no_reparse_ancestors(source) {
        return failure(error);
    }
    if !path_on_system_drive(source) || !path_on_fixed_non_system_drive(target) {
        return failure("源目录必须位于系统盘，目标目录必须位于非系统固定盘。".to_owned());
    }
    let source_manifest = match collect_manifest(source) {
        Ok(manifest) => manifest,
        Err(error) => return failure(format!("读取源目录失败：{error}")),
    };
    if source_manifest.is_empty() {
        return failure("源目录为空或无法读取任何文件，迁移已阻止。".to_owned());
    }
    let byte_count = source_manifest
        .values()
        .fold(0u64, |total, (length, _)| total.saturating_add(*length));
    let required_bytes = byte_count.saturating_mul(2).saturating_add(268_435_456);
    match available_bytes(target) {
        Ok(available) if available > required_bytes => {}
        Ok(available) => {
            return failure(format!(
                "目标盘空间不足：需要大于 {required_bytes} 字节，当前可用 {available} 字节。"
            ));
        }
        Err(error) => return failure(format!("读取目标盘可用空间失败：{error}")),
    }
    let target_parent = target.parent().unwrap_or(target);
    if let Err(error) = ensure_no_reparse_ancestors(target_parent) {
        return failure(error);
    }
    if let Err(error) = std::fs::create_dir_all(target_parent) {
        return failure(format!("创建迁移目标父目录失败：{error}"));
    }
    if let Err(error) = ensure_no_reparse_ancestors(target_parent) {
        return failure(error);
    }
    if target.exists() {
        return failure("迁移目标在执行期间已出现，未覆盖现有目录。".to_owned());
    }
    if let Err(error) = copy_tree(source, target) {
        return failure(format!(
            "复制失败；源目录保留，目标可能含部分文件 {}：{error}",
            target.display()
        ));
    }
    let target_manifest = match collect_manifest(target) {
        Ok(manifest) => manifest,
        Err(error) => {
            return failure(format!(
                "读取目标目录失败；源目录保留，目标副本位于 {}：{error}",
                target.display()
            ));
        }
    };
    if source_manifest != target_manifest {
        return failure(format!(
            "目标文件清单或 SHA-256 不匹配；源目录保留，目标副本位于 {}。",
            target.display()
        ));
    }

    let tool_root = match locate_tool_root() {
        Ok(root) => root,
        Err(error) => return failure(error),
    };
    let quarantine = tool_root
        .join("runtimes")
        .join("quarantine")
        .join("migration")
        .join(run_id)
        .join(safe_component(&candidate.name));
    if quarantine.exists() {
        return failure("迁移隔离目标已存在。".to_owned());
    }
    if let Some(parent) = quarantine.parent() {
        if let Err(error) = ensure_no_reparse_ancestors(parent) {
            return failure(error);
        }
        if let Err(error) = std::fs::create_dir_all(parent) {
            return failure(format!("创建迁移隔离目录失败：{error}"));
        }
        if let Err(error) = ensure_no_reparse_ancestors(parent) {
            return failure(error);
        }
    }
    let manifest_path = quarantine
        .parent()
        .unwrap_or(&quarantine)
        .join(format!("{}.json", safe_component(&candidate.name)));
    let mut manifest = serde_json::json!({
        "RunId": run_id,
        "Name": candidate.name,
        "SourcePath": candidate.source_path,
        "TargetPath": candidate.target_path,
        "QuarantinePath": quarantine,
        "FileCount": source_manifest.len(),
        "ByteCount": byte_count,
        "Files": source_manifest.iter().map(|(path, (length, hash))| serde_json::json!({
            "RelativePath": path,
            "ByteCount": length,
            "Sha256": hash,
        })).collect::<Vec<_>>(),
        "State": "QuarantinePending",
    });
    if let Err(error) = write_manifest_atomically(&manifest_path, &manifest) {
        return failure(format!("保存迁移清单失败；源目录保留：{error}"));
    }
    if let Err(error) = move_directory(source, &quarantine, &source_manifest) {
        return failure(format!(
            "目标副本已验证，但原目录未能移入隔离区；源：{}；目标：{}；隔离目标：{}；原因：{error}",
            source.display(),
            target.display(),
            quarantine.display()
        ));
    }
    manifest["State"] = serde_json::Value::String("Quarantined".to_owned());
    if let Err(error) = write_manifest_atomically(&manifest_path, &manifest) {
        return PortableMigrationResult {
            name: candidate.name.clone(),
            source_path: candidate.source_path.clone(),
            target_path: candidate.target_path.clone(),
            quarantine_path: Some(quarantine.to_string_lossy().into_owned()),
            manifest_path: Some(manifest_path.to_string_lossy().into_owned()),
            file_count: source_manifest.len(),
            byte_count,
            succeeded: false,
            message: format!(
                "原目录已移入隔离区，但更新清单状态失败；隔离位置：{}；原因：{error}",
                quarantine.display()
            ),
        };
    }
    PortableMigrationResult {
        name: candidate.name.clone(),
        source_path: candidate.source_path.clone(),
        target_path: candidate.target_path.clone(),
        quarantine_path: Some(quarantine.to_string_lossy().into_owned()),
        manifest_path: Some(manifest_path.to_string_lossy().into_owned()),
        file_count: source_manifest.len(),
        byte_count,
        succeeded: true,
        message: format!(
            "迁移已校验；原目录保存在隔离区。清单：{}",
            manifest_path.display()
        ),
    }
}

#[cfg(windows)]
fn restore_windows_portable_migration(
    manifest_path: &str,
    config_directory: Option<&std::path::Path>,
) -> PortableMigrationResult {
    let mut result = PortableMigrationResult {
        name: String::new(),
        source_path: String::new(),
        target_path: String::new(),
        quarantine_path: None,
        manifest_path: Some(manifest_path.to_owned()),
        file_count: 0,
        byte_count: 0,
        succeeded: false,
        message: String::new(),
    };
    let fail = |mut result: PortableMigrationResult, message: String| {
        result.message = message;
        result
    };
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return fail(result, "还原便携应用需要以管理员身份运行。".to_owned());
    }
    let tool_root = match locate_tool_root() {
        Ok(root) => root,
        Err(error) => return fail(result, error),
    };
    let allowed_root = tool_root
        .join("runtimes")
        .join("quarantine")
        .join("migration");
    let manifest = match std::path::Path::new(manifest_path).canonicalize() {
        Ok(path) => path,
        Err(error) => return fail(result, format!("解析迁移清单失败：{error}")),
    };
    let allowed_root = match allowed_root.canonicalize() {
        Ok(path) => path,
        Err(error) => return fail(result, format!("迁移隔离目录不存在：{error}")),
    };
    if !path_within(&manifest.to_string_lossy(), &allowed_root.to_string_lossy())
        || manifest.extension().and_then(std::ffi::OsStr::to_str) != Some("json")
    {
        return fail(
            result,
            "清单必须位于应用的 migration quarantine 目录中。".to_owned(),
        );
    }
    if let Err(error) = ensure_no_reparse_ancestors(&manifest) {
        return fail(result, error);
    }
    let mut data: serde_json::Value = match std::fs::read(&manifest)
        .map_err(|error| error.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
    {
        Ok(value) => value,
        Err(error) => return fail(result, format!("读取迁移清单失败：{error}")),
    };
    let read_string = |key: &str| {
        data.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("迁移清单缺少 {key}。"))
    };
    let name = match read_string("Name") {
        Ok(value) => value,
        Err(error) => return fail(result, error),
    };
    let source_path = match read_string("SourcePath") {
        Ok(value) => value,
        Err(error) => return fail(result, error),
    };
    let target_path = match read_string("TargetPath") {
        Ok(value) => value,
        Err(error) => return fail(result, error),
    };
    let quarantine_path = match read_string("QuarantinePath") {
        Ok(value) => value,
        Err(error) => return fail(result, error),
    };
    result.name = name.clone();
    result.source_path = source_path.clone();
    result.target_path = target_path.clone();
    result.quarantine_path = Some(quarantine_path.clone());
    result.manifest_path = Some(manifest.to_string_lossy().into_owned());
    if data.get("State").and_then(serde_json::Value::as_str) == Some("RolledBack") {
        result.succeeded = true;
        result.message = "该迁移清单已还原。".to_owned();
        return result;
    }
    if !matches!(
        data.get("State").and_then(serde_json::Value::as_str),
        Some("Quarantined" | "QuarantinePending")
    ) {
        return fail(result, "迁移清单状态不支持还原。".to_owned());
    }
    match crate::installed_applications::is_configured_migration_with_config_directory(
        &name,
        &source_path,
        &target_path,
        config_directory,
    ) {
        Ok(true) => {}
        Ok(false) => {
            return fail(
                result,
                "清单中的迁移项与当前 MigrationAllowlist 不匹配，已阻止还原。".to_owned(),
            );
        }
        Err(error) => {
            return fail(result, format!("MigrationAllowlist 配置无效：{error}"));
        }
    }
    let source = std::path::Path::new(&source_path);
    let quarantined = std::path::Path::new(&quarantine_path);
    if !path_on_system_drive(source)
        || !path_on_fixed_non_system_drive(std::path::Path::new(&target_path))
        || !path_within(&quarantine_path, &allowed_root.to_string_lossy())
    {
        return fail(result, "清单中的还原路径超出允许目录。".to_owned());
    }
    if let Err(error) = ensure_no_reparse_ancestors(source) {
        return fail(result, error);
    }
    if let Err(error) = ensure_no_reparse_ancestors(quarantined) {
        return fail(result, error);
    }
    let quarantined = match quarantined.canonicalize() {
        Ok(path) if path_within(&path.to_string_lossy(), &allowed_root.to_string_lossy()) => path,
        Ok(_) => return fail(result, "隔离目录真实路径超出应用隔离区。".to_owned()),
        Err(error) => return fail(result, format!("解析隔离目录失败：{error}")),
    };
    let expected = match manifest_files(&data) {
        Ok(files) => files,
        Err(error) => return fail(result, error),
    };
    if source.exists() {
        if !quarantined.exists() && collect_manifest(source).is_ok_and(|actual| actual == expected)
        {
            data["State"] = serde_json::Value::String("RolledBack".to_owned());
            if let Err(error) = write_manifest_atomically(&manifest, &data) {
                return fail(result, format!("原目录已还原，但清单状态更新失败：{error}"));
            }
            result.quarantine_path = None;
            result.file_count = expected.len();
            result.byte_count = expected
                .values()
                .fold(0u64, |total, (length, _)| total.saturating_add(*length));
            result.succeeded = true;
            result.message = "原目录此前已还原并通过校验；清单状态已同步。".to_owned();
            return result;
        }
        return fail(
            result,
            "原位置已有目录；为避免覆盖，已跳过还原。".to_owned(),
        );
    }
    let actual = match collect_manifest(&quarantined) {
        Ok(files) => files,
        Err(error) => return fail(result, format!("读取隔离目录失败：{error}")),
    };
    if actual != expected {
        return fail(result, "隔离目录与迁移清单不匹配，已阻止还原。".to_owned());
    }
    if let Some(parent) = source.parent() {
        if !parent.is_dir() {
            return fail(result, "原目录的父目录不存在，已跳过还原。".to_owned());
        }
    } else {
        return fail(result, "无法解析原目录父路径。".to_owned());
    }
    if let Err(error) = move_directory(&quarantined, source, &expected) {
        return fail(result, format!("还原原目录失败：{error}"));
    }
    data["State"] = serde_json::Value::String("RolledBack".to_owned());
    if let Err(error) = write_manifest_atomically(&manifest, &data) {
        return fail(result, format!("原目录已还原，但清单状态更新失败：{error}"));
    }
    result.quarantine_path = None;
    result.file_count = expected.len();
    result.byte_count = expected
        .values()
        .fold(0u64, |total, (length, _)| total.saturating_add(*length));
    result.succeeded = true;
    result.message = "原目录已校验还原；目标盘副本保留，未自动删除。".to_owned();
    result
}

#[cfg(windows)]
fn manifest_files(
    data: &serde_json::Value,
) -> Result<std::collections::BTreeMap<String, (u64, String)>, String> {
    let entries = data
        .get("Files")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "迁移清单缺少 Files 数组。".to_owned())?;
    let mut files = std::collections::BTreeMap::new();
    for entry in entries {
        let path = entry
            .get("RelativePath")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "迁移清单文件缺少相对路径。".to_owned())?;
        let relative = std::path::Path::new(path);
        if path.trim().is_empty()
            || relative.is_absolute()
            || relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err("迁移清单含有无效相对路径。".to_owned());
        }
        let length = entry
            .get("ByteCount")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| "迁移清单文件缺少大小。".to_owned())?;
        let hash = entry
            .get("Sha256")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| "迁移清单文件缺少 SHA-256。".to_owned())?;
        if hash.len() != 64 || !hash.chars().all(|character| character.is_ascii_hexdigit()) {
            return Err("迁移清单含有无效 SHA-256。".to_owned());
        }
        if files
            .insert(path.to_owned(), (length, hash.to_owned()))
            .is_some()
        {
            return Err("迁移清单含有重复文件路径。".to_owned());
        }
    }
    Ok(files)
}

#[cfg(windows)]
fn write_manifest_atomically(
    path: &std::path::Path,
    value: &serde_json::Value,
) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&temporary, path).map_err(|error| error.to_string())
}

#[cfg(windows)]
pub(super) fn collect_manifest(
    root: &std::path::Path,
) -> Result<std::collections::BTreeMap<String, (u64, String)>, String> {
    ensure_no_reparse_ancestors(root)?;
    let mut manifest = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for item in std::fs::read_dir(&directory).map_err(|error| error.to_string())? {
            let item = item.map_err(|error| error.to_string())?;
            let path = item.path();
            if is_reparse_point(&path)? {
                return Err(format!("目录包含重解析项：{}", path.display()));
            }
            let metadata = std::fs::metadata(&path).map_err(|error| error.to_string())?;
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|error| error.to_string())?
                    .to_string_lossy()
                    .replace('/', "\\");
                let hash = crate::sha256::sha256_file(&path).map_err(|error| error.to_string())?;
                manifest.insert(relative, (metadata.len(), hash));
            }
        }
    }
    Ok(manifest)
}

#[cfg(windows)]
pub(super) fn copy_tree(source: &std::path::Path, target: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir(target).map_err(|error| error.to_string())?;
    let mut pending = vec![(source.to_path_buf(), target.to_path_buf())];
    while let Some((source_directory, target_directory)) = pending.pop() {
        for item in std::fs::read_dir(&source_directory).map_err(|error| error.to_string())? {
            let item = item.map_err(|error| error.to_string())?;
            let source_path = item.path();
            if is_reparse_point(&source_path)? {
                return Err(format!("复制期间发现重解析项：{}", source_path.display()));
            }
            let target_path = target_directory.join(item.file_name());
            let metadata = std::fs::metadata(&source_path).map_err(|error| error.to_string())?;
            if metadata.is_dir() {
                std::fs::create_dir(&target_path).map_err(|error| error.to_string())?;
                pending.push((source_path, target_path));
            } else if metadata.is_file() {
                std::fs::copy(&source_path, &target_path).map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn copy_tree_with_progress_parallel(
    source: &std::path::Path,
    target: &std::path::Path,
    pause: &app_core::pause_token::PauseToken,
    worker_count: usize,
    on_bytes_copied: &(dyn Fn(u64) + Send + Sync),
) -> Result<(), String> {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Mutex};

    type CopyTask = (std::path::PathBuf, std::path::PathBuf, std::fs::Permissions);
    let worker_count = worker_count.clamp(1, 16);
    std::fs::create_dir(target).map_err(|error| error.to_string())?;
    let (sender, receiver) = mpsc::sync_channel::<CopyTask>(worker_count.saturating_mul(4).max(4));
    let receiver = Mutex::new(receiver);
    let failed = AtomicBool::new(false);
    let worker_error = Mutex::new(None::<String>);
    let walk_error = std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let receiver = &receiver;
            let failed = &failed;
            let worker_error = &worker_error;
            scope.spawn(move || loop {
                let task = match receiver.lock() {
                    Ok(receiver) => receiver.recv(),
                    Err(_) => break,
                };
                let Ok((source_file, target_file, permissions)) = task else {
                    break;
                };
                if failed.load(Ordering::Acquire) {
                    continue;
                }
                let result = (|| {
                    let mut input = std::fs::File::open(&source_file)
                        .map_err(|error| format!("{}：{error}", source_file.display()))?;
                    let mut output = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&target_file)
                        .map_err(|error| format!("{}：{error}", target_file.display()))?;
                    let mut buffer = [0u8; 64 * 1024];
                    loop {
                        pause.wait_if_paused();
                        if failed.load(Ordering::Acquire) {
                            return Err("并行复制因其他文件失败而停止。".to_owned());
                        }
                        let bytes_read = input
                            .read(&mut buffer)
                            .map_err(|error| format!("{}：{error}", source_file.display()))?;
                        if bytes_read == 0 {
                            break;
                        }
                        output
                            .write_all(&buffer[..bytes_read])
                            .map_err(|error| format!("{}：{error}", target_file.display()))?;
                        on_bytes_copied(bytes_read as u64);
                    }
                    output.flush().map_err(|error| error.to_string())?;
                    drop(output);
                    std::fs::set_permissions(&target_file, permissions)
                        .map_err(|error| format!("{}：{error}", target_file.display()))
                })();
                if let Err(error) = result {
                    if error != "并行复制因其他文件失败而停止。" {
                        failed.store(true, Ordering::Release);
                        if let Ok(mut slot) = worker_error.lock() {
                            if slot.is_none() {
                                *slot = Some(error);
                            }
                        }
                    }
                    let _ = std::fs::remove_file(target_file);
                }
            });
        }
        let result = enqueue_tree_copy_tasks(source, target, &sender, &failed);
        drop(sender);
        result
    });
    if let Some(error) = worker_error
        .into_inner()
        .map_err(|_| "并行复制错误状态损坏。".to_owned())?
    {
        return Err(error);
    }
    walk_error
}

#[cfg(windows)]
fn enqueue_tree_copy_tasks(
    source: &std::path::Path,
    target: &std::path::Path,
    sender: &std::sync::mpsc::SyncSender<(
        std::path::PathBuf,
        std::path::PathBuf,
        std::fs::Permissions,
    )>,
    failed: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    for item in std::fs::read_dir(source).map_err(|error| error.to_string())? {
        if failed.load(std::sync::atomic::Ordering::Acquire) {
            return Err("并行复制因文件错误而停止继续扫描。".to_owned());
        }
        let item = item.map_err(|error| error.to_string())?;
        let source_path = item.path();
        if is_reparse_point(&source_path)? {
            return Err(format!("复制期间发现重解析项：{}", source_path.display()));
        }
        let target_path = target.join(item.file_name());
        let metadata = std::fs::metadata(&source_path).map_err(|error| error.to_string())?;
        if metadata.is_dir() {
            std::fs::create_dir(&target_path).map_err(|error| error.to_string())?;
            enqueue_tree_copy_tasks(&source_path, &target_path, sender, failed)?;
        } else if metadata.is_file() {
            sender
                .send((source_path, target_path, metadata.permissions()))
                .map_err(|_| "并行复制工作线程已退出。".to_owned())?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn move_directory(
    source: &std::path::Path,
    target: &std::path::Path,
    expected: &std::collections::BTreeMap<String, (u64, String)>,
) -> Result<(), String> {
    match std::fs::rename(source, target) {
        Ok(()) => match collect_manifest(target) {
            Ok(actual) if &actual == expected => Ok(()),
            verified => {
                let restore = std::fs::rename(target, source);
                match (verified, restore) {
                    (Ok(_), Ok(())) => {
                        Err("隔离目录内容在移动期间发生变化；原目录已恢复。".to_owned())
                    }
                    (Err(error), Ok(())) => Err(format!("隔离目录复核失败；原目录已恢复：{error}")),
                    (Ok(_), Err(restore_error)) => Err(format!(
                        "隔离目录校验不匹配且无法移回源位置；隔离目录保留于 {}：{restore_error}",
                        target.display()
                    )),
                    (Err(error), Err(restore_error)) => Err(format!(
                        "隔离目录复核失败：{error}；移回源位置也失败，隔离目录保留于 {}：{restore_error}",
                        target.display()
                    )),
                }
            }
        },
        Err(rename_error) => {
            if let Err(copy_error) = copy_tree(source, target) {
                return Err(format!("rename: {rename_error}; copy: {copy_error}"));
            }
            let actual = collect_manifest(target)?;
            if &actual != expected {
                let _ = std::fs::remove_dir_all(target);
                return Err("跨卷隔离副本校验失败；原目录保留。".to_owned());
            }
            match collect_manifest(source) {
                Ok(current) if &current == expected => {}
                Ok(_) => {
                    let _ = std::fs::remove_dir_all(target);
                    return Err("源目录在跨卷隔离期间发生变化；源目录保留。".to_owned());
                }
                Err(error) => {
                    let _ = std::fs::remove_dir_all(target);
                    return Err(format!("复核跨卷移动源失败；源目录保留：{error}"));
                }
            }
            if let Err(error) = std::fs::remove_dir_all(source) {
                return Err(format!("隔离副本已校验但清理源目录失败：{error}"));
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
pub(super) fn available_bytes(path: &std::path::Path) -> Result<u64, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let root = path
        .ancestors()
        .last()
        .ok_or_else(|| "无法定位目标盘根目录。".to_owned())?;
    let wide = root
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut available = 0u64;
    let succeeded = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR::from_raw(wide.as_ptr()),
            Some(&mut available),
            None,
            None,
        )
    }
    .as_bool();
    if !succeeded {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(available)
}

#[cfg(windows)]
pub(super) fn path_on_system_drive(path: &std::path::Path) -> bool {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    path.to_string_lossy()
        .get(..2)
        .is_some_and(|root| root.eq_ignore_ascii_case(&drive))
}

#[cfg(windows)]
pub(super) fn path_on_fixed_non_system_drive(path: &std::path::Path) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let text = path.to_string_lossy();
    let Some(drive) = text.get(..2) else {
        return false;
    };
    let root = format!("{}\\", drive);
    let wide = root.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let drive_type = unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) };
    drive_type == 3 && !path_on_system_drive(path)
}

#[cfg(windows)]
pub(super) fn paths_overlap(left: &std::path::Path, right: &std::path::Path) -> bool {
    let left = comparable_path(left);
    let right = comparable_path(right);
    left == right || left.starts_with(&(right.clone() + "\\")) || right.starts_with(&(left + "\\"))
}

#[cfg(windows)]
fn path_within(candidate: &str, root: &str) -> bool {
    let candidate = candidate.trim_end_matches(['\\', '/']).to_lowercase();
    let root = root.trim_end_matches(['\\', '/']).to_lowercase();
    candidate == root || candidate.starts_with(&(root + "\\"))
}

#[cfg(windows)]
fn comparable_path(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

#[cfg(windows)]
fn safe_component(value: &str) -> String {
    let safe = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if safe.is_empty() {
        "unnamed".to_owned()
    } else {
        safe
    }
}

#[cfg(windows)]
fn locate_tool_root() -> Result<std::path::PathBuf, String> {
    if let Ok(executable) = std::env::current_exe() {
        if let Some(root) = executable
            .parent()
            .into_iter()
            .flat_map(std::path::Path::ancestors)
            .find(|ancestor| ancestor.join("configs").is_dir() || ancestor.join("config").is_dir())
        {
            return Ok(root.to_path_buf());
        }
    }
    std::env::current_dir().map_err(|error| error.to_string())
}

#[cfg(windows)]
fn is_reparse_point(path: &std::path::Path) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let wide = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        return Err(format!("读取文件属性失败：{}", path.display()));
    }
    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(windows)]
pub(super) fn ensure_no_reparse_ancestors(path: &std::path::Path) -> Result<(), String> {
    let mut current = Some(path);
    while let Some(component) = current {
        if component.exists() && is_reparse_point(component)? {
            return Err(format!("迁移路径经过重解析点：{}", component.display()));
        }
        current = component.parent();
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::{copy_tree_with_progress_parallel, manifest_files};
    use app_core::pause_token::PauseToken;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn migration_restore_manifest_rejects_path_escape_and_invalid_digest() {
        let escaped = serde_json::json!({
            "Files": [{
                "RelativePath": r"..\outside.exe",
                "ByteCount": 4,
                "Sha256": "a".repeat(64),
            }]
        });
        assert!(manifest_files(&escaped).is_err());

        let invalid_digest = serde_json::json!({
            "Files": [{
                "RelativePath": r"bin\app.exe",
                "ByteCount": 4,
                "Sha256": "not-a-digest",
            }]
        });
        assert!(manifest_files(&invalid_digest).is_err());
    }

    #[test]
    fn parallel_tree_copy_preserves_nested_file_bytes_and_progress_total() {
        let root = std::env::temp_dir().join(format!(
            "antidefender-parallel-copy-{}",
            app_core::operation_id::OperationId::new()
        ));
        let source = root.join("source");
        let target = root.join("target");
        std::fs::create_dir_all(source.join("nested")).unwrap();
        std::fs::write(source.join("one.bin"), [1u8; 3]).unwrap();
        std::fs::write(source.join("nested").join("two.bin"), [2u8; 5]).unwrap();
        std::fs::write(source.join("large.bin"), vec![3u8; 140_000]).unwrap();
        let copied = AtomicU64::new(0);
        copy_tree_with_progress_parallel(&source, &target, &PauseToken::default(), 4, &|delta| {
            copied.fetch_add(delta, Ordering::Relaxed);
        })
        .unwrap();

        assert_eq!(copied.load(Ordering::Relaxed), 140_008);
        assert_eq!(std::fs::read(target.join("one.bin")).unwrap(), [1u8; 3]);
        assert_eq!(
            std::fs::read(target.join("nested").join("two.bin")).unwrap(),
            [2u8; 5]
        );
        assert_eq!(
            std::fs::read(target.join("large.bin")).unwrap(),
            vec![3u8; 140_000]
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
