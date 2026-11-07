use app_core::c_cleaner_leftovers::{
    authorize_uninstall_leftover_selection, UninstallLeftoverAudit, UninstallLeftoverCandidate,
    UninstallLeftoverKind, UninstallLeftoverOperationItem, UninstallLeftoverOperationResult,
};
use app_core::c_cleaner_uninstall::SoftwareUninstallEntry;
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::operation_id::OperationId;

pub fn quarantine_ccleaner_uninstall_leftovers(
    application: &SoftwareUninstallEntry,
    audit: &UninstallLeftoverAudit,
    selected: &[UninstallLeftoverCandidate],
    risk_confirmation: &str,
    cancellation: &CancellationToken,
) -> Result<UninstallLeftoverOperationResult, AppError> {
    authorize_uninstall_leftover_selection(audit, selected, risk_confirmation)?;
    if selected.iter().any(|candidate| {
        !matches!(
            candidate.kind,
            UninstallLeftoverKind::File
                | UninstallLeftoverKind::RegistryKey
                | UninstallLeftoverKind::ScheduledTask
                | UninstallLeftoverKind::Service
        )
    }) {
        return Err(AppError::new(
            "所选项包含无法安全还原的资源类型；请仅选择快照完整的文件、注册表项、计划任务或服务。",
        ));
    }
    #[cfg(windows)]
    {
        quarantine_windows_leftovers(application, selected, cancellation)
    }
    #[cfg(not(windows))]
    {
        let _ = (application, selected, cancellation);
        Err(AppError::new("C Cleaner Plus 残留隔离仅支持 Windows。"))
    }
}

pub fn restore_ccleaner_uninstall_leftovers(
    manifest_path: &str,
) -> Result<UninstallLeftoverOperationResult, AppError> {
    #[cfg(windows)]
    {
        restore_windows_leftovers(manifest_path)
    }
    #[cfg(not(windows))]
    {
        let _ = manifest_path;
        Err(AppError::new("C Cleaner Plus 残留还原仅支持 Windows。"))
    }
}

#[cfg(windows)]
fn quarantine_windows_leftovers(
    application: &SoftwareUninstallEntry,
    selected: &[UninstallLeftoverCandidate],
    cancellation: &CancellationToken,
) -> Result<UninstallLeftoverOperationResult, AppError> {
    require_administrator()?;
    cancellation_check(cancellation)?;
    let fresh = crate::scan_ccleaner_uninstall_leftovers(application, cancellation)?;
    cancellation_check(cancellation)?;
    for candidate in selected {
        if !fresh.candidates.contains(candidate) {
            return Err(AppError::new(format!(
                "残留项在扫描后发生变化或已消失：{}。请重新扫描。",
                candidate.target
            )));
        }
    }

    let run_id = OperationId::new().to_string();
    let mut quarantine_roots = Vec::new();
    for candidate in selected {
        let root = match candidate.kind {
            UninstallLeftoverKind::File => {
                let target = std::path::Path::new(&candidate.target);
                validate_source_target(target, &candidate.snapshot)?;
                quarantine_root(target, &run_id)?
            }
            UninstallLeftoverKind::RegistryKey => {
                if !crate::is_safe_ccleaner_registry_target(&candidate.target)
                    || candidate.snapshot.is_empty()
                {
                    return Err(AppError::new(format!(
                        "注册表残留不在可处置范围或缺少快照：{}。请重新扫描。",
                        candidate.target
                    )));
                }
                registry_quarantine_root(&run_id)?
            }
            UninstallLeftoverKind::ScheduledTask => {
                if !is_valid_scheduled_task_path(&candidate.target) || candidate.snapshot.is_empty()
                {
                    return Err(AppError::new(format!(
                        "计划任务路径无效或缺少任务快照：{}。请重新扫描。",
                        candidate.target
                    )));
                }
                registry_quarantine_root(&run_id)?
            }
            UninstallLeftoverKind::Service => {
                if !crate::ccleaner_uninstall_service::is_safe_ccleaner_service_target(
                    &candidate.target,
                    &candidate.secondary_target,
                ) || candidate.snapshot.is_empty()
                {
                    return Err(AppError::new(format!(
                        "服务 {} 缺少可还原快照或超出范围，未执行处置。",
                        candidate.secondary_target
                    )));
                }
                registry_quarantine_root(&run_id)?
            }
        };
        if !quarantine_roots
            .iter()
            .any(|existing: &std::path::PathBuf| {
                comparable_path(existing) == comparable_path(&root)
            })
        {
            quarantine_roots.push(root);
        }
    }
    prepare_quarantine_roots(&quarantine_roots)?;
    let manifest_paths = quarantine_roots
        .iter()
        .map(|root| root.join("manifest.json"))
        .collect::<Vec<_>>();
    let manifest_path = manifest_paths
        .first()
        .ok_or_else(|| AppError::new("无法创建隔离清单路径。"))?
        .clone();
    let mut records = selected
        .iter()
        .enumerate()
        .map(|(index, candidate)| {
            let quarantine = match candidate.kind {
                UninstallLeftoverKind::File => {
                    quarantine_root(std::path::Path::new(&candidate.target), &run_id)?
                        .join(format!("item-{index:05}"))
                }
                UninstallLeftoverKind::RegistryKey => {
                    registry_quarantine_root(&run_id)?.join(format!("registry-{index:05}.json"))
                }
                UninstallLeftoverKind::ScheduledTask => {
                    registry_quarantine_root(&run_id)?.join(format!("task-{index:05}.xml"))
                }
                UninstallLeftoverKind::Service => {
                    registry_quarantine_root(&run_id)?.join(format!("service-{index:05}.json"))
                }
            };
            Ok(serde_json::json!({
                "Kind": candidate.kind.as_str(),
                "Name": candidate.name,
                "SourceTarget": candidate.target,
                "ServiceName": candidate.secondary_target,
                "Snapshot": candidate.snapshot,
                "QuarantineTarget": quarantine.to_string_lossy(),
                "Moved": false,
                "Restored": false,
                "Message": "Prepared"
            }))
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    write_manifests(&manifest_paths, &run_id, &records)?;
    let mut results = Vec::with_capacity(selected.len());

    for (index, candidate) in selected.iter().enumerate() {
        if let Err(error) = cancellation_check(cancellation) {
            results.extend(selected[index..].iter().map(|remaining| {
                UninstallLeftoverOperationItem {
                    kind: remaining.kind,
                    name: remaining.name.clone(),
                    source_target: remaining.target.clone(),
                    quarantine_target: None,
                    restored: false,
                    message: error.to_string(),
                }
            }));
            break;
        }
        let backup = std::path::PathBuf::from(
            records[index]["QuarantineTarget"]
                .as_str()
                .ok_or_else(|| AppError::new("隔离清单目标路径无效。"))?,
        );
        let action = (|| {
            let backup_root = backup
                .parent()
                .ok_or_else(|| AppError::new("无法解析隔离目录。"))?;
            ensure_no_reparse_ancestors(backup_root)?;
            if !backup_root.is_dir() {
                return Err(AppError::new("预先创建的同卷隔离目录已消失。"));
            }
            if path_entry_exists(&backup)? {
                return Err(AppError::new("隔离目标已存在，拒绝覆盖。"));
            }
            match candidate.kind {
                UninstallLeftoverKind::File => {
                    let source = std::path::Path::new(&candidate.target);
                    validate_source_target(source, &candidate.snapshot)?;
                    records[index]["Moved"] = serde_json::Value::Bool(true);
                    records[index]["Message"] =
                        serde_json::Value::String("Move pending".to_owned());
                    write_manifests(&manifest_paths, &run_id, &records)?;
                    std::fs::rename(source, &backup)
                        .map_err(|error| AppError::new(format!("移动到隔离目录失败：{error}")))?;
                }
                UninstallLeftoverKind::RegistryKey => {
                    let snapshot = crate::capture_ccleaner_registry_snapshot(&candidate.target)?;
                    let fingerprint_bytes = serde_json::to_vec(&snapshot).map_err(|error| {
                        AppError::new(format!("计算注册表残留指纹失败：{error}"))
                    })?;
                    let fingerprint = crate::sha256_bytes(&fingerprint_bytes)?;
                    if fingerprint != candidate.snapshot {
                        return Err(AppError::new("注册表残留在扫描后发生变化，请重新扫描。"));
                    }
                    let backup_bytes = serde_json::to_vec_pretty(&snapshot).map_err(|error| {
                        AppError::new(format!("序列化注册表残留快照失败：{error}"))
                    })?;
                    write_snapshot_backup(&backup, &backup_bytes)?;
                    records[index]["Moved"] = serde_json::Value::Bool(true);
                    records[index]["Message"] =
                        serde_json::Value::String("Delete pending".to_owned());
                    write_manifests(&manifest_paths, &run_id, &records)?;
                    crate::delete_ccleaner_registry_target(&candidate.target, &candidate.snapshot)?;
                }
                UninstallLeftoverKind::ScheduledTask => {
                    let xml = capture_scheduled_task_xml(&candidate.target)?;
                    let fingerprint = crate::sha256_bytes(xml.as_bytes())?;
                    if fingerprint != candidate.snapshot {
                        return Err(AppError::new("计划任务在扫描后发生变化，请重新扫描。"));
                    }
                    write_snapshot_backup(&backup, &encode_task_xml_backup(&xml))?;
                    records[index]["Moved"] = serde_json::Value::Bool(true);
                    records[index]["Message"] =
                        serde_json::Value::String("Delete pending".to_owned());
                    write_manifests(&manifest_paths, &run_id, &records)?;
                    delete_scheduled_task(&candidate.target)?;
                }
                UninstallLeftoverKind::Service => {
                    let snapshot = crate::ccleaner_uninstall_service::capture_service_snapshot(
                        &candidate.secondary_target,
                        &candidate.target,
                    )?;
                    let bytes = serde_json::to_vec(&snapshot)
                        .map_err(|error| AppError::new(format!("序列化服务快照失败：{error}")))?;
                    if crate::sha256_bytes(&bytes)? != candidate.snapshot {
                        return Err(AppError::new("服务在扫描后发生变化，请重新扫描。"));
                    }
                    if bytes.len() > app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES
                    {
                        return Err(AppError::new("服务配置快照超过允许大小，未执行处置。"));
                    }
                    write_snapshot_backup(&backup, &bytes)?;
                    records[index]["Moved"] = serde_json::Value::Bool(true);
                    records[index]["Message"] =
                        serde_json::Value::String("Delete pending".to_owned());
                    write_manifests(&manifest_paths, &run_id, &records)?;
                    crate::ccleaner_uninstall_service::delete_service_if_unchanged(
                        &snapshot,
                        &candidate.target,
                    )?;
                }
            }
            records[index]["Message"] = serde_json::Value::String("Quarantined".to_owned());
            match write_manifests(&manifest_paths, &run_id, &records) {
                Ok(()) => Ok(match candidate.kind {
                    UninstallLeftoverKind::File => "已移动到同卷隔离目录，可通过清单还原。",
                    UninstallLeftoverKind::RegistryKey => {
                        "已备份注册表键树并移除原键，可通过清单还原。"
                    }
                    UninstallLeftoverKind::ScheduledTask => {
                        "已备份任务定义并移除原计划任务，可通过清单还原。"
                    }
                    UninstallLeftoverKind::Service => "已备份服务配置并移除服务，可通过清单还原。",
                }
                .to_owned()),
                Err(error) => Ok(format!(
                    "已移动到隔离目录；清单保留了还原目标，但最终状态写入失败：{error}"
                )),
            }
        })();
        match action {
            Ok(message) => results.push(UninstallLeftoverOperationItem {
                kind: candidate.kind,
                name: candidate.name.clone(),
                source_target: candidate.target.clone(),
                quarantine_target: Some(backup.to_string_lossy().into_owned()),
                restored: false,
                message,
            }),
            Err(error) => {
                records[index]["Moved"] = serde_json::Value::Bool(false);
                records[index]["Message"] = serde_json::Value::String(error.to_string());
                let manifest_update = write_manifests(&manifest_paths, &run_id, &records);
                let message = match manifest_update {
                    Ok(()) => error.to_string(),
                    Err(manifest_error) => format!(
                        "{error}；更新隔离清单失败：{manifest_error}。请保留清单文件并检查源/隔离路径。"
                    ),
                };
                results.push(UninstallLeftoverOperationItem {
                    kind: candidate.kind,
                    name: candidate.name.clone(),
                    source_target: candidate.target.clone(),
                    quarantine_target: None,
                    restored: false,
                    message,
                });
            }
        }
    }

    Ok(UninstallLeftoverOperationResult {
        operation: "Quarantine".to_owned(),
        run_id,
        manifest_path: manifest_path.to_string_lossy().into_owned(),
        manifest_paths: manifest_paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        items: results,
    })
}

#[cfg(windows)]
fn restore_windows_leftovers(
    manifest_path: &str,
) -> Result<UninstallLeftoverOperationResult, AppError> {
    require_administrator()?;
    let manifest = std::path::PathBuf::from(manifest_path);
    let (run_id, _root) = validate_manifest_path(&manifest)?;
    let mut document = read_manifest(&manifest)?;
    let records = document
        .get_mut("Items")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| AppError::new("隔离清单缺少资源列表。"))?;
    if records.len() > app_core::c_cleaner_leftovers::MAX_UNINSTALL_LEFTOVER_CANDIDATES {
        return Err(AppError::new("隔离清单中的资源数量超过允许上限。"));
    }
    let mut results = Vec::with_capacity(records.len());
    for index in 0..records.len() {
        let record = records[index].clone();
        let source_text = required_string(&record, "SourceTarget")?;
        let quarantine_text = required_string(&record, "QuarantineTarget")?;
        let kind = required_string(&record, "Kind")?;
        let name = required_string(&record, "Name")?;
        let moved = record
            .get("Moved")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let restored = record
            .get("Restored")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let source = std::path::PathBuf::from(&source_text);
        let quarantine = std::path::PathBuf::from(&quarantine_text);
        let valid_record = if kind == UninstallLeftoverKind::File.as_str() {
            record_target_is_under_run(&source, &quarantine, &run_id)?
        } else if kind == UninstallLeftoverKind::RegistryKey.as_str() {
            crate::is_safe_ccleaner_registry_target(source_text)
                && registry_backup_is_under_run(&manifest, &quarantine, &run_id)?
        } else if kind == UninstallLeftoverKind::ScheduledTask.as_str() {
            is_valid_scheduled_task_path(source_text)
                && task_backup_is_under_run(&manifest, &quarantine, &run_id)?
        } else if kind == UninstallLeftoverKind::Service.as_str() {
            let service_name = record
                .get("ServiceName")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            crate::ccleaner_uninstall_service::is_safe_ccleaner_service_target(
                source_text,
                service_name,
            ) && service_backup_is_under_run(&manifest, &quarantine, &run_id)?
        } else {
            false
        };
        if !valid_record {
            results.push(operation_item(
                &record,
                false,
                Some(quarantine_text.to_owned()),
                "隔离清单中的源或备份路径越界，已拒绝还原。".to_owned(),
            ));
            continue;
        }
        if restored {
            results.push(operation_item(
                &record,
                true,
                Some(quarantine_text.to_owned()),
                "该项已由先前操作还原。".to_owned(),
            ));
            continue;
        }
        let action = (|| {
            if kind == UninstallLeftoverKind::RegistryKey.as_str() {
                if !moved {
                    return Err(AppError::new("隔离清单未记录注册表删除，不执行还原。"));
                }
                ensure_no_reparse_ancestors(&quarantine)?;
                if is_reparse_point(&quarantine)? {
                    return Err(AppError::new("注册表快照文件是重解析点，拒绝读取。"));
                }
                let contents = read_bounded_file(
                    &quarantine,
                    app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES,
                    "注册表快照",
                )?;
                let snapshot = serde_json::from_slice::<
                    app_core::win11_debloat_backup::Win11DebloatRegistryKeySnapshot,
                >(&contents)
                .map_err(|error| AppError::new(format!("注册表快照格式无效：{error}")))?;
                let snapshot_bytes = serde_json::to_vec(&snapshot)
                    .map_err(|error| AppError::new(format!("校验注册表快照失败：{error}")))?;
                let expected_snapshot = required_string(&record, "Snapshot")?;
                if crate::sha256_bytes(&snapshot_bytes)? != expected_snapshot {
                    return Err(AppError::new("注册表快照指纹校验失败，拒绝还原。"));
                }
                let expected_path = source_text
                    .replace("HKLM\\", "HKEY_LOCAL_MACHINE\\")
                    .replace("HKCU\\", "HKEY_CURRENT_USER\\");
                if snapshot.path != expected_path {
                    return Err(AppError::new("注册表快照与隔离清单目标不匹配。"));
                }
                crate::restore_ccleaner_registry_snapshot(&snapshot)?;
                return Ok("已从注册表键树快照还原。".to_owned());
            }
            if kind == UninstallLeftoverKind::ScheduledTask.as_str() {
                if !moved {
                    return Err(AppError::new("隔离清单未记录计划任务删除，不执行还原。"));
                }
                ensure_no_reparse_ancestors(&quarantine)?;
                if is_reparse_point(&quarantine)? {
                    return Err(AppError::new("计划任务 XML 快照是重解析点，拒绝读取。"));
                }
                let contents =
                    read_bounded_file(&quarantine, 8 * 1024 * 1024 + 2, "计划任务 XML 快照")?;
                let xml = decode_task_xml_backup(&contents)?;
                let expected_snapshot = required_string(&record, "Snapshot")?;
                if crate::sha256_bytes(xml.as_bytes())? != expected_snapshot {
                    return Err(AppError::new("计划任务 XML 快照校验失败，拒绝还原。"));
                }
                create_scheduled_task(source_text, &xml)?;
                return Ok("已从 XML 快照还原计划任务。".to_owned());
            }
            if kind == UninstallLeftoverKind::Service.as_str() {
                if !moved {
                    return Err(AppError::new("隔离清单未记录服务删除，不执行还原。"));
                }
                ensure_no_reparse_ancestors(&quarantine)?;
                if is_reparse_point(&quarantine)? {
                    return Err(AppError::new("服务配置快照是重解析点，拒绝读取。"));
                }
                let contents = read_bounded_file(
                    &quarantine,
                    app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES,
                    "服务配置快照",
                )?;
                let snapshot = serde_json::from_slice::<
                    crate::ccleaner_uninstall_service::CcleanerServiceSnapshot,
                >(&contents)
                .map_err(|error| AppError::new(format!("服务配置快照格式无效：{error}")))?;
                let expected_snapshot = required_string(&record, "Snapshot")?;
                let snapshot_bytes = serde_json::to_vec(&snapshot)
                    .map_err(|error| AppError::new(format!("校验服务配置快照失败：{error}")))?;
                if crate::sha256_bytes(&snapshot_bytes)? != expected_snapshot
                    || snapshot.service_name
                        != record
                            .get("ServiceName")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                {
                    return Err(AppError::new("服务快照指纹或服务身份校验失败，拒绝还原。"));
                }
                crate::ccleaner_uninstall_service::restore_service_snapshot(
                    &snapshot,
                    source_text,
                )?;
                return Ok("已从服务配置和注册表快照还原服务。".to_owned());
            }
            let source_exists = path_entry_exists(&source)?;
            let quarantine_exists = path_entry_exists(&quarantine)?;
            if !moved && source_exists && !quarantine_exists {
                return Ok("源路径仍存在，无需还原。".to_owned());
            }
            if !moved {
                return Err(AppError::new(
                    "隔离清单状态与源/备份文件不一致，未执行还原。",
                ));
            }
            if !quarantine_exists && source_exists {
                return Ok("隔离项已位于原路径，无需重复还原。".to_owned());
            }
            if !quarantine_exists {
                return Err(AppError::new("隔离项不存在，未执行还原。"));
            }
            if source_exists {
                return Err(AppError::new("原路径已存在，拒绝覆盖。"));
            }
            validate_restore_source(&source)?;
            ensure_no_reparse_ancestors(&quarantine)?;
            if is_reparse_point(&quarantine)? {
                return Err(AppError::new("隔离项是重解析点，已拒绝还原。"));
            }
            let parent = source
                .parent()
                .ok_or_else(|| AppError::new("无法解析原路径父目录。"))?;
            if !parent.is_dir() {
                ensure_no_reparse_ancestors(parent)?;
                std::fs::create_dir_all(parent)
                    .map_err(|error| AppError::new(format!("创建原路径父目录失败：{error}")))?;
            }
            ensure_no_reparse_ancestors(parent)?;
            std::fs::rename(&quarantine, &source)
                .map_err(|error| AppError::new(format!("还原隔离项失败：{error}")))?;
            Ok("已还原到原路径。".to_owned())
        })();
        match action {
            Ok(message) => {
                records[index]["Restored"] = serde_json::Value::Bool(true);
                records[index]["Message"] = serde_json::Value::String(message.clone());
                let records_snapshot = records.clone();
                let result_message = match write_manifest(&manifest, &run_id, &records_snapshot) {
                    Ok(()) => message,
                    Err(error) => format!(
                        "{message}；还原已完成，但写回清单失败：{error}。请保留备份文件并记录当前目标状态。"
                    ),
                };
                results.push(UninstallLeftoverOperationItem {
                    kind: kind_from_record(kind),
                    name: name.to_owned(),
                    source_target: source_text.to_owned(),
                    quarantine_target: Some(quarantine_text.to_owned()),
                    restored: true,
                    message: result_message,
                });
            }
            Err(error) => results.push(UninstallLeftoverOperationItem {
                kind: kind_from_record(kind),
                name: name.to_owned(),
                source_target: source_text.to_owned(),
                quarantine_target: Some(quarantine_text.to_owned()),
                restored: false,
                message: error.to_string(),
            }),
        }
    }
    Ok(UninstallLeftoverOperationResult {
        operation: "Restore".to_owned(),
        run_id,
        manifest_path: manifest.to_string_lossy().into_owned(),
        manifest_paths: vec![manifest.to_string_lossy().into_owned()],
        items: results,
    })
}

#[cfg(windows)]
fn write_manifest(
    path: &std::path::Path,
    run_id: &str,
    records: &[serde_json::Value],
) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    ensure_no_reparse_ancestors(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("无法解析隔离清单目录。"))?;
    let temporary = parent.join("manifest.json.tmp");
    ensure_no_reparse_ancestors(&temporary)?;
    let contents = serde_json::to_vec_pretty(&serde_json::json!({
        "Version": 1,
        "RunId": run_id,
        "Items": records,
    }))
    .map_err(|error| AppError::new(format!("生成隔离清单失败：{error}")))?;
    std::fs::write(&temporary, contents)
        .map_err(|error| AppError::new(format!("写入隔离清单临时文件失败：{error}")))?;
    let from = temporary
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let to = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(from.as_ptr()),
            PCWSTR::from_raw(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved.as_bool() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&temporary);
        Err(AppError::new(format!(
            "原子更新隔离清单失败：{}",
            std::io::Error::last_os_error()
        )))
    }
}

#[cfg(windows)]
fn write_manifests(
    paths: &[std::path::PathBuf],
    run_id: &str,
    records: &[serde_json::Value],
) -> Result<(), AppError> {
    for path in paths {
        write_manifest(path, run_id, records).map_err(|error| {
            AppError::new(format!("写入隔离清单 {} 失败：{error}", path.display()))
        })?;
    }
    Ok(())
}

#[cfg(windows)]
fn read_manifest(path: &std::path::Path) -> Result<serde_json::Value, AppError> {
    let content =
        std::fs::read(path).map_err(|error| AppError::new(format!("读取隔离清单失败：{error}")))?;
    serde_json::from_slice(&content)
        .map_err(|error| AppError::new(format!("隔离清单格式无效：{error}")))
}

#[cfg(windows)]
fn validate_manifest_path(
    path: &std::path::Path,
) -> Result<(String, std::path::PathBuf), AppError> {
    let path_text = path.to_string_lossy();
    let (drive_root, _) = split_local_drive(&path_text)?;
    let root = drive_root
        .join("ProgramData")
        .join("AntiDefender")
        .join("quarantine")
        .join("CCleanerLeftovers");
    if path.file_name().and_then(std::ffi::OsStr::to_str) != Some("manifest.json")
        || !path_within(path, &root)
    {
        return Err(AppError::new(
            "隔离清单必须位于 C Cleaner Plus 隔离目录内。",
        ));
    }
    let run_id = path
        .parent()
        .and_then(std::path::Path::file_name)
        .and_then(std::ffi::OsStr::to_str)
        .filter(|value| valid_run_id(value))
        .ok_or_else(|| AppError::new("隔离清单运行编号无效。"))?
        .to_owned();
    let manifest_parent = path.parent().and_then(std::path::Path::parent);
    if !manifest_parent.is_some_and(|parent| comparable_path(parent) == comparable_path(&root)) {
        return Err(AppError::new("隔离清单层级无效。"));
    }
    ensure_no_reparse_ancestors(path)?;
    let document = read_manifest(path)?;
    if document.get("Version").and_then(serde_json::Value::as_u64) != Some(1)
        || document.get("RunId").and_then(serde_json::Value::as_str) != Some(run_id.as_str())
    {
        return Err(AppError::new("隔离清单版本或运行编号不匹配。"));
    }
    Ok((run_id, root))
}

#[cfg(windows)]
fn validate_source_target(path: &std::path::Path, expected_snapshot: &str) -> Result<(), AppError> {
    let text = path.to_string_lossy();
    let (drive_root, _) = split_local_drive(&text)?;
    if path == drive_root || !path_entry_exists(path)? {
        return Err(AppError::new("残留路径不存在或指向卷根目录。"));
    }
    if !is_supported_local_volume_path(&text) {
        return Err(AppError::new("只支持固定磁盘或可移动本地卷上的残留路径。"));
    }
    let windows_root = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| drive_root.join("Windows"));
    if path_within(path, &windows_root) {
        return Err(AppError::new("Windows 系统目录中的候选禁止隔离。"));
    }
    let reserved = quarantine_base(&drive_root);
    if path_within(path, &reserved) || path_within(&reserved, path) {
        return Err(AppError::new("隔离目录本身或其父目录不能作为残留目标。"));
    }
    ensure_no_reparse_ancestors(path)?;
    if is_reparse_point(path)? {
        return Err(AppError::new("重解析点候选禁止隔离。"));
    }
    let current_snapshot = crate::ccleaner_uninstall_leftovers::filesystem_snapshot(&text);
    if expected_snapshot.is_empty() || current_snapshot != expected_snapshot {
        return Err(AppError::new(
            "残留项自扫描后发生变化，已停止处置；请重新扫描。",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn validate_restore_source(path: &std::path::Path) -> Result<(), AppError> {
    let text = path.to_string_lossy();
    let (drive_root, _) = split_local_drive(&text)?;
    if path == drive_root || !is_supported_local_volume_path(&text) {
        return Err(AppError::new("隔离清单中的原路径无效或不属于本地卷。"));
    }
    let windows_root = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| drive_root.join("Windows"));
    if path_within(path, &windows_root) {
        return Err(AppError::new("还原目标位于 Windows 系统目录，拒绝继续。"));
    }
    let reserved = quarantine_base(&drive_root);
    if path_within(path, &reserved) || path_within(&reserved, path) {
        return Err(AppError::new("隔离目录或其父目录不能作为还原目标。"));
    }
    Ok(())
}

#[cfg(windows)]
fn quarantine_root(source: &std::path::Path, run_id: &str) -> Result<std::path::PathBuf, AppError> {
    let text = source.to_string_lossy();
    let (drive_root, _) = split_local_drive(&text)?;
    Ok(quarantine_base(&drive_root).join(run_id))
}

#[cfg(windows)]
fn registry_quarantine_root(run_id: &str) -> Result<std::path::PathBuf, AppError> {
    let system_drive = std::env::var("SystemDrive")
        .map_err(|_| AppError::new("无法确定 Windows 系统盘，不能保存注册表快照。"))?;
    let (drive_root, _) =
        split_local_drive(&format!("{}\\", system_drive.trim_end_matches(['\\', '/'])))?;
    Ok(quarantine_base(&drive_root).join(run_id))
}

#[cfg(windows)]
fn registry_backup_is_under_run(
    manifest: &std::path::Path,
    backup: &std::path::Path,
    run_id: &str,
) -> Result<bool, AppError> {
    snapshot_backup_is_under_run(manifest, backup, run_id, "registry-", ".json")
}

#[cfg(windows)]
fn task_backup_is_under_run(
    manifest: &std::path::Path,
    backup: &std::path::Path,
    run_id: &str,
) -> Result<bool, AppError> {
    snapshot_backup_is_under_run(manifest, backup, run_id, "task-", ".xml")
}

#[cfg(windows)]
fn service_backup_is_under_run(
    manifest: &std::path::Path,
    backup: &std::path::Path,
    run_id: &str,
) -> Result<bool, AppError> {
    snapshot_backup_is_under_run(manifest, backup, run_id, "service-", ".json")
}

#[cfg(windows)]
fn snapshot_backup_is_under_run(
    manifest: &std::path::Path,
    backup: &std::path::Path,
    run_id: &str,
    prefix: &str,
    extension: &str,
) -> Result<bool, AppError> {
    let _ = manifest
        .parent()
        .ok_or_else(|| AppError::new("隔离清单缺少运行目录。"))?;
    let expected_run = registry_quarantine_root(run_id)?;
    Ok(backup
        .parent()
        .is_some_and(|parent| comparable_path(parent) == comparable_path(&expected_run))
        && backup
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|name| {
                name.strip_prefix(prefix).is_some_and(|suffix| {
                    suffix.len() == 5 + extension.len()
                        && suffix.ends_with(extension)
                        && suffix[..5]
                            .chars()
                            .all(|character| character.is_ascii_digit())
                })
            }))
}

#[cfg(windows)]
fn is_valid_scheduled_task_path(path: &str) -> bool {
    if !path.starts_with('\\') || path.len() > 1024 || path.contains('\0') {
        return false;
    }
    let segments = path[1..].split('\\').collect::<Vec<_>>();
    !segments.is_empty()
        && segments.iter().all(|segment| {
            !segment.is_empty()
                && *segment != "."
                && *segment != ".."
                && !segment.chars().any(char::is_control)
        })
}

#[cfg(windows)]
fn capture_scheduled_task_xml(task_path: &str) -> Result<String, AppError> {
    use windows::core::BSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, VARIANT,
    };
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};

    if !is_valid_scheduled_task_path(task_path) {
        return Err(AppError::new("计划任务路径无效，拒绝读取。"));
    }
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| AppError::new(format!("初始化计划任务 COM 失败：{error}")))?;
    let _apartment = TaskOperationComApartment;
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| AppError::new(format!("连接本机计划任务服务失败：{error}")))?;
    let empty: VARIANT = unsafe { std::mem::zeroed() };
    unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) }
        .map_err(|error| AppError::new(format!("连接本机计划任务服务失败：{error}")))?;
    let relative = &task_path[1..];
    let (folder_path, task_name) = match relative.rsplit_once('\\') {
        Some((folder, name)) => (format!("\\{folder}"), name),
        None => ("\\".to_owned(), relative),
    };
    let folder = unsafe { service.GetFolder(&BSTR::from(folder_path.as_str())) }
        .map_err(|error| AppError::new(format!("打开计划任务目录失败：{error}")))?;
    let task = unsafe { folder.GetTask(&BSTR::from(task_name)) }
        .map_err(|error| AppError::new(format!("重新读取计划任务失败：{error}")))?;
    let xml = unsafe { task.Xml() }
        .map_err(|error| AppError::new(format!("读取计划任务 XML 失败：{error}")))?
        .to_string();
    if xml.is_empty() || xml.len() > 4 * 1024 * 1024 {
        return Err(AppError::new("计划任务 XML 为空或超过 4 MiB 快照上限。"));
    }
    Ok(xml)
}

#[cfg(windows)]
struct TaskOperationComApartment;

#[cfg(windows)]
impl Drop for TaskOperationComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn encode_task_xml_backup(xml: &str) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xfe];
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

#[cfg(windows)]
fn decode_task_xml_backup(bytes: &[u8]) -> Result<String, AppError> {
    if bytes.len() < 4 || bytes[0..2] != [0xff, 0xfe] || (bytes.len() - 2) % 2 != 0 {
        return Err(AppError::new("计划任务 XML 快照编码无效。"));
    }
    let units = bytes[2..]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    let xml = String::from_utf16(&units)
        .map_err(|error| AppError::new(format!("计划任务 XML 快照 UTF-16 无效：{error}")))?;
    if !(xml.trim_start().starts_with("<?xml") || xml.trim_start().starts_with("<Task"))
        || !xml.contains("</Task>")
    {
        return Err(AppError::new("计划任务 XML 快照结构无效。"));
    }
    Ok(xml)
}

#[cfg(windows)]
fn delete_scheduled_task(task_path: &str) -> Result<(), AppError> {
    super::kudu_task_scheduler::delete_task_path(task_path).map_err(AppError::new)
}

#[cfg(windows)]
fn create_scheduled_task(task_path: &str, xml: &str) -> Result<(), AppError> {
    if !is_valid_scheduled_task_path(task_path) {
        return Err(AppError::new("计划任务还原路径无效。"));
    }
    let logon_type = task_xml_logon_type(xml)?;
    super::kudu_task_scheduler::register_task_xml(task_path, xml, logon_type).map_err(AppError::new)
}

#[cfg(windows)]
fn task_xml_logon_type(
    xml: &str,
) -> Result<windows::Win32::System::TaskScheduler::TASK_LOGON_TYPE, AppError> {
    use quick_xml::events::Event;
    use quick_xml::Reader;
    use windows::Win32::System::TaskScheduler::{
        TASK_LOGON_GROUP, TASK_LOGON_INTERACTIVE_TOKEN, TASK_LOGON_NONE, TASK_LOGON_S4U,
        TASK_LOGON_SERVICE_ACCOUNT,
    };

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut depth = 0usize;
    let mut principals_depth = None;
    let mut principal_depth = None;
    let mut principal_count = 0usize;
    let mut reading_logon_type = false;
    let mut logon_type_count = 0usize;
    let mut logon_type = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                depth = depth.saturating_add(1);
                let name = element.local_name().as_ref().to_vec();
                if name == b"Principals" {
                    if principals_depth.replace(depth).is_some() {
                        return Err(AppError::new("计划任务 XML 包含重复 Principal 容器。"));
                    }
                } else if name == b"Principal" && principals_depth == Some(depth - 1) {
                    principal_count = principal_count.saturating_add(1);
                    if principal_count > 1 {
                        return Err(AppError::new(
                            "无法无歧义还原包含多个 Principal 的计划任务。",
                        ));
                    }
                    principal_depth = Some(depth);
                } else if name == b"LogonType" && principal_depth == Some(depth - 1) {
                    logon_type_count = logon_type_count.saturating_add(1);
                    if logon_type_count > 1 {
                        return Err(AppError::new("计划任务 XML 包含重复登录类型。"));
                    }
                    reading_logon_type = true;
                }
            }
            Ok(Event::End(element)) => {
                let name = element.local_name().as_ref().to_vec();
                if name == b"LogonType" {
                    reading_logon_type = false;
                } else if name == b"Principal" && principal_depth == Some(depth) {
                    principal_depth = None;
                } else if name == b"Principals" && principals_depth == Some(depth) {
                    principals_depth = None;
                }
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Text(text)) if reading_logon_type => {
                let decoded = text
                    .decode()
                    .map_err(|_| AppError::new("计划任务登录类型无法解码。"))?;
                logon_type.push_str(&decoded);
            }
            Ok(Event::CData(text)) if reading_logon_type => {
                let decoded = text
                    .decode()
                    .map_err(|_| AppError::new("计划任务登录类型无法解码。"))?;
                logon_type.push_str(&decoded);
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => {
                return Err(AppError::new(format!(
                    "计划任务 XML 登录主体格式无效：{error}"
                )))
            }
        }
    }

    if principal_count != 1 || logon_type_count != 1 {
        return Err(AppError::new(
            "计划任务快照缺少唯一主体或登录类型，拒绝还原。",
        ));
    }
    let logon_type = logon_type.trim();
    match logon_type {
        "None" => Ok(TASK_LOGON_NONE),
        "S4U" => Ok(TASK_LOGON_S4U),
        "InteractiveToken" => Ok(TASK_LOGON_INTERACTIVE_TOKEN),
        "Group" => Ok(TASK_LOGON_GROUP),
        "ServiceAccount" => Ok(TASK_LOGON_SERVICE_ACCOUNT),
        "Password" | "InteractiveTokenOrPassword" => Err(AppError::new(
            "该计划任务依赖未保存在 XML 中的账户密码，拒绝尝试无密码还原。",
        )),
        _ => Err(AppError::new(format!(
            "计划任务登录类型 {logon_type:?} 不受支持，拒绝还原。"
        ))),
    }
}

#[cfg(windows)]
fn write_snapshot_backup(path: &std::path::Path, bytes: &[u8]) -> Result<(), AppError> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| AppError::new(format!("创建快照文件失败：{error}")))?;
    file.write_all(bytes)
        .map_err(|error| AppError::new(format!("写入快照文件失败：{error}")))?;
    file.sync_all()
        .map_err(|error| AppError::new(format!("同步快照文件失败：{error}")))
}

#[cfg(windows)]
fn read_bounded_file(
    path: &std::path::Path,
    maximum_bytes: usize,
    label: &str,
) -> Result<Vec<u8>, AppError> {
    use std::io::Read;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取{label}文件信息失败：{error}")))?;
    if !metadata.file_type().is_file() || metadata.len() > maximum_bytes as u64 {
        return Err(AppError::new(format!(
            "{label}不是普通文件或超过大小限制。"
        )));
    }
    let file = std::fs::File::open(path)
        .map_err(|error| AppError::new(format!("打开{label}文件失败：{error}")))?;
    let mut contents = Vec::with_capacity(metadata.len() as usize);
    file.take(maximum_bytes as u64 + 1)
        .read_to_end(&mut contents)
        .map_err(|error| AppError::new(format!("读取{label}文件失败：{error}")))?;
    if contents.len() > maximum_bytes {
        return Err(AppError::new(format!("{label}超过大小限制。")));
    }
    Ok(contents)
}

#[cfg(windows)]
fn quarantine_base(drive_root: &std::path::Path) -> std::path::PathBuf {
    drive_root
        .join("ProgramData")
        .join("AntiDefender")
        .join("quarantine")
        .join("CCleanerLeftovers")
}

#[cfg(windows)]
fn prepare_quarantine_roots(roots: &[std::path::PathBuf]) -> Result<(), AppError> {
    for root in roots {
        ensure_no_reparse_ancestors(root)?;
        if path_entry_exists(root)? {
            return Err(AppError::new("隔离运行编号冲突，拒绝覆盖已有隔离目录。"));
        }
    }
    let mut created = Vec::new();
    for root in roots {
        let parent = root
            .parent()
            .ok_or_else(|| AppError::new("无法解析隔离目录父路径。"))?;
        ensure_no_reparse_ancestors(parent)?;
        std::fs::create_dir_all(parent)
            .map_err(|error| AppError::new(format!("创建隔离目录父路径失败：{error}")))?;
        ensure_no_reparse_ancestors(parent)?;
        if let Err(error) = std::fs::create_dir(root) {
            for created_root in created.iter().rev() {
                let _ = std::fs::remove_dir(created_root);
            }
            return Err(AppError::new(format!("创建同卷隔离目录失败：{error}")));
        }
        created.push(root.clone());
    }
    for root in roots {
        ensure_no_reparse_ancestors(root)?;
    }
    Ok(())
}

#[cfg(windows)]
fn path_entry_exists(path: &std::path::Path) -> Result<bool, AppError> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(AppError::new(format!(
            "检查路径状态失败 {}：{error}",
            path.display()
        ))),
    }
}

#[cfg(windows)]
fn split_local_drive(path: &str) -> Result<(std::path::PathBuf, char), AppError> {
    let bytes = path.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
        || path[2..].contains(':')
        || path.starts_with("\\\\")
        || std::path::Path::new(path).components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(AppError::new("只接受规范的本地绝对路径。"));
    }
    let letter = bytes[0] as char;
    Ok((std::path::PathBuf::from(format!("{}:\\", letter)), letter))
}

#[cfg(windows)]
fn path_within(path: &std::path::Path, root: &std::path::Path) -> bool {
    let path = comparable_path(path);
    let root = comparable_path(root);
    path == root || path.starts_with(&(root + "\\"))
}

#[cfg(windows)]
fn comparable_path(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

#[cfg(windows)]
fn is_supported_local_volume_path(value: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};

    let bytes = value.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return false;
    }
    let root = format!("{}:\\\0", (bytes[0] as char).to_ascii_uppercase());
    let wide = root.encode_utf16().collect::<Vec<_>>();
    matches!(
        unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) },
        DRIVE_FIXED | DRIVE_REMOVABLE
    )
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(path: &std::path::Path) -> Result<(), AppError> {
    let mut current = Some(path);
    while let Some(component) = current {
        if path_entry_exists(component)? && is_reparse_point(component)? {
            return Err(AppError::new(format!(
                "路径经过重解析点：{}",
                component.display()
            )));
        }
        current = component.parent();
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(path: &std::path::Path) -> Result<bool, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let wide = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        return Err(AppError::new(format!(
            "读取文件属性失败：{}",
            path.display()
        )));
    }
    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(windows)]
fn require_administrator() -> Result<(), AppError> {
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        Ok(())
    } else {
        Err(AppError::new("隔离或还原残留需要以管理员身份运行。"))
    }
}

#[cfg(windows)]
fn cancellation_check(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("残留隔离已取消。"))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn valid_run_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-')
}

#[cfg(windows)]
fn required_string<'a>(record: &'a serde_json::Value, key: &str) -> Result<&'a str, AppError> {
    record
        .get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new(format!("隔离清单字段 {key} 缺失或无效。")))
}

#[cfg(windows)]
fn operation_item(
    record: &serde_json::Value,
    restored: bool,
    quarantine_target: Option<String>,
    message: String,
) -> UninstallLeftoverOperationItem {
    UninstallLeftoverOperationItem {
        kind: kind_from_record(
            record
                .get("Kind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default(),
        ),
        name: record["Name"].as_str().unwrap_or("未知项").to_owned(),
        source_target: record["SourceTarget"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        quarantine_target,
        restored,
        message,
    }
}

#[cfg(windows)]
fn kind_from_record(value: &str) -> UninstallLeftoverKind {
    match value {
        value if value == UninstallLeftoverKind::RegistryKey.as_str() => {
            UninstallLeftoverKind::RegistryKey
        }
        value if value == UninstallLeftoverKind::Service.as_str() => UninstallLeftoverKind::Service,
        value if value == UninstallLeftoverKind::ScheduledTask.as_str() => {
            UninstallLeftoverKind::ScheduledTask
        }
        _ => UninstallLeftoverKind::File,
    }
}

#[cfg(windows)]
fn record_target_is_under_run(
    source: &std::path::Path,
    quarantine: &std::path::Path,
    run_id: &str,
) -> Result<bool, AppError> {
    let source_text = source.to_string_lossy();
    let (source_drive, source_letter) = split_local_drive(&source_text)?;
    let quarantine_text = quarantine.to_string_lossy();
    let (quarantine_drive, quarantine_letter) = split_local_drive(&quarantine_text)?;
    let expected_quarantine = quarantine_base(&source_drive).join(run_id);
    Ok(source_letter.eq_ignore_ascii_case(&quarantine_letter)
        && comparable_path(&quarantine_drive) == comparable_path(&source_drive)
        && quarantine
            .parent()
            .is_some_and(|parent| comparable_path(parent) == comparable_path(&expected_quarantine))
        && quarantine
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|name| {
                name.strip_prefix("item-").is_some_and(|suffix| {
                    suffix.len() == 5 && suffix.chars().all(|character| character.is_ascii_digit())
                })
            }))
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn local_target_paths_reject_unc_and_parent_traversal() {
        use super::split_local_drive;

        assert!(split_local_drive(r"C:\Program Files\Example").is_ok());
        assert!(split_local_drive(r"\\server\share\Example").is_err());
        assert!(split_local_drive(r"C:\Apps\..\Windows").is_err());
        assert!(split_local_drive("relative\\Example").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn manifest_entries_must_point_to_the_same_volume_run_directory() {
        use super::record_target_is_under_run;
        use std::path::Path;

        let source = Path::new(r"D:\Users\Example\AppData\Local\Example");
        let backup =
            Path::new(r"D:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\item-00001");
        assert!(record_target_is_under_run(source, backup, "a1-1").unwrap());
        assert!(!record_target_is_under_run(
            source,
            Path::new(r"C:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\item-00001"),
            "a1-1"
        )
        .unwrap());
        assert!(!record_target_is_under_run(
            source,
            Path::new(r"D:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\item-0001"),
            "a1-1"
        )
        .unwrap());
        assert!(record_target_is_under_run(
            source,
            Path::new(
                r"D:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\..\item-00001"
            ),
            "a1-1"
        )
        .is_err());
    }

    #[cfg(windows)]
    #[test]
    fn registry_snapshots_must_be_directly_inside_the_run_directory() {
        use super::registry_backup_is_under_run;
        use std::path::Path;

        let manifest = Path::new(
            r"C:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\manifest.json",
        );
        let registry_backup = super::registry_quarantine_root("a1-1")
            .unwrap()
            .join("registry-00001.json");
        assert!(registry_backup_is_under_run(manifest, &registry_backup, "a1-1").unwrap());
        assert!(!registry_backup_is_under_run(
            manifest,
            Path::new(r"C:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\..\registry-00001.json"),
            "a1-1"
        )
        .unwrap());
        assert!(!registry_backup_is_under_run(
            manifest,
            Path::new(r"C:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\backup.json"),
            "a1-1"
        )
        .unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn scheduled_task_paths_and_xml_snapshots_are_bounded_and_round_trip() {
        use super::{decode_task_xml_backup, encode_task_xml_backup, is_valid_scheduled_task_path};

        assert!(is_valid_scheduled_task_path(r"\Vendor\Product\Update"));
        assert!(is_valid_scheduled_task_path(r"\Update"));
        assert!(!is_valid_scheduled_task_path(r"Vendor\Product\Update"));
        assert!(!is_valid_scheduled_task_path(r"\Vendor\..\Task"));
        assert!(!is_valid_scheduled_task_path(r"\Vendor\\Task"));

        let xml = r#"<?xml version="1.0" encoding="UTF-16"?><Task></Task>"#;
        let bytes = encode_task_xml_backup(xml);
        assert_eq!(decode_task_xml_backup(&bytes).unwrap(), xml);
        assert!(decode_task_xml_backup(b"<Task></Task>").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn task_xml_snapshot_paths_are_limited_to_system_quarantine_run() {
        use super::{registry_quarantine_root, task_backup_is_under_run};
        use std::path::Path;

        let manifest = Path::new(
            r"C:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\manifest.json",
        );
        let backup = registry_quarantine_root("a1-1")
            .unwrap()
            .join("task-00001.xml");
        assert!(task_backup_is_under_run(manifest, &backup, "a1-1").unwrap());
        assert!(!task_backup_is_under_run(
            manifest,
            &backup.parent().unwrap().join("other.xml"),
            "a1-1"
        )
        .unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn service_snapshot_paths_are_limited_to_system_quarantine_run() {
        use super::{registry_quarantine_root, service_backup_is_under_run};
        use std::path::Path;

        let manifest = Path::new(
            r"C:\ProgramData\AntiDefender\quarantine\CCleanerLeftovers\a1-1\manifest.json",
        );
        let backup = registry_quarantine_root("a1-1")
            .unwrap()
            .join("service-00001.json");
        assert!(service_backup_is_under_run(manifest, &backup, "a1-1").unwrap());
        assert!(!service_backup_is_under_run(
            manifest,
            &backup.parent().unwrap().join("registry-00001.json"),
            "a1-1"
        )
        .unwrap());
    }
}
