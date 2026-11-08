use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_driver_manager::{
    find_superseded_drivers, parse_enum_drivers, parse_enum_drivers_xml, partition_ignored_updates,
    validate_driver_package_name, validate_windows_update_id, KuduDriverActionError,
    KuduDriverActionResult, KuduDriverApplyRequest, KuduDriverBindingState, KuduDriverCleanRequest,
    KuduDriverEnumerationMode, KuduDriverExportItemResult, KuduDriverExportItemStatus,
    KuduDriverExportRequest, KuduDriverExportResult, KuduDriverExportSelection,
    KuduDriverIgnoreResult, KuduDriverManagerProvider, KuduDriverPackage, KuduDriverProgress,
    KuduDriverProgressPhase, KuduDriverRestoreRequest, KuduDriverScanResult, KuduDriverUpdate,
    KuduDriverUpdateScanResult, RawKuduDriver, MAX_KUDU_DRIVER_EXPORT_COUNT,
};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCAN_TIMEOUT: Duration = Duration::from_secs(120);
const PACKAGE_DELETE_TIMEOUT: Duration = Duration::from_secs(30);
const WINDOWS_UPDATE_TIMEOUT: Duration = Duration::from_secs(600);
const WINDOWS_UPDATE_WUA_TIMEOUT: Duration = Duration::from_secs(120);
const WINDOWS_UPDATE_RESULT_PENDING_PREFIX: &str = "Windows Update 结果待定：";
const SIGNED_DRIVER_WMI_TIMEOUT: Duration = Duration::from_secs(8);
const SIGNED_DRIVER_WMI_ENUM_TIMEOUT_MS: i32 = 250;
const MAX_COMMAND_OUTPUT: usize = 16 * 1024 * 1024;
const MAX_CLEAN_PACKAGE_COUNT: usize = 500;
const MAX_DRIVER_PACKAGE_COUNT: usize = 20_000;
const MAX_ACTIVE_DRIVER_ROWS: usize = 50_000;
const MAX_SIGNED_DRIVER_INFO_ROWS: usize = 50_000;
const MAX_WUA_SCAN_OUTPUT: usize = MAX_COMMAND_OUTPUT;
const MAX_WUA_FIELD_UTF16_BYTES: usize = MAX_WUA_SCAN_OUTPUT / 60;
const MAX_HARDWARE_IDS_PER_DRIVER: usize = 256;
const MAX_DRIVER_REGISTRY_VALUE_BYTES: usize = 64 * 1024;
const MAX_DRIVER_REGISTRY_TOTAL_BYTES: usize = 2 * 1024 * 1024;
const MAX_DRIVER_FOLDER_COUNT_PER_PACKAGE: usize = 4_096;
const DRIVER_EXPORT_TIMEOUT: Duration = Duration::from_secs(120);
const DRIVER_EXPORT_TOTAL_TIMEOUT: Duration = Duration::from_secs(1800);

#[derive(Clone)]
pub struct WindowsKuduDriverManager {
    settings: Arc<dyn KuduSettingsProvider>,
    backup_root: PathBuf,
}

impl WindowsKuduDriverManager {
    pub fn new(settings: Arc<dyn KuduSettingsProvider>, backup_root: PathBuf) -> Self {
        Self {
            settings,
            backup_root,
        }
    }

    fn scan_packages_internal(
        &self,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverScanResult, String> {
        let never_cancel = || false;
        let (raw_drivers, enumeration_mode) =
            self.enumerate_packages_internal(progress, &never_cancel)?;
        (progress)(make_progress(
            KuduDriverProgressPhase::Analyzing,
            0,
            raw_drivers.len(),
            "正在识别当前绑定的驱动…",
            0,
        ));
        let active_names_result = self.read_active_driver_names();
        let binding_known = active_names_result.is_ok();
        let active_names = active_names_result.unwrap_or_default();
        let folders = self.read_oem_folder_map().unwrap_or_default();
        let stale = if binding_known {
            find_superseded_drivers(&raw_drivers, &active_names)
        } else {
            HashSet::new()
        };
        let mut packages = Vec::with_capacity(raw_drivers.len());
        for (index, driver) in raw_drivers.iter().enumerate() {
            (progress)(make_progress(
                KuduDriverProgressPhase::Measuring,
                index + 1,
                raw_drivers.len(),
                format!(
                    "{} · {} ({})",
                    driver.provider, driver.class_name, driver.version
                ),
                percent(index + 1, raw_drivers.len()),
            ));
            let (folder_path, measured_size) = folders
                .get(&driver.published_name.to_ascii_lowercase())
                .map(|items| measure_driver_package_folders(items))
                .unwrap_or_default();
            let size_known = measured_size.is_some();
            let size_bytes = measured_size.unwrap_or_default();
            let binding_state = if !binding_known {
                KuduDriverBindingState::Unknown
            } else if active_names.contains(&driver.published_name.to_ascii_lowercase()) {
                KuduDriverBindingState::BoundToDeviceRecord
            } else {
                KuduDriverBindingState::NoDeviceRecord
            };
            let is_current = !stale.contains(&driver.published_name.to_ascii_lowercase());
            packages.push(KuduDriverPackage {
                id: make_id(&driver.published_name, &driver.version),
                published_name: driver.published_name.clone(),
                original_name: driver.original_name.clone(),
                provider: driver.provider.clone(),
                class_name: driver.class_name.clone(),
                version: driver.version.clone(),
                date: driver.date.clone(),
                signer: driver.signer.clone(),
                folder_path,
                size_bytes,
                size_known,
                binding_state,
                is_current,
                selected: !is_current,
            });
        }
        let stale_packages = packages.iter().filter(|package| !package.is_current);
        let total_stale_size = stale_packages
            .clone()
            .filter(|package| package.size_known)
            .map(|package| package.size_bytes)
            .sum();
        let total_stale_count = stale_packages.count();
        Ok(KuduDriverScanResult {
            total_current_count: packages.len().saturating_sub(total_stale_count),
            packages,
            total_stale_size,
            total_stale_count,
            enumeration_mode,
        })
    }

    fn enumerate_packages_internal(
        &self,
        progress: &dyn Fn(KuduDriverProgress),
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<(Vec<RawKuduDriver>, KuduDriverEnumerationMode), String> {
        if is_cancelled() {
            return Err("驱动库存复核已取消。".to_owned());
        }
        (progress)(make_progress(
            KuduDriverProgressPhase::Enumerating,
            0,
            0,
            "正在枚举驱动程序包…",
            0,
        ));
        let structured_result = run_native_cancelable(
            "pnputil.exe",
            &["/enum-drivers", "/format", "xml"],
            SCAN_TIMEOUT,
            MAX_COMMAND_OUTPUT,
            is_cancelled,
        );
        let structured_failure = match structured_result {
            Ok(output) if output.cancelled => {
                return Err("驱动库存复核已取消。".to_owned());
            }
            Ok(output) if output.exit_code == Some(0) => {
                match parse_enum_drivers_xml(&output.stdout) {
                    Ok(drivers) => {
                        return Ok((drivers, KuduDriverEnumerationMode::StructuredXml));
                    }
                    Err(error) => format!("结构化输出不可用：{error}"),
                }
            }
            Ok(output) => command_error("枚举第三方驱动包结构化清单", &output),
            Err(error) => format!("枚举第三方驱动包结构化清单失败：{error}"),
        };
        if is_cancelled() {
            return Err("驱动库存复核已取消。".to_owned());
        }
        let legacy_output = match run_native_cancelable(
            "pnputil.exe",
            &["/enum-drivers"],
            SCAN_TIMEOUT,
            MAX_COMMAND_OUTPUT,
            is_cancelled,
        ) {
            Ok(output) if output.cancelled => {
                return Err("驱动库存复核已取消。".to_owned());
            }
            Ok(output) if output.exit_code == Some(0) => output.stdout,
            first_attempt => {
                if is_cancelled() {
                    return Err("驱动库存复核已取消。".to_owned());
                }
                let first_error = match first_attempt {
                    Ok(output) => command_error("枚举第三方驱动包", &output),
                    Err(error) => format!("枚举第三方驱动包失败：{error}"),
                };
                match run_native_cancelable(
                    "pnputil.exe",
                    &["-e"],
                    SCAN_TIMEOUT,
                    MAX_COMMAND_OUTPUT,
                    is_cancelled,
                ) {
                    Ok(output) if output.cancelled => {
                        return Err("驱动库存复核已取消。".to_owned());
                    }
                    Ok(output) if output.exit_code == Some(0) => output.stdout,
                    Ok(output) => {
                        return Err(format!(
                            "PnPUtil 结构化与兼容枚举均失败。结构化路径：{structured_failure}；现代文本：{first_error}；旧式文本：{}",
                            command_error("枚举第三方驱动包", &output)
                        ));
                    }
                    Err(error) => {
                        return Err(format!(
                            "PnPUtil 结构化与兼容枚举均失败。结构化路径：{structured_failure}；现代文本：{first_error}；旧式文本失败：{error}"
                        ));
                    }
                }
            }
        };
        let raw_drivers = parse_enum_drivers(&legacy_output);
        let listed_published_names = legacy_output
            .lines()
            .filter_map(|line| line.split_once(':').map(|(_, value)| value.trim()))
            .filter(|value| validate_driver_package_name(value))
            .map(str::to_ascii_lowercase)
            .collect::<HashSet<_>>();
        let parsed_published_names = raw_drivers
            .iter()
            .map(|driver| driver.published_name.to_ascii_lowercase())
            .collect::<HashSet<_>>();
        if listed_published_names.is_empty()
            || listed_published_names.len() != raw_drivers.len()
            || listed_published_names != parsed_published_names
        {
            return Err(format!(
                "PnPUtil 清单的包名记录与可解析记录不一致（记录 {} 项、解析 {} 项）；结构化 XML 不可用（{structured_failure}），不能区分真实空库存与本地化/格式变化，未将其报告为空列表。",
                listed_published_names.len(),
                raw_drivers.len()
            ));
        }
        if raw_drivers.len() > MAX_DRIVER_PACKAGE_COUNT {
            return Err(format!(
                "驱动包数量超过安全上限 {MAX_DRIVER_PACKAGE_COUNT}，已拒绝显示不完整清单。"
            ));
        }
        Ok((raw_drivers, KuduDriverEnumerationMode::LegacyTextFallback))
    }

    fn read_active_driver_names(&self) -> Result<HashSet<String>, String> {
        read_active_driver_names_wmi()
    }

    fn read_oem_folder_map(
        &self,
    ) -> Result<std::collections::HashMap<String, Vec<String>>, String> {
        read_oem_folder_map_registry()
    }

    fn scan_updates_internal(
        &self,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverUpdateScanResult, String> {
        let started = Instant::now();
        if self.driver_updates_disabled()? {
            return Ok(KuduDriverUpdateScanResult {
                updates: Vec::new(),
                ignored_updates: Vec::new(),
                total_available: 0,
                scan_duration_ms: elapsed_ms(started),
                updates_disabled: true,
            });
        }
        (progress)(make_progress(
            KuduDriverProgressPhase::CheckingUpdates,
            0,
            0,
            "正在查询 Windows Update 驱动程序更新…",
            0,
        ));
        let raw = read_windows_update_driver_rows()?;
        // Keep Windows Update enumeration independent from the optional current-driver WMI
        // enrichment. Missing WMI data must not suppress otherwise valid update rows.
        let signed_drivers = read_signed_driver_update_info_wmi().unwrap_or_default();
        let ignored_ids = self.ignored_update_ids()?;
        let mut updates = raw
            .into_iter()
            .map(|row| {
                let installed = signed_drivers.iter().find(|driver| {
                    driver
                        .hardware_ids
                        .iter()
                        // PowerShell's original `-eq` is case-insensitive by default. Preserve
                        // that matching behavior for ASCII hardware identifiers.
                        .any(|hardware_id| hardware_id.eq_ignore_ascii_case(&row.device_id))
                });
                KuduDriverUpdate {
                    id: make_id(&row.update_id, &row.available_version),
                    update_id: row.update_id,
                    device_name: nonempty(row.device_name, "Unknown Device"),
                    device_id: row.device_id,
                    class_name: nonempty(row.class_name, "Unknown"),
                    current_version: installed
                        .map(|driver| driver.version.clone())
                        .unwrap_or_default(),
                    current_date: installed
                        .map(|driver| driver.date.clone())
                        .unwrap_or_default(),
                    available_version: row.available_version,
                    available_date: row.available_date,
                    provider: nonempty(row.provider, "Unknown"),
                    update_title: row.update_title,
                    download_size: row.download_size,
                    selected: true,
                    is_hidden: row.is_hidden,
                }
            })
            .collect::<Vec<_>>();
        // Windows Update may return malformed identifiers. Keep rows visible for diagnosis but
        // mark them unselectable by clearing their identifier; `apply` validates again.
        for update in &mut updates {
            if !validate_windows_update_id(&update.update_id) {
                update.selected = false;
            }
        }
        let (updates, ignored_updates) = partition_ignored_updates(updates, &ignored_ids);
        Ok(KuduDriverUpdateScanResult {
            total_available: updates.len(),
            updates,
            ignored_updates,
            scan_duration_ms: elapsed_ms(started),
            updates_disabled: false,
        })
    }

    fn driver_updates_disabled(&self) -> Result<bool, String> {
        windows_driver_updates_disabled()
    }

    fn ignored_update_ids(&self) -> Result<Vec<String>, String> {
        let config = self.settings.read_config()?.unwrap_or_else(|| json!({}));
        Ok(config
            .get("settings")
            .and_then(|settings| settings.get("ignoredDriverUpdates"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|value| validate_windows_update_id(value))
            .map(str::to_owned)
            .collect())
    }

    fn persist_ignored_update(&self, update_id: &str, ignored: bool) -> Result<(), String> {
        if !validate_windows_update_id(update_id) {
            return Err("Windows Update 标识符格式无效。".to_owned());
        }
        let ignored_ids = self.ignored_update_ids()?;
        let next =
            app_core::kudu_driver_manager::set_ignored_update_id(&ignored_ids, update_id, ignored);
        self.settings
            .update_setting("settings.ignoredDriverUpdates", json!(next))
            .map_err(|error| format!("保存驱动更新忽略列表失败：{error}"))?;
        Ok(())
    }

    fn change_update_hidden(&self, update_id: &str, ignored: bool) -> Result<bool, String> {
        if !validate_windows_update_id(update_id) {
            return Err("Windows Update 标识符格式无效。".to_owned());
        }
        let safe_id = update_id.to_owned();
        run_wua_worker(
            "驱动更新隐藏状态同步",
            "同步状态未知；只读搜索或隐藏状态写入可能仍在后台结束，本次未报告成功。",
            move || change_windows_update_hidden_com(&safe_id, ignored),
        )
    }

    fn create_backup_directory(&self) -> Result<PathBuf, String> {
        if self.backup_root.as_os_str().is_empty() || !self.backup_root.is_absolute() {
            return Err("驱动回滚目录必须是非空绝对路径。".to_owned());
        }
        fs::create_dir_all(&self.backup_root)
            .map_err(|error| format!("创建驱动回滚目录失败：{error}"))?;
        let metadata = fs::symlink_metadata(&self.backup_root)
            .map_err(|error| format!("读取驱动回滚目录失败：{error}"))?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err("驱动回滚目录必须是普通目录，不能是符号链接。".to_owned());
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("读取系统时间失败：{error}"))?
            .as_nanos();
        let path = self
            .backup_root
            .join(format!("driver-rollback-{}-{now}", std::process::id()));
        fs::create_dir(&path).map_err(|error| format!("创建本次驱动回滚快照失败：{error}"))?;
        Ok(path)
    }

    fn export_driver(&self, name: &str, backup_directory: &Path) -> Result<String, String> {
        if !validate_driver_package_name(name) {
            return Err("驱动包名称无效。".to_owned());
        }
        let package_backup = backup_directory.join(name.to_ascii_lowercase());
        fs::create_dir(&package_backup)
            .map_err(|error| format!("创建单个驱动的回滚子目录失败：{error}"))?;
        let backup_path = package_backup.to_string_lossy().into_owned();
        let output = run_native(
            "pnputil.exe",
            &["/export-driver", name, &backup_path],
            PACKAGE_DELETE_TIMEOUT,
            2 * 1024 * 1024,
        )?;
        if output.exit_code != Some(0) {
            return Err(command_error("导出驱动回滚副本", &output));
        }
        find_inf_file(&package_backup)?
            .ok_or_else(|| "pnputil 未生成可验证的 INF 回滚副本。".to_owned())
            .map(|path| path.to_string_lossy().into_owned())
    }

    fn export_packages_internal(
        &self,
        request: &KuduDriverExportRequest,
        progress: &dyn Fn(KuduDriverProgress),
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<KuduDriverExportResult, String> {
        if !request.confirmed {
            return Err("驱动包导出未获得明确确认，未创建导出目录。".to_owned());
        }
        if request.packages.is_empty() || request.packages.len() > MAX_KUDU_DRIVER_EXPORT_COUNT {
            return Err(format!(
                "单次需要选择 1 至 {MAX_KUDU_DRIVER_EXPORT_COUNT} 个驱动包。"
            ));
        }
        let mut names = HashSet::new();
        for package in &request.packages {
            if !validate_driver_package_name(&package.published_name)
                || !names.insert(package.published_name.to_ascii_lowercase())
            {
                return Err("导出清单包含无效或重复的 OEM INF 名称，未创建导出目录。".to_owned());
            }
        }
        let target_directory = validate_driver_export_target(&request.target_directory)?;
        let total_started = Instant::now();
        let inventory = match self.enumerate_packages_internal(progress, is_cancelled) {
            Ok((inventory, _enumeration_mode)) => inventory,
            Err(error) if is_cancelled() => {
                return Ok(KuduDriverExportResult {
                    output_directory: String::new(),
                    items: request
                        .packages
                        .iter()
                        .map(|package| {
                            export_item(
                                &package.published_name,
                                KuduDriverExportItemStatus::Cancelled,
                                String::new(),
                                None,
                                Some(error.clone()),
                            )
                        })
                        .collect(),
                    cancelled: true,
                });
            }
            Err(error) => return Err(error),
        };

        let mut result_items = Vec::with_capacity(request.packages.len());
        let mut valid_packages = Vec::new();
        for selected in &request.packages {
            match inventory.iter().find(|package| {
                package
                    .published_name
                    .eq_ignore_ascii_case(&selected.published_name)
            }) {
                Some(current) if export_identity_matches(selected, current) => {
                    valid_packages.push(selected);
                }
                Some(_) => result_items.push(export_item(
                    &selected.published_name,
                    KuduDriverExportItemStatus::SkippedChanged,
                    String::new(),
                    None,
                    Some("驱动包身份信息自库存扫描后发生变化，已跳过。".to_owned()),
                )),
                None => result_items.push(export_item(
                    &selected.published_name,
                    KuduDriverExportItemStatus::SkippedChanged,
                    String::new(),
                    None,
                    Some("驱动包已不在当前第三方驱动库存中，已跳过。".to_owned()),
                )),
            }
        }
        if valid_packages.is_empty() {
            return Ok(KuduDriverExportResult {
                output_directory: String::new(),
                items: result_items,
                cancelled: false,
            });
        }

        let output_root = if let Some(output_directory) = request.output_directory.as_deref() {
            let path =
                resolve_confirmed_driver_export_directory(&target_directory, output_directory)?;
            fs::create_dir(&path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    "已确认的驱动导出目录已存在；为避免覆盖，未导出文件。".to_owned()
                } else {
                    format!("创建已确认的驱动导出目录失败：{error}")
                }
            })?;
            path
        } else {
            create_unique_driver_export_directory(&target_directory)?
        };
        let output_root_text = output_root.to_string_lossy().into_owned();
        let mut exported_count = 0usize;
        let mut terminal = false;
        for (index, selected) in valid_packages.iter().enumerate() {
            if is_cancelled() {
                result_items.extend(valid_packages[index..].iter().map(|package| {
                    export_item(
                        &package.published_name,
                        KuduDriverExportItemStatus::Cancelled,
                        String::new(),
                        None,
                        Some("导出已取消，尚未处理此包。".to_owned()),
                    )
                }));
                return Ok(KuduDriverExportResult {
                    output_directory: output_root_text,
                    items: result_items,
                    cancelled: true,
                });
            }
            if total_started.elapsed() >= DRIVER_EXPORT_TOTAL_TIMEOUT {
                result_items.extend(valid_packages[index..].iter().map(|package| {
                    export_item(
                        &package.published_name,
                        KuduDriverExportItemStatus::NotAttempted,
                        String::new(),
                        None,
                        Some("驱动包导出达到 30 分钟总时限，未处理此包。".to_owned()),
                    )
                }));
                break;
            }
            (progress)(make_progress(
                KuduDriverProgressPhase::Exporting,
                index,
                valid_packages.len(),
                format!("正在导出 {}…", selected.published_name),
                percent(index, valid_packages.len()),
            ));
            let package_directory = output_root.join(selected.published_name.to_ascii_lowercase());
            if let Err(error) = fs::create_dir(&package_directory) {
                result_items.push(export_item(
                    &selected.published_name,
                    KuduDriverExportItemStatus::Failed,
                    package_directory.to_string_lossy().into_owned(),
                    None,
                    Some(format!("创建驱动包导出目录失败：{error}")),
                ));
                continue;
            }
            let package_directory_text = package_directory.to_string_lossy().into_owned();
            let canceled_or_timed_out =
                || is_cancelled() || total_started.elapsed() >= DRIVER_EXPORT_TOTAL_TIMEOUT;
            let _output = match run_native_cancelable(
                "pnputil.exe",
                &[
                    "/export-driver",
                    &selected.published_name,
                    &package_directory_text,
                ],
                DRIVER_EXPORT_TIMEOUT,
                4 * 1024 * 1024,
                &canceled_or_timed_out,
            ) {
                Ok(output) if output.cancelled => {
                    let user_cancelled = is_cancelled();
                    let status = if user_cancelled {
                        KuduDriverExportItemStatus::Cancelled
                    } else {
                        KuduDriverExportItemStatus::Failed
                    };
                    let message = if user_cancelled {
                        "当前驱动包导出已取消；已生成的文件会保留。".to_owned()
                    } else {
                        "驱动包导出达到 30 分钟总时限；已生成的文件会保留。".to_owned()
                    };
                    result_items.push(export_item(
                        &selected.published_name,
                        status,
                        package_directory_text,
                        None,
                        Some(message),
                    ));
                    let remaining_status = if user_cancelled {
                        KuduDriverExportItemStatus::Cancelled
                    } else {
                        KuduDriverExportItemStatus::NotAttempted
                    };
                    let remaining_message = if user_cancelled {
                        "导出已取消，尚未处理此包。"
                    } else {
                        "导出达到总时限，尚未处理此包。"
                    };
                    result_items.extend(valid_packages[index + 1..].iter().map(|package| {
                        export_item(
                            &package.published_name,
                            remaining_status,
                            String::new(),
                            None,
                            Some(remaining_message.to_owned()),
                        )
                    }));
                    terminal = user_cancelled;
                    break;
                }
                Ok(output) if output.exit_code == Some(0) => output,
                Ok(output) => {
                    result_items.push(export_item(
                        &selected.published_name,
                        KuduDriverExportItemStatus::Failed,
                        package_directory_text,
                        None,
                        Some(command_error("导出驱动包", &output)),
                    ));
                    continue;
                }
                Err(error) => {
                    result_items.push(export_item(
                        &selected.published_name,
                        KuduDriverExportItemStatus::Failed,
                        package_directory_text,
                        None,
                        Some(error),
                    ));
                    continue;
                }
            };
            let expected_original = (!validate_driver_package_name(&selected.original_name))
                .then_some(selected.original_name.as_str());
            let verified_inf = match find_inf_file_matching(&package_directory, expected_original) {
                Ok(Some(path)) => match fs::symlink_metadata(&path) {
                    Ok(metadata)
                        if metadata.is_file()
                            && !is_reparse_point(&metadata)
                            && metadata.len() > 0 =>
                    {
                        Ok(path.to_string_lossy().into_owned())
                    }
                    Ok(_) => Err("导出的 INF 不是非空普通文件。".to_owned()),
                    Err(error) => Err(format!("读取导出的 INF 失败：{error}")),
                },
                Ok(None) => Err("PnPUtil 返回成功，但没有找到可验证的 INF 文件。".to_owned()),
                Err(error) => Err(error),
            };
            match verified_inf {
                Ok(path) => {
                    exported_count += 1;
                    result_items.push(export_item(
                        &selected.published_name,
                        KuduDriverExportItemStatus::Exported,
                        package_directory_text,
                        Some(path),
                        None,
                    ));
                }
                Err(error) => result_items.push(export_item(
                    &selected.published_name,
                    KuduDriverExportItemStatus::Failed,
                    package_directory_text,
                    None,
                    Some(format!("{error} 导出文件已保留。")),
                )),
            }
        }
        (progress)(make_progress(
            KuduDriverProgressPhase::Exporting,
            exported_count,
            request.packages.len(),
            if terminal {
                "驱动包导出已取消。"
            } else {
                "驱动包导出结束。"
            },
            percent(result_items.len(), request.packages.len()),
        ));
        Ok(KuduDriverExportResult {
            output_directory: output_root_text,
            items: result_items,
            cancelled: terminal,
        })
    }

    fn delete_driver(&self, name: &str) -> Result<(), String> {
        let output = run_native(
            "pnputil.exe",
            &["/delete-driver", name],
            PACKAGE_DELETE_TIMEOUT,
            2 * 1024 * 1024,
        )?;
        if output.exit_code == Some(0) {
            Ok(())
        } else {
            Err(command_error("删除过期驱动包", &output))
        }
    }

    fn clean_packages_internal(
        &self,
        request: &KuduDriverCleanRequest,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverActionResult, String> {
        if !request.confirmed {
            return Err("驱动程序变更未获得明确确认，未执行任何操作。".to_owned());
        }
        if request.published_names.len() > MAX_CLEAN_PACKAGE_COUNT {
            return Err(format!(
                "单次最多清理 {MAX_CLEAN_PACKAGE_COUNT} 个指定驱动包。"
            ));
        }
        if request.published_names.is_empty() {
            return Ok(empty_action_result());
        }

        // Folder lookup is only used for the legacy `spaceRecovered` estimate. The old IPC
        // implementation also treats registry lookup failures as a zero-size result.
        let folders = self.read_oem_folder_map().unwrap_or_default();
        let mut result = empty_action_result();
        let mut backup_directory = None;
        let mut backup_directory_unavailable = false;

        for (index, name) in request.published_names.iter().enumerate() {
            (progress)(make_progress(
                KuduDriverProgressPhase::Analyzing,
                index,
                request.published_names.len(),
                format!("正在检查 {name}…"),
                percent(index, request.published_names.len()),
            ));
            if !validate_driver_package_name(name) {
                result.failed += 1;
                result.errors.push(KuduDriverActionError {
                    item: name.clone(),
                    reason: "Invalid driver package name".to_owned(),
                });
                continue;
            }

            // Re-query before every removal. If binding state cannot be read, fail closed;
            // pnputil remains a final guard against a device becoming active after this check.
            let active_names = match self.read_active_driver_names() {
                Ok(names) => names,
                Err(_) => {
                    result.failed += 1;
                    result.errors.push(KuduDriverActionError {
                        item: name.clone(),
                        reason: "无法确认驱动是否正在使用，已跳过删除。".to_owned(),
                    });
                    continue;
                }
            };
            if active_names.contains(&name.to_ascii_lowercase()) {
                result.failed += 1;
                result.errors.push(KuduDriverActionError {
                    item: name.clone(),
                    reason: "Driver is currently in use by a device".to_owned(),
                });
                continue;
            }

            if backup_directory.is_none() && !backup_directory_unavailable {
                match self.create_backup_directory() {
                    Ok(directory) => backup_directory = Some(directory),
                    Err(_) => backup_directory_unavailable = true,
                }
            }
            let Some(backup_directory) = backup_directory.as_deref() else {
                result.failed += 1;
                result.errors.push(KuduDriverActionError {
                    item: name.clone(),
                    reason: "拒绝删除驱动，因为安全回滚位置不可用。".to_owned(),
                });
                continue;
            };

            let (_, measured_size) = folders
                .get(&name.to_ascii_lowercase())
                .map(|items| measure_driver_package_folders(items))
                .unwrap_or_default();
            match self.export_driver(name, backup_directory) {
                Ok(inf_path) => {
                    result.rollback_backups.push(inf_path);
                    match self.delete_driver(name) {
                        Ok(()) => {
                            result.removed += 1;
                            if let Some(size_bytes) = measured_size {
                                result.space_recovered =
                                    result.space_recovered.saturating_add(size_bytes);
                            } else {
                                result.space_recovered_complete = false;
                            }
                        }
                        Err(error) => {
                            result.failed += 1;
                            result.errors.push(KuduDriverActionError {
                                item: name.clone(),
                                reason: normalize_driver_clean_error(&error),
                            });
                        }
                    }
                }
                Err(_) => {
                    result.failed += 1;
                    result.errors.push(KuduDriverActionError {
                        item: name.clone(),
                        reason: "删除前未能导出可验证的回滚副本，已跳过删除。".to_owned(),
                    });
                }
            }
        }
        (progress)(make_progress(
            KuduDriverProgressPhase::Analyzing,
            request.published_names.len(),
            request.published_names.len(),
            "指定驱动包清理结束。",
            100,
        ));
        Ok(result)
    }

    fn install_updates(
        &self,
        update_ids: &[String],
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<(usize, usize, bool, Vec<KuduDriverActionError>), String> {
        if update_ids.is_empty() {
            return Ok((0, 0, false, Vec::new()));
        }
        if self.driver_updates_disabled()? {
            return Err(
                "Windows 已设置排除驱动程序更新；为遵从系统策略，拒绝安装驱动更新。".to_owned(),
            );
        }
        if update_ids.len() > 500 || update_ids.iter().any(|id| !validate_windows_update_id(id)) {
            return Err("所选 Windows Update 驱动程序列表无效。".to_owned());
        }
        let operation_started = Instant::now();
        (progress)(make_progress(
            KuduDriverProgressPhase::Downloading,
            0,
            update_ids.len(),
            "正在准备驱动程序更新…",
            0,
        ));
        let selected_ids = update_ids.to_vec();
        let prepared = run_wua_download_worker(
            WINDOWS_UPDATE_TIMEOUT,
            selected_ids.len(),
            progress,
            move |progress_sender, cancellation| {
                download_selected_driver_updates_com(selected_ids, progress_sender, cancellation)
            },
        )?;
        let mut errors = prepared.errors;
        if prepared.downloaded_ids.is_empty() {
            (progress)(make_progress(
                KuduDriverProgressPhase::Installing,
                update_ids.len(),
                update_ids.len(),
                "下载复核已结束，没有可安装的成功下载项；未执行安装。",
                100,
            ));
            return Ok((0, errors.len(), false, errors));
        }
        let remaining = WINDOWS_UPDATE_TIMEOUT.saturating_sub(operation_started.elapsed());
        if remaining.is_zero() {
            return Err(format!(
                "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}下载阶段已结束，但安装未启动。"
            ));
        }
        if self.driver_updates_disabled()? {
            return Err(
                "下载已完成，但 Windows 驱动更新策略现已关闭；为遵从当前系统策略，未启动安装。"
                    .to_owned(),
            );
        }
        (progress)(make_progress(
            KuduDriverProgressPhase::Installing,
            0,
            prepared.downloaded_ids.len(),
            "下载已核验，正在提交 Windows Update 安装…",
            0,
        ));
        let selected_ids = prepared.downloaded_ids.clone();
        let (installed, reboot_required, install_errors) = run_wua_install_worker(
            remaining,
            selected_ids.len(),
            progress,
            move |progress_sender, cancellation| {
                install_selected_driver_updates_com(selected_ids, progress_sender, cancellation)
            },
        )?;
        errors.extend(install_errors);
        (progress)(make_progress(
            KuduDriverProgressPhase::Installing,
            installed
                .saturating_add(errors.len())
                .min(prepared.downloaded_ids.len()),
            prepared.downloaded_ids.len(),
            "Windows Update 驱动程序安装结束。",
            100,
        ));
        Ok((installed, errors.len(), reboot_required, errors))
    }
}

impl KuduDriverManagerProvider for WindowsKuduDriverManager {
    fn scan_packages(
        &self,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverScanResult, String> {
        self.scan_packages_internal(progress)
    }

    fn scan_updates(
        &self,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverUpdateScanResult, String> {
        self.scan_updates_internal(progress)
    }

    fn set_update_ignored(
        &self,
        update_id: &str,
        ignored: bool,
    ) -> Result<KuduDriverIgnoreResult, String> {
        self.persist_ignored_update(update_id, ignored)?;
        let (windows_update_hidden, error) = match self.change_update_hidden(update_id, ignored) {
            Ok(hidden) => (hidden, None),
            Err(error) => (false, Some(error)),
        };
        Ok(KuduDriverIgnoreResult {
            windows_update_hidden,
            error: error.or_else(|| {
                (!windows_update_hidden)
                    .then(|| "本机 Windows Update 未找到该项；Kudu 忽略设置仍已保存。".to_owned())
            }),
        })
    }

    fn list_rollback_backups(&self) -> Result<Vec<String>, String> {
        list_rollback_inf_paths(&self.backup_root)
    }

    fn apply(
        &self,
        request: &KuduDriverApplyRequest,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverActionResult, String> {
        if !request.confirmed {
            return Err("驱动程序变更未获得明确确认，未执行任何操作。".to_owned());
        }
        if request.update_ids.len() > 500
            || request
                .update_ids
                .iter()
                .any(|id| !validate_windows_update_id(id))
            || request.stale_published_names.len() > 500
            || request
                .stale_published_names
                .iter()
                .any(|name| !validate_driver_package_name(name))
        {
            return Err("所选驱动程序变更清单无效。".to_owned());
        }
        let mut result = KuduDriverActionResult {
            installed: 0,
            removed: 0,
            failed: 0,
            reboot_required: false,
            space_recovered: 0,
            space_recovered_complete: true,
            rollback_backups: Vec::new(),
            errors: Vec::new(),
        };
        if !request.update_ids.is_empty() {
            let mut update_result_pending = false;
            match self.install_updates(&request.update_ids, progress) {
                Ok((installed, failed, reboot_required, errors)) => {
                    result.installed = installed;
                    result.failed += failed;
                    result.reboot_required = reboot_required;
                    result.errors.extend(errors);
                }
                Err(error) => {
                    update_result_pending = error.starts_with(WINDOWS_UPDATE_RESULT_PENDING_PREFIX);
                    if !update_result_pending {
                        result.failed += request.update_ids.len();
                    }
                    result.errors.push(KuduDriverActionError {
                        item: if update_result_pending {
                            "Windows Update 结果待定".to_owned()
                        } else {
                            "Windows Update".to_owned()
                        },
                        reason: error,
                    });
                }
            }
            if update_result_pending {
                // Do not delete stale driver packages while WUA may still be completing an
                // installation request whose final state has not been observed.
                return Ok(result);
            }
        }
        if request.stale_published_names.is_empty() {
            return Ok(result);
        }

        // Re-query the entire inventory before deleting anything. This rejects stale UI lists
        // and preserves packages which became bound since the user reviewed the dialog.
        let fresh = self.scan_packages_internal(progress)?;
        let stale = fresh
            .packages
            .iter()
            .filter(|package| !package.is_current)
            .map(|package| package.published_name.to_ascii_lowercase())
            .collect::<HashSet<_>>();
        let active = self.read_active_driver_names()?;
        let backup_directory = match self.create_backup_directory() {
            Ok(path) => path,
            Err(error) => {
                for name in &request.stale_published_names {
                    result.failed += 1;
                    result.errors.push(KuduDriverActionError {
                        item: name.clone(),
                        reason: format!("拒绝删除驱动，因为回滚位置不可用：{error}"),
                    });
                }
                return Ok(result);
            }
        };
        let mut unique = HashSet::new();
        for name in &request.stale_published_names {
            if !unique.insert(name.to_ascii_lowercase()) {
                continue;
            }
            if !stale.contains(&name.to_ascii_lowercase()) {
                result.failed += 1;
                result.errors.push(KuduDriverActionError {
                    item: name.clone(),
                    reason: "驱动包已不再满足过期判定，或未在当前清单中找到；为保护设备未删除。"
                        .to_owned(),
                });
                continue;
            }
            if active.contains(&name.to_ascii_lowercase()) {
                result.failed += 1;
                result.errors.push(KuduDriverActionError {
                    item: name.clone(),
                    reason: "驱动程序当前已绑定到设备。".to_owned(),
                });
                continue;
            }
            match self.export_driver(name, &backup_directory) {
                Ok(inf_path) => {
                    result.rollback_backups.push(inf_path);
                    match self.delete_driver(name) {
                        Ok(()) => {
                            result.removed += 1;
                            if let Some(package) = fresh
                                .packages
                                .iter()
                                .find(|package| package.published_name.eq_ignore_ascii_case(name))
                            {
                                if package.size_known {
                                    result.space_recovered =
                                        result.space_recovered.saturating_add(package.size_bytes);
                                } else {
                                    result.space_recovered_complete = false;
                                }
                            } else {
                                result.space_recovered_complete = false;
                            }
                        }
                        Err(error) => {
                            result.failed += 1;
                            result.errors.push(KuduDriverActionError {
                                item: name.clone(),
                                reason: error,
                            });
                        }
                    }
                }
                Err(error) => {
                    result.failed += 1;
                    result.errors.push(KuduDriverActionError {
                        item: name.clone(),
                        reason: format!("删除前未能导出回滚副本，已跳过删除：{error}"),
                    });
                }
            }
        }
        Ok(result)
    }

    fn clean_packages(
        &self,
        request: &KuduDriverCleanRequest,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverActionResult, String> {
        self.clean_packages_internal(request, progress)
    }

    fn restore_exported_driver(
        &self,
        request: &KuduDriverRestoreRequest,
        progress: &dyn Fn(KuduDriverProgress),
    ) -> Result<KuduDriverActionResult, String> {
        if !request.confirmed {
            return Err("恢复驱动未获得明确确认，未执行任何操作。".to_owned());
        }
        let path = validate_exported_inf_path(&self.backup_root, &request.exported_inf_path)?;
        (progress)(make_progress(
            KuduDriverProgressPhase::Installing,
            0,
            1,
            format!(
                "正在从回滚副本恢复 {}…",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            0,
        ));
        let path_text = path.to_string_lossy().into_owned();
        let output = run_native(
            "pnputil.exe",
            &["/add-driver", &path_text, "/install"],
            WINDOWS_UPDATE_TIMEOUT,
            4 * 1024 * 1024,
        )?;
        if output.exit_code != Some(0) {
            return Ok(KuduDriverActionResult {
                failed: 1,
                errors: vec![KuduDriverActionError {
                    item: path.to_string_lossy().into_owned(),
                    reason: command_error("从回滚副本恢复驱动", &output),
                }],
                ..empty_action_result()
            });
        }
        (progress)(make_progress(
            KuduDriverProgressPhase::Installing,
            1,
            1,
            "驱动程序已提交到 Windows Driver Store。",
            100,
        ));
        Ok(KuduDriverActionResult {
            installed: 1,
            ..empty_action_result()
        })
    }

    fn export_packages(
        &self,
        request: &KuduDriverExportRequest,
        progress: &dyn Fn(KuduDriverProgress),
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<KuduDriverExportResult, String> {
        self.export_packages_internal(request, progress, is_cancelled)
    }
}

pub fn resolve_kudu_driver_backup_root(
    settings: &dyn KuduSettingsProvider,
) -> Result<PathBuf, String> {
    let config = settings.read_config()?.unwrap_or(Value::Null);
    if let Some(path) = config
        .get("settings")
        .and_then(|settings| settings.get("backupPath"))
        .and_then(Value::as_str)
    {
        let configured = PathBuf::from(path);
        if !path.is_empty() && configured.is_absolute() {
            return Ok(configured);
        }
    }
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "无法读取当前用户目录，不能定位 Kudu 备份。".to_owned())?;
    Ok(profile.join("Documents").join("Kudu Backups"))
}

fn normalize_driver_clean_error(error: &str) -> String {
    if error.to_ascii_lowercase().contains("in use") {
        "Driver is currently in use by a device".to_owned()
    } else {
        "Windows 驱动管理器拒绝删除该驱动包。".to_owned()
    }
}

fn empty_action_result() -> KuduDriverActionResult {
    KuduDriverActionResult {
        installed: 0,
        removed: 0,
        failed: 0,
        reboot_required: false,
        space_recovered: 0,
        space_recovered_complete: true,
        rollback_backups: Vec::new(),
        errors: Vec::new(),
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
struct RawUpdate {
    update_id: String,
    device_name: String,
    device_id: String,
    class_name: String,
    available_version: String,
    available_date: String,
    provider: String,
    update_title: String,
    download_size: String,
    is_hidden: bool,
}

struct WuaDownloadedUpdateSet {
    downloaded_ids: Vec<String>,
    errors: Vec<KuduDriverActionError>,
}

#[windows::core::implement(windows::Win32::System::UpdateAgent::IDownloadProgressChangedCallback)]
struct WuaDownloadProgressCallback {
    progress_sender: mpsc::SyncSender<KuduDriverProgress>,
    total: usize,
}

#[allow(non_snake_case)]
impl windows::Win32::System::UpdateAgent::IDownloadProgressChangedCallback_Impl
    for WuaDownloadProgressCallback
{
    fn Invoke(
        &self,
        _download_job: Option<&windows::Win32::System::UpdateAgent::IDownloadJob>,
        callback_args: Option<
            &windows::Win32::System::UpdateAgent::IDownloadProgressChangedCallbackArgs,
        >,
    ) -> windows::core::Result<()> {
        let Some(callback_args) = callback_args else {
            return Ok(());
        };
        let Ok(download_progress) = (unsafe { callback_args.Progress() }) else {
            return Ok(());
        };
        let percent = unsafe { download_progress.PercentComplete() }.unwrap_or(0);
        let current_update = unsafe { download_progress.CurrentUpdateIndex() }
            .map(|index| {
                if index < 0 {
                    0
                } else {
                    (index as usize + 1).min(self.total)
                }
            })
            .unwrap_or(0);
        let _ = self.progress_sender.try_send(make_progress(
            KuduDriverProgressPhase::Downloading,
            current_update,
            self.total,
            format!(
                "Windows Update 正在下载 {current_update}/{}（进度为 WUA 估算）。",
                self.total
            ),
            percent.clamp(0, 100) as usize,
        ));
        Ok(())
    }
}

#[windows::core::implement(windows::Win32::System::UpdateAgent::IDownloadCompletedCallback)]
struct WuaDownloadCompletedCallback {
    progress_sender: mpsc::SyncSender<KuduDriverProgress>,
    total: usize,
}

#[allow(non_snake_case)]
impl windows::Win32::System::UpdateAgent::IDownloadCompletedCallback_Impl
    for WuaDownloadCompletedCallback
{
    fn Invoke(
        &self,
        _download_job: Option<&windows::Win32::System::UpdateAgent::IDownloadJob>,
        _callback_args: Option<
            &windows::Win32::System::UpdateAgent::IDownloadCompletedCallbackArgs,
        >,
    ) -> windows::core::Result<()> {
        let _ = self.progress_sender.try_send(make_progress(
            KuduDriverProgressPhase::Downloading,
            self.total,
            self.total,
            "Windows Update 下载阶段已完成，正在核对逐项结果。",
            100,
        ));
        Ok(())
    }
}

#[windows::core::implement(
    windows::Win32::System::UpdateAgent::IInstallationProgressChangedCallback
)]
struct WuaInstallProgressCallback {
    progress_sender: mpsc::SyncSender<KuduDriverProgress>,
    total: usize,
}

#[allow(non_snake_case)]
impl windows::Win32::System::UpdateAgent::IInstallationProgressChangedCallback_Impl
    for WuaInstallProgressCallback
{
    fn Invoke(
        &self,
        _installation_job: Option<&windows::Win32::System::UpdateAgent::IInstallationJob>,
        callback_args: Option<
            &windows::Win32::System::UpdateAgent::IInstallationProgressChangedCallbackArgs,
        >,
    ) -> windows::core::Result<()> {
        let Some(callback_args) = callback_args else {
            return Ok(());
        };
        let Ok(install_progress) = (unsafe { callback_args.Progress() }) else {
            return Ok(());
        };
        let percent = unsafe { install_progress.PercentComplete() }.unwrap_or(0);
        let current_update = unsafe { install_progress.CurrentUpdateIndex() }
            .map(|index| {
                if index < 0 {
                    0
                } else {
                    (index as usize + 1).min(self.total)
                }
            })
            .unwrap_or(0);
        let _ = self.progress_sender.try_send(make_progress(
            KuduDriverProgressPhase::Installing,
            current_update,
            self.total,
            format!(
                "Windows Update 正在安装 {current_update}/{}（进度为 WUA 估算）。",
                self.total
            ),
            percent.clamp(0, 100) as usize,
        ));
        Ok(())
    }
}

#[windows::core::implement(windows::Win32::System::UpdateAgent::IInstallationCompletedCallback)]
struct WuaInstallCompletedCallback {
    progress_sender: mpsc::SyncSender<KuduDriverProgress>,
    total: usize,
}

#[allow(non_snake_case)]
impl windows::Win32::System::UpdateAgent::IInstallationCompletedCallback_Impl
    for WuaInstallCompletedCallback
{
    fn Invoke(
        &self,
        _installation_job: Option<&windows::Win32::System::UpdateAgent::IInstallationJob>,
        _callback_args: Option<
            &windows::Win32::System::UpdateAgent::IInstallationCompletedCallbackArgs,
        >,
    ) -> windows::core::Result<()> {
        let _ = self.progress_sender.try_send(make_progress(
            KuduDriverProgressPhase::Installing,
            self.total,
            self.total,
            "Windows Update 安装作业进入终态，正在核对逐项结果。",
            100,
        ));
        Ok(())
    }
}

static WUA_WORKER_ACTIVE: AtomicBool = AtomicBool::new(false);

struct WuaWorkerGuard;

impl Drop for WuaWorkerGuard {
    fn drop(&mut self) {
        WUA_WORKER_ACTIVE.store(false, Ordering::Release);
    }
}

fn read_windows_update_driver_rows() -> Result<Vec<RawUpdate>, String> {
    run_wua_worker(
        "驱动更新扫描",
        "只读搜索可能仍在后台完成，本次未采用部分结果。",
        read_windows_update_driver_rows_com,
    )
}

fn run_wua_worker<T, F>(
    operation: &'static str,
    timeout_detail: &'static str,
    work: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    if WUA_WORKER_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(format!(
            "上一轮 Windows Update 操作仍在后台结束，暂不能启动{operation}。"
        ));
    }

    let (sender, receiver) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("anti-defender-wua-operation".to_owned())
        .spawn(move || {
            let active_guard = WuaWorkerGuard;
            let result = work();
            drop(active_guard);
            let _ = sender.send(result);
        });
    if let Err(error) = worker {
        WUA_WORKER_ACTIVE.store(false, Ordering::Release);
        return Err(format!("启动 Windows Update {operation}线程失败：{error}"));
    }

    match receiver.recv_timeout(WINDOWS_UPDATE_WUA_TIMEOUT) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(format!(
            "Windows Update {operation}超过 {} 秒；{timeout_detail}",
            WINDOWS_UPDATE_WUA_TIMEOUT.as_secs()
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(format!(
            "Windows Update {operation}线程异常结束，未返回结果。"
        )),
    }
}

fn run_wua_download_worker<F>(
    timeout: Duration,
    total: usize,
    progress: &dyn Fn(KuduDriverProgress),
    work: F,
) -> Result<WuaDownloadedUpdateSet, String>
where
    F: FnOnce(
            mpsc::SyncSender<KuduDriverProgress>,
            Arc<AtomicBool>,
        ) -> Result<WuaDownloadedUpdateSet, String>
        + Send
        + 'static,
{
    if WUA_WORKER_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("上一轮 Windows Update 操作仍在后台结束，暂不能启动驱动更新下载。".to_owned());
    }

    let started_at = Instant::now();
    let cancellation = Arc::new(AtomicBool::new(false));
    let worker_cancellation = Arc::clone(&cancellation);
    let (progress_sender, progress_receiver) = mpsc::sync_channel(64);
    let (result_sender, result_receiver) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("anti-defender-wua-download".to_owned())
        .spawn(move || {
            let active_guard = WuaWorkerGuard;
            let result = work(progress_sender, worker_cancellation);
            drop(active_guard);
            let _ = result_sender.send(result);
        });
    if let Err(error) = worker {
        WUA_WORKER_ACTIVE.store(false, Ordering::Release);
        return Err(format!("启动 Windows Update 驱动下载线程失败：{error}"));
    }

    loop {
        while let Ok(update) = progress_receiver.try_recv() {
            progress(update);
        }
        match result_receiver.try_recv() {
            Ok(result) => {
                while let Ok(update) = progress_receiver.try_recv() {
                    progress(update);
                }
                return result;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err("Windows Update 驱动下载线程异常结束，未返回结果。".to_owned())
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }

        let remaining = timeout.saturating_sub(started_at.elapsed());
        if remaining.is_zero() {
            cancellation.store(true, Ordering::Release);
            progress(make_progress(
                KuduDriverProgressPhase::Downloading,
                0,
                total,
                "下载已超过等待时限，已通知 WUA worker 尝试中止；最终结果待定，未进入安装阶段。",
                0,
            ));
            return Err(format!(
                "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}驱动下载超过 {} 秒；已通知 WUA worker 尝试中止，实际状态待核验，操作可能仍在结束，安装未启动。",
                timeout.as_secs()
            ));
        }

        match progress_receiver.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(update) => progress(update),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {}
        }
    }
}

fn run_wua_install_worker<F>(
    timeout: Duration,
    total: usize,
    progress: &dyn Fn(KuduDriverProgress),
    work: F,
) -> Result<(usize, bool, Vec<KuduDriverActionError>), String>
where
    F: FnOnce(
            mpsc::SyncSender<KuduDriverProgress>,
            Arc<AtomicBool>,
        ) -> Result<(usize, bool, Vec<KuduDriverActionError>), String>
        + Send
        + 'static,
{
    if WUA_WORKER_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("上一轮 Windows Update 操作仍在后台结束，暂不能启动驱动更新安装。".to_owned());
    }

    let cancellation = Arc::new(AtomicBool::new(false));
    let worker_cancellation = Arc::clone(&cancellation);
    let (progress_sender, progress_receiver) = mpsc::sync_channel(64);
    let (result_sender, result_receiver) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("anti-defender-wua-install".to_owned())
        .spawn(move || {
            let active_guard = WuaWorkerGuard;
            let result = work(progress_sender, worker_cancellation);
            drop(active_guard);
            let _ = result_sender.send(result);
        });
    if let Err(error) = worker {
        WUA_WORKER_ACTIVE.store(false, Ordering::Release);
        return Err(format!("启动 Windows Update 驱动安装线程失败：{error}"));
    }

    let started_at = Instant::now();
    loop {
        while let Ok(update) = progress_receiver.try_recv() {
            progress(update);
        }
        match result_receiver.try_recv() {
            Ok(result) => {
                while let Ok(update) = progress_receiver.try_recv() {
                    progress(update);
                }
                return result;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(format!(
                    "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}Windows Update 安装线程异常结束，最终状态未能复核。"
                ))
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }

        let remaining = timeout.saturating_sub(started_at.elapsed());
        if remaining.is_zero() {
            cancellation.store(true, Ordering::Release);
            progress(make_progress(
                KuduDriverProgressPhase::Installing,
                0,
                total,
                "安装超过等待时限；已通知 WUA 尝试中止，结果待定，系统可能仍在处理。",
                0,
            ));
            return Err(format!(
                "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}驱动安装超过 {} 秒；已请求 WUA 中止，最终状态尚未返回，系统可能仍在处理且已有部分更新生效。",
                timeout.as_secs()
            ));
        }

        match progress_receiver.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(update) => progress(update),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {}
        }
    }
}

fn download_selected_driver_updates_com(
    selected_ids: Vec<String>,
    progress_sender: mpsc::SyncSender<KuduDriverProgress>,
    cancellation: Arc<AtomicBool>,
) -> Result<WuaDownloadedUpdateSet, String> {
    use windows::core::{ComInterface, IUnknown, BSTR};
    use windows::Win32::Foundation::VARIANT_BOOL;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, VARIANT,
    };
    use windows::Win32::System::UpdateAgent::{
        IDownloadCompletedCallback, IDownloadProgressChangedCallback, IUpdateCollection,
        IUpdateSession, UpdateCollection, UpdateSession,
    };

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format_wua_error("初始化 Windows Update COM apartment", error))?;
    let _com_apartment = WuaComApartment;
    let session: IUpdateSession = unsafe {
        CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format_wua_error("创建 Windows Update 会话", error))?
    };
    let searcher = unsafe { session.CreateUpdateSearcher() }
        .map_err(|error| format_wua_error("创建 Windows Update 搜索器", error))?;
    let search_result = unsafe { searcher.Search(&BSTR::from("IsInstalled=0 AND Type='Driver'")) }
        .map_err(|error| format_wua_error("查询待安装的 Windows Update 驱动", error))?;
    if cancellation.load(Ordering::Acquire) {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}超时后搜索才结束，已跳过许可接受、下载与安装。"
        ));
    }
    let available_updates = unsafe { search_result.Updates() }
        .map_err(|error| format_wua_error("读取 Windows Update 驱动集合", error))?;
    let available_count = unsafe { available_updates.Count() }
        .map_err(|error| format_wua_error("读取 Windows Update 驱动数量", error))?;
    if available_count < 0 || available_count as usize > MAX_DRIVER_PACKAGE_COUNT {
        return Err("Windows Update 返回了无效或超出安全上限的驱动数量。".to_owned());
    }

    let selected = selected_ids
        .iter()
        .map(|id| id.to_ascii_lowercase())
        .collect::<HashSet<_>>();
    let mut found = HashSet::new();
    let updates_to_download: IUpdateCollection = unsafe {
        CoCreateInstance(&UpdateCollection, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format_wua_error("创建 Windows Update 下载集合", error))?
    };
    let mut failures = Vec::new();

    for index in 0..available_count {
        let update = unsafe { available_updates.get_Item(index) }.map_err(|error| {
            format!(
                "读取第 {} 项 Windows Update 驱动失败（HRESULT 0x{:08X}）：{error}",
                index + 1,
                error.code().0 as u32
            )
        })?;
        let identity = unsafe { update.Identity() }
            .map_err(|error| format_wua_error("读取 Windows Update 标识", error))?;
        let update_id = bstr_to_string(
            unsafe { identity.UpdateID() }
                .map_err(|error| format_wua_error("读取 Windows Update 标识", error))?,
            "UpdateID",
        )?;
        let update_key = update_id.to_ascii_lowercase();
        if !selected.contains(&update_key) {
            continue;
        }
        found.insert(update_key);
        let title = bstr_to_string(
            unsafe { update.Title() }
                .map_err(|error| format_wua_error("读取 Windows Update 标题", error))?,
            "标题",
        )?;
        let is_hidden = unsafe { update.IsHidden() }
            .map_err(|error| format_wua_error("读取 Windows Update 隐藏状态", error))?
            .0
            != 0;
        if is_hidden {
            failures.push(KuduDriverActionError {
                item: title,
                reason: "更新已在 Windows Update 中隐藏，拒绝安装。".to_owned(),
            });
            continue;
        }
        if cancellation.load(Ordering::Acquire) {
            return Err(format!(
                "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}超时后已跳过后续许可接受与下载。"
            ));
        }
        unsafe { update.AcceptEula() }
            .map_err(|error| format_wua_error("接受已确认更新的许可条款", error))?;
        unsafe { updates_to_download.Add(&update) }
            .map_err(|error| format_wua_error("添加 Windows Update 驱动到下载集合", error))?;
    }

    for update_id in &selected_ids {
        if !found.contains(&update_id.to_ascii_lowercase()) {
            failures.push(KuduDriverActionError {
                item: update_id.clone(),
                reason: "更新已不再由 Windows Update 提供。".to_owned(),
            });
        }
    }

    let count = unsafe { updates_to_download.Count() }
        .map_err(|error| format_wua_error("读取待下载的 Windows Update 数量", error))?;
    if count <= 0 {
        return Ok(WuaDownloadedUpdateSet {
            downloaded_ids: Vec::new(),
            errors: failures,
        });
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}下载启动前已超过等待时限。"
        ));
    }

    let downloader = unsafe { session.CreateUpdateDownloader() }
        .map_err(|error| format_wua_error("创建 Windows Update 下载器", error))?;
    unsafe { downloader.SetUpdates(&updates_to_download) }
        .map_err(|error| format_wua_error("设置 Windows Update 下载集合", error))?;
    let progress_callback: IDownloadProgressChangedCallback = WuaDownloadProgressCallback {
        progress_sender: progress_sender.clone(),
        total: count as usize,
    }
    .into();
    let completed_callback: IDownloadCompletedCallback = WuaDownloadCompletedCallback {
        progress_sender: progress_sender.clone(),
        total: count as usize,
    }
    .into();
    let progress_callback_unknown: IUnknown = progress_callback
        .cast()
        .map_err(|error| format_wua_error("创建 Windows Update 进度回调", error))?;
    let completed_callback_unknown: IUnknown = completed_callback
        .cast()
        .map_err(|error| format_wua_error("创建 Windows Update 完成回调", error))?;
    let job = unsafe {
        downloader.BeginDownload(
            &progress_callback_unknown,
            &completed_callback_unknown,
            VARIANT::default(),
        )
    }
    .map_err(|error| format_wua_error("启动 Windows Update 驱动下载", error))?;

    let mut abort_requested = false;
    let mut abort_error = None;
    let mut last_percent = 0usize;
    loop {
        if cancellation.load(Ordering::Acquire) && !abort_requested {
            match unsafe { job.RequestAbort() } {
                Ok(()) => abort_requested = true,
                Err(error) => {
                    abort_error = Some(format!(
                        "WUA 中止请求失败（HRESULT 0x{:08X}）：{error}",
                        error.code().0 as u32
                    ));
                    abort_requested = true;
                }
            }
        }

        match unsafe { job.IsCompleted() } {
            Ok(VARIANT_BOOL(done)) if done != 0 => break,
            Ok(_) => {}
            Err(error) => {
                if abort_error.is_none() {
                    let _ = unsafe { job.RequestAbort() };
                    abort_requested = true;
                    abort_error = Some(format!(
                        "无法确认 WUA 下载是否完成（HRESULT 0x{:08X}）；已请求中止并继续等待状态。",
                        error.code().0 as u32
                    ));
                }
                thread::sleep(Duration::from_millis(500));
                continue;
            }
        }

        if let Ok(download_progress) = unsafe { job.GetProgress() } {
            if let Ok(percent) = unsafe { download_progress.PercentComplete() } {
                last_percent = percent.clamp(0, 100) as usize;
            }
            if cancellation.load(Ordering::Acquire) {
                let _ = progress_sender.try_send(make_progress(
                    KuduDriverProgressPhase::Downloading,
                    0,
                    count as usize,
                    "已请求 WUA 中止，等待下载作业进入终态。",
                    last_percent,
                ));
            }
        }
        thread::sleep(Duration::from_millis(200));
    }

    let download_result = unsafe { downloader.EndDownload(&job) }
        .map_err(|error| format_wua_error("收尾 Windows Update 驱动下载", error));
    let cleanup_result = unsafe { job.CleanUp() }
        .map_err(|error| format_wua_error("释放 Windows Update 下载回调", error));
    drop(completed_callback_unknown);
    drop(progress_callback_unknown);
    drop(completed_callback);
    drop(progress_callback);
    let download_result = download_result?;
    if let Some(error) = abort_error {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}下载作业状态已结束，但中止/状态复核存在错误：{error}"
        ));
    }

    let mut downloaded_ids = Vec::new();
    for index in 0..count {
        let update = unsafe { updates_to_download.get_Item(index) }
            .map_err(|error| format_wua_error("复核待安装驱动条目", error))?;
        let identity = unsafe { update.Identity() }
            .map_err(|error| format_wua_error("复核待安装驱动标识", error))?;
        let update_id = bstr_to_string(
            unsafe { identity.UpdateID() }
                .map_err(|error| format_wua_error("复核待安装驱动标识", error))?,
            "UpdateID",
        )?;
        let title = bstr_to_string(
            unsafe { update.Title() }
                .map_err(|error| format_wua_error("读取驱动更新标题", error))?,
            "标题",
        )?;
        let item_result = unsafe { download_result.GetUpdateResult(index) }
            .map_err(|error| format_wua_error("读取逐项 Windows Update 下载结果", error))?;
        let result_code = unsafe { item_result.ResultCode() }
            .map_err(|error| format_wua_error("读取 Windows Update 下载结果码", error))?;
        let hresult = unsafe { item_result.HResult() }
            .map_err(|error| format_wua_error("读取 Windows Update 下载 HRESULT", error))?;
        let is_downloaded = unsafe { update.IsDownloaded() }
            .map(|value| value.0 != 0)
            .map_err(|error| format_wua_error("复核 Windows Update 下载状态", error));
        match is_downloaded {
            Ok(true) if result_code.0 == 2 => downloaded_ids.push(update_id),
            Ok(_) => failures.push(KuduDriverActionError {
                item: title,
                reason: format!(
                    "下载未成功或复核未通过（ResultCode={}，HRESULT 0x{:08X}）。",
                    result_code.0, hresult as u32
                ),
            }),
            Err(error) => failures.push(KuduDriverActionError {
                item: title,
                reason: error,
            }),
        }
    }

    if let Err(error) = cleanup_result {
        failures.push(KuduDriverActionError {
            item: "Windows Update 下载资源".to_owned(),
            reason: error,
        });
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}WUA 下载已结束但调用方已超时；安装未启动。"
        ));
    }
    Ok(WuaDownloadedUpdateSet {
        downloaded_ids,
        errors: failures,
    })
}

fn install_selected_driver_updates_com(
    selected_ids: Vec<String>,
    progress_sender: mpsc::SyncSender<KuduDriverProgress>,
    cancellation: Arc<AtomicBool>,
) -> Result<(usize, bool, Vec<KuduDriverActionError>), String> {
    use windows::core::{ComInterface, IUnknown, BSTR};
    use windows::Win32::Foundation::VARIANT_BOOL;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, VARIANT,
    };
    use windows::Win32::System::UpdateAgent::{
        IInstallationCompletedCallback, IInstallationProgressChangedCallback, IUpdate,
        IUpdateCollection, IUpdateSession, UpdateCollection, UpdateSession,
    };

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format_wua_error("初始化 Windows Update COM apartment", error))?;
    let _com_apartment = WuaComApartment;
    let session: IUpdateSession = unsafe {
        CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format_wua_error("创建 Windows Update 会话", error))?
    };
    let searcher = unsafe { session.CreateUpdateSearcher() }
        .map_err(|error| format_wua_error("创建 Windows Update 搜索器", error))?;
    let search_result = unsafe { searcher.Search(&BSTR::from("IsInstalled=0 AND Type='Driver'")) }
        .map_err(|error| format_wua_error("重新查询待安装的 Windows Update 驱动", error))?;
    if cancellation.load(Ordering::Acquire) {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}安装预检超过时限；安装作业尚未启动。"
        ));
    }
    let available_updates = unsafe { search_result.Updates() }
        .map_err(|error| format_wua_error("读取 Windows Update 驱动集合", error))?;
    let available_count = unsafe { available_updates.Count() }
        .map_err(|error| format_wua_error("读取 Windows Update 驱动数量", error))?;
    if available_count < 0 || available_count as usize > MAX_DRIVER_PACKAGE_COUNT {
        return Err("Windows Update 返回了无效或超出安全上限的驱动数量。".to_owned());
    }

    let selected_keys = selected_ids
        .iter()
        .map(|id| id.to_ascii_lowercase())
        .collect::<HashSet<_>>();
    let mut available_by_id = HashMap::<String, IUpdate>::new();
    for index in 0..available_count {
        let update = unsafe { available_updates.get_Item(index) }.map_err(|error| {
            format!(
                "读取第 {} 项 Windows Update 驱动失败（HRESULT 0x{:08X}）：{error}",
                index + 1,
                error.code().0 as u32
            )
        })?;
        let identity = unsafe { update.Identity() }
            .map_err(|error| format_wua_error("读取 Windows Update 标识", error))?;
        let update_id = bstr_to_string(
            unsafe { identity.UpdateID() }
                .map_err(|error| format_wua_error("读取 Windows Update 标识", error))?,
            "UpdateID",
        )?;
        let key = update_id.to_ascii_lowercase();
        if selected_keys.contains(&key) {
            available_by_id.entry(key).or_insert(update);
        }
    }

    let updates_to_install: IUpdateCollection = unsafe {
        CoCreateInstance(&UpdateCollection, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format_wua_error("创建 Windows Update 安装集合", error))?
    };
    let mut failures = Vec::new();
    for selected_id in &selected_ids {
        if cancellation.load(Ordering::Acquire) {
            return Err(format!(
                "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}安装预检超过时限；安装作业尚未启动。"
            ));
        }
        let Some(update) = available_by_id.get(&selected_id.to_ascii_lowercase()) else {
            failures.push(KuduDriverActionError {
                item: selected_id.clone(),
                reason: "更新已不再由 Windows Update 提供。".to_owned(),
            });
            continue;
        };
        let title = bstr_to_string(
            unsafe { update.Title() }
                .map_err(|error| format_wua_error("读取 Windows Update 标题", error))?,
            "标题",
        )?;
        let is_hidden = unsafe { update.IsHidden() }
            .map_err(|error| format_wua_error("读取 Windows Update 隐藏状态", error))?
            .0
            != 0;
        if is_hidden {
            failures.push(KuduDriverActionError {
                item: title,
                reason: "更新已在 Windows Update 中隐藏，拒绝安装。".to_owned(),
            });
            continue;
        }
        let is_downloaded = unsafe { update.IsDownloaded() }
            .map_err(|error| format_wua_error("复核 Windows Update 下载状态", error))?
            .0
            != 0;
        if !is_downloaded {
            failures.push(KuduDriverActionError {
                item: title,
                reason: "下载复核失败，拒绝安装。".to_owned(),
            });
            continue;
        }
        unsafe { updates_to_install.Add(update) }
            .map_err(|error| format_wua_error("添加 Windows Update 驱动到安装集合", error))?;
    }

    let install_count = unsafe { updates_to_install.Count() }
        .map_err(|error| format_wua_error("读取待安装的 Windows Update 数量", error))?;
    if install_count <= 0 {
        return Ok((0, false, failures));
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}安装预检超过时限；安装作业尚未启动。"
        ));
    }

    let installer = unsafe { session.CreateUpdateInstaller() }
        .map_err(|error| format_wua_error("创建 Windows Update 安装器", error))?;
    unsafe { installer.SetUpdates(&updates_to_install) }
        .map_err(|error| format_wua_error("设置 Windows Update 安装集合", error))?;
    if windows_driver_updates_disabled()? {
        return Err("Windows 驱动更新策略已关闭；安装作业启动前的复查已阻止安装。".to_owned());
    }
    let progress_callback: IInstallationProgressChangedCallback = WuaInstallProgressCallback {
        progress_sender: progress_sender.clone(),
        total: install_count as usize,
    }
    .into();
    let completed_callback: IInstallationCompletedCallback = WuaInstallCompletedCallback {
        progress_sender: progress_sender.clone(),
        total: install_count as usize,
    }
    .into();
    let progress_callback_unknown: IUnknown = progress_callback
        .cast()
        .map_err(|error| format_wua_error("创建 Windows Update 安装进度回调", error))?;
    let completed_callback_unknown: IUnknown = completed_callback
        .cast()
        .map_err(|error| format_wua_error("创建 Windows Update 安装完成回调", error))?;
    let job = unsafe {
        installer.BeginInstall(
            &progress_callback_unknown,
            &completed_callback_unknown,
            VARIANT::default(),
        )
    }
    .map_err(|error| format_wua_error("启动 Windows Update 驱动安装", error))?;

    let mut abort_requested = false;
    let mut abort_error = None;
    let mut last_percent = 0usize;
    loop {
        if cancellation.load(Ordering::Acquire) && !abort_requested {
            match unsafe { job.RequestAbort() } {
                Ok(()) => abort_requested = true,
                Err(error) => {
                    abort_error = Some(format_wua_error("请求中止 Windows Update 驱动安装", error));
                    abort_requested = true;
                }
            }
        }

        match unsafe { job.IsCompleted() } {
            Ok(VARIANT_BOOL(done)) if done != 0 => break,
            Ok(_) => {}
            Err(error) => {
                if abort_error.is_none() {
                    let _ = unsafe { job.RequestAbort() };
                    abort_requested = true;
                    abort_error = Some(format!(
                        "无法确认 WUA 安装是否完成（HRESULT 0x{:08X}）；已请求中止并继续等待状态。",
                        error.code().0 as u32
                    ));
                }
                thread::sleep(Duration::from_millis(500));
                continue;
            }
        }

        if let Ok(install_progress) = unsafe { job.GetProgress() } {
            if let Ok(percent) = unsafe { install_progress.PercentComplete() } {
                last_percent = percent.clamp(0, 100) as usize;
            }
            if cancellation.load(Ordering::Acquire) {
                let current_update = unsafe { install_progress.CurrentUpdateIndex() }
                    .ok()
                    .map(|index| {
                        if index < 0 {
                            0
                        } else {
                            (index as usize + 1).min(install_count as usize)
                        }
                    })
                    .unwrap_or(0);
                let _ = progress_sender.try_send(make_progress(
                    KuduDriverProgressPhase::Installing,
                    current_update,
                    install_count as usize,
                    "已请求 WUA 中止，等待安装作业进入终态；系统变更结果尚未确认。",
                    last_percent,
                ));
            }
        }
        thread::sleep(Duration::from_millis(200));
    }

    let install_result = unsafe { installer.EndInstall(&job) }
        .map_err(|error| pending_wua_install_result_error("收尾 Windows Update 驱动安装", error));
    let cleanup_result = unsafe { job.CleanUp() }
        .map_err(|error| format_wua_error("释放 Windows Update 安装回调", error));
    drop(completed_callback_unknown);
    drop(progress_callback_unknown);
    drop(completed_callback);
    drop(progress_callback);
    let install_result = install_result?;
    if let Some(error) = abort_error {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}WUA 安装作业进入终态，但停止/状态复核存在错误：{error}"
        ));
    }

    let reboot_required = unsafe { install_result.RebootRequired() }
        .map_err(|error| pending_wua_install_result_error("读取 Windows Update 重启要求", error))?
        .0
        != 0;
    let mut installed = 0usize;
    for index in 0..install_count {
        let update = unsafe { updates_to_install.get_Item(index) }.map_err(|error| {
            pending_wua_install_result_error("读取已提交的 Windows Update 项", error)
        })?;
        let title = bstr_to_string(
            unsafe { update.Title() }
                .map_err(|error| pending_wua_install_result_error("读取已提交驱动更新标题", error))?,
            "标题",
        )
        .map_err(|error| {
            format!(
                "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}已提交驱动更新标题无法解码：{error}；安装状态尚未完整复核。"
            )
        })?;
        let item_result = unsafe { install_result.GetUpdateResult(index) }.map_err(|error| {
            pending_wua_install_result_error("读取逐项 Windows Update 安装结果", error)
        })?;
        let result_code = unsafe { item_result.ResultCode() }.map_err(|error| {
            pending_wua_install_result_error("读取 Windows Update 安装结果码", error)
        })?;
        let hresult = unsafe { item_result.HResult() }.map_err(|error| {
            pending_wua_install_result_error("读取 Windows Update 安装 HRESULT", error)
        })?;
        if result_code.0 == 2 {
            installed += 1;
        } else {
            failures.push(KuduDriverActionError {
                item: title,
                reason: format!(
                    "Install ResultCode={}，HRESULT 0x{:08X}。",
                    result_code.0, hresult as u32
                ),
            });
        }
    }

    if let Err(error) = cleanup_result {
        failures.push(KuduDriverActionError {
            item: "Windows Update 安装资源".to_owned(),
            reason: error,
        });
    }
    if cancellation.load(Ordering::Acquire) {
        return Err(format!(
            "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}WUA 安装作业进入终态，但调用方已超时；请重新扫描确认设备状态。"
        ));
    }
    Ok((installed, reboot_required, failures))
}

fn pending_wua_install_result_error(operation: &str, error: windows::core::Error) -> String {
    format!(
        "{WINDOWS_UPDATE_RESULT_PENDING_PREFIX}{operation}失败：{error}；WUA 安装作业已进入终态，但结果无法完整复核。"
    )
}

fn format_wua_error(operation: &str, error: windows::core::Error) -> String {
    format!(
        "{operation}失败（HRESULT 0x{:08X}）：{error}",
        error.code().0 as u32
    )
}

fn change_windows_update_hidden_com(update_id: &str, hidden: bool) -> Result<bool, String> {
    use windows::core::BSTR;
    use windows::Win32::Foundation::VARIANT_BOOL;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::UpdateAgent::{IUpdateSession, UpdateSession};

    if !validate_windows_update_id(update_id) {
        return Err("Windows Update 标识符格式无效。".to_owned());
    }
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Update COM apartment 失败：{error}"))?;
    let _com_apartment = WuaComApartment;
    let session: IUpdateSession = unsafe {
        CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建 Windows Update 会话失败：{error}"))?
    };
    let searcher = unsafe { session.CreateUpdateSearcher() }
        .map_err(|error| format!("创建 Windows Update 搜索器失败：{error}"))?;
    let search_result = unsafe { searcher.Search(&BSTR::from("IsInstalled=0 AND Type='Driver'")) }
        .map_err(|error| format!("查询 Windows Update 驱动更新失败：{error}"))?;
    let updates = unsafe { search_result.Updates() }
        .map_err(|error| format!("读取 Windows Update 驱动更新失败：{error}"))?;
    let count = unsafe { updates.Count() }
        .map_err(|error| format!("读取 Windows Update 驱动更新数量失败：{error}"))?;
    if count < 0 {
        return Err("Windows Update 返回了无效的驱动更新数量。".to_owned());
    }

    let mut found = false;
    for index in 0..count {
        let update = unsafe { updates.get_Item(index) }.map_err(|error| {
            format!(
                "读取第 {} 项 Windows Update 驱动更新失败：{error}",
                index + 1
            )
        })?;
        let identity = unsafe { update.Identity() }
            .map_err(|error| format!("读取第 {} 项 Windows Update 标识失败：{error}", index + 1))?;
        let candidate = bstr_to_string(
            unsafe { identity.UpdateID() }.map_err(|error| {
                format!("读取第 {} 项 Windows Update 标识失败：{error}", index + 1)
            })?,
            "UpdateID",
        )?;
        if candidate.eq_ignore_ascii_case(update_id) {
            unsafe { update.SetIsHidden(VARIANT_BOOL::from(hidden)) }
                .map_err(|error| format!("设置 Windows Update 驱动隐藏状态失败：{error}"))?;
            found = true;
        }
    }
    Ok(found)
}

fn read_windows_update_driver_rows_com() -> Result<Vec<RawUpdate>, String> {
    use windows::core::BSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::UpdateAgent::{IUpdateSession, UpdateSession};

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Update COM apartment 失败：{error}"))?;
    let _com_apartment = WuaComApartment;
    let session: IUpdateSession = unsafe {
        CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建 Windows Update 会话失败：{error}"))?
    };
    let searcher = unsafe { session.CreateUpdateSearcher() }
        .map_err(|error| format!("创建 Windows Update 搜索器失败：{error}"))?;

    let available_result = unsafe {
        searcher.Search(&BSTR::from(
            "IsInstalled=0 AND Type='Driver' AND IsHidden=0",
        ))
    }
    .map_err(|error| format!("查询未隐藏的 Windows Update 驱动更新失败：{error}"))?;
    let available_updates = unsafe { available_result.Updates() }
        .map_err(|error| format!("读取未隐藏的 Windows Update 驱动更新失败：{error}"))?;

    let mut rows = Vec::new();
    let mut encoded_size = 2usize;
    append_wua_update_rows(&available_updates, &mut rows, &mut encoded_size)?;

    // The previous PowerShell flow intentionally ignored failure of this second query while
    // treating failure of the primary, non-hidden query as a scan failure.
    if let Ok(hidden_result) = unsafe {
        searcher.Search(&BSTR::from(
            "IsInstalled=0 AND Type='Driver' AND IsHidden=1",
        ))
    } {
        let hidden_updates = unsafe { hidden_result.Updates() }
            .map_err(|error| format!("读取隐藏的 Windows Update 驱动更新失败：{error}"))?;
        append_wua_update_rows(&hidden_updates, &mut rows, &mut encoded_size)?;
    }

    Ok(rows)
}

fn append_wua_update_rows(
    updates: &windows::Win32::System::UpdateAgent::IUpdateCollection,
    rows: &mut Vec<RawUpdate>,
    encoded_size: &mut usize,
) -> Result<(), String> {
    use windows::core::ComInterface;
    use windows::Win32::System::UpdateAgent::IWindowsDriverUpdate;

    let count = unsafe { updates.Count() }
        .map_err(|error| format!("读取 Windows Update 驱动更新数量失败：{error}"))?;
    if count < 0 {
        return Err("Windows Update 返回了无效的驱动更新数量。".to_owned());
    }
    for index in 0..count {
        let update = unsafe { updates.get_Item(index) }
            .map_err(|error| format!("读取第 {} 项 Windows Update 失败：{error}", index + 1))?;
        let driver_update: IWindowsDriverUpdate = update
            .cast()
            .map_err(|error| format!("第 {} 项不是可读取的驱动更新：{error}", index + 1))?;
        let row = read_wua_update_row(&update, &driver_update, index)?;
        let row_size = serde_json::to_vec(&row)
            .map_err(|error| format!("计算 Windows Update 扫描结果大小失败：{error}"))?
            .len();
        *encoded_size = encoded_size
            .checked_add(row_size)
            .and_then(|size| size.checked_add(usize::from(!rows.is_empty())))
            .ok_or_else(|| "Windows Update 扫描结果大小溢出。".to_owned())?;
        if *encoded_size > MAX_WUA_SCAN_OUTPUT {
            return Err(format!(
                "Windows Update 扫描结果超过 {} MiB 安全上限。",
                MAX_WUA_SCAN_OUTPUT / (1024 * 1024)
            ));
        }
        rows.push(row);
    }
    Ok(())
}

fn read_wua_update_row(
    update: &windows::Win32::System::UpdateAgent::IUpdate,
    driver_update: &windows::Win32::System::UpdateAgent::IWindowsDriverUpdate,
    index: i32,
) -> Result<RawUpdate, String> {
    use windows::Win32::System::Ole::VariantTimeToSystemTime;

    let field_error = |field: &str, error: windows::core::Error| {
        format!(
            "读取第 {} 项 Windows Update 的 {field} 失败：{error}",
            index + 1
        )
    };
    let identity = unsafe { update.Identity() }.map_err(|error| field_error("UpdateID", error))?;
    let update_id = bstr_to_string(
        unsafe { identity.UpdateID() }.map_err(|error| field_error("UpdateID", error))?,
        "UpdateID",
    )?;
    let title = bstr_to_string(
        unsafe { update.Title() }.map_err(|error| field_error("标题", error))?,
        "标题",
    )?;
    let device_name = bstr_to_string(
        unsafe { driver_update.DriverModel() }.map_err(|error| field_error("设备名称", error))?,
        "设备名称",
    )?;
    let device_id = bstr_to_string(
        unsafe { driver_update.DriverHardwareID() }
            .map_err(|error| field_error("HardwareID", error))?,
        "HardwareID",
    )?;
    let class_name = bstr_to_string(
        unsafe { driver_update.DriverClass() }.map_err(|error| field_error("设备类别", error))?,
        "设备类别",
    )?;
    let provider = bstr_to_string(
        unsafe { driver_update.DriverProvider() }.map_err(|error| field_error("提供商", error))?,
        "提供商",
    )?;
    let date = unsafe { driver_update.DriverVerDate() }
        .map_err(|error| field_error("驱动版本日期", error))?;
    let mut system_time = windows::Win32::Foundation::SYSTEMTIME::default();
    if unsafe { VariantTimeToSystemTime(date, &mut system_time) } == 0 {
        return Err(format!(
            "第 {} 项 Windows Update 的驱动版本日期无效。",
            index + 1
        ));
    }
    let available_date = format!(
        "{:04}-{:02}-{:02}",
        system_time.wYear, system_time.wMonth, system_time.wDay
    );
    let version_regex = WUA_DRIVER_VERSION_REGEX.get_or_init(|| {
        regex::Regex::new(r"\d+(\.\d+){2,}").expect("static WUA driver version regex")
    });
    let available_version = version_regex
        .find(&title)
        .map(|matched| matched.as_str().to_owned())
        .unwrap_or_else(|| available_date.clone());
    let download_size = format_wua_download_size(
        unsafe { update.MaxDownloadSize() }.map_err(|error| field_error("下载大小", error))?,
    )?;
    let is_hidden = unsafe { update.IsHidden() }
        .map_err(|error| field_error("隐藏状态", error))?
        .0
        != 0;

    Ok(RawUpdate {
        update_id,
        device_name,
        device_id,
        class_name,
        available_version,
        available_date,
        provider,
        update_title: title,
        download_size,
        is_hidden,
    })
}

static WUA_DRIVER_VERSION_REGEX: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();

fn bstr_to_string(value: windows::core::BSTR, field: &str) -> Result<String, String> {
    if value.as_wide().len().saturating_mul(2) > MAX_WUA_FIELD_UTF16_BYTES {
        return Err(format!("Windows Update {field} 超过安全长度上限。"));
    }
    String::from_utf16(value.as_wide())
        .map_err(|error| format!("Windows Update {field} 不是有效 UTF-16：{error}"))
}

fn format_wua_download_size(value: windows::Win32::Foundation::DECIMAL) -> Result<String, String> {
    const BYTES_PER_MIB: u128 = 1024 * 1024;

    let scale = unsafe { value.Anonymous1.Anonymous.scale };
    let sign = unsafe { value.Anonymous1.Anonymous.sign };
    if scale > 28 || !matches!(sign, 0 | 0x80) {
        return Err("Windows Update 返回了无效的下载大小数值。".to_owned());
    }
    let mantissa = (u128::from(value.Hi32) << 64) | u128::from(unsafe { value.Anonymous2.Lo64 });
    if mantissa == 0 || sign == 0x80 {
        return Ok(String::new());
    }

    let decimal_scale = 10u128
        .checked_pow(u32::from(scale))
        .ok_or_else(|| "Windows Update 下载大小比例溢出。".to_owned())?;
    let denominator = decimal_scale
        .checked_mul(BYTES_PER_MIB)
        .ok_or_else(|| "Windows Update 下载大小换算溢出。".to_owned())?;
    let numerator = mantissa
        .checked_mul(10)
        .ok_or_else(|| "Windows Update 下载大小换算溢出。".to_owned())?;
    let mut tenths = numerator / denominator;
    let remainder = numerator % denominator;
    let twice_remainder = remainder.saturating_mul(2);
    if twice_remainder > denominator || (twice_remainder == denominator && tenths % 2 == 1) {
        tenths = tenths.saturating_add(1);
    }
    if tenths == 0 {
        Ok("< 0.1 MB".to_owned())
    } else {
        Ok(format!("{}.{:01} MB", tenths / 10, tenths % 10))
    }
}

struct WuaComApartment;

impl Drop for WuaComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

fn make_progress(
    phase: KuduDriverProgressPhase,
    current: usize,
    total: usize,
    current_label: impl Into<String>,
    percent: usize,
) -> KuduDriverProgress {
    KuduDriverProgress {
        phase,
        current,
        total,
        current_label: current_label.into(),
        percent: percent.min(100) as u8,
    }
}

fn percent(current: usize, total: usize) -> usize {
    current
        .saturating_mul(100)
        .checked_div(total)
        .unwrap_or(100)
}

fn nonempty(value: String, fallback: &str) -> String {
    if value.is_empty() {
        fallback.to_owned()
    } else {
        value
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis().min(u64::MAX as u128) as u64
}

fn make_id(first: &str, second: &str) -> String {
    format!(
        "{:x}",
        Sha1::digest(format!("{first}::{second}").as_bytes())
    )[..16]
        .to_owned()
}

#[derive(Default)]
struct SignedDriverUpdateInfo {
    hardware_ids: Vec<String>,
    version: String,
    date: String,
}

fn read_signed_driver_update_info_wmi() -> Result<Vec<SignedDriverUpdateInfo>, String> {
    use windows::core::{BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_FALSE, WBEM_S_TIMEDOUT,
    };

    const CLSID_WBEM_LOCATOR: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
    const NAMESPACE: &str = "ROOT\\cimv2";
    const QUERY: &str = "SELECT HardwareID, DriverVersion, DriverDate FROM Win32_PnPSignedDriver";

    let started = Instant::now();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Update 当前驱动 WMI 失败：{error}"))?;
    let _com_apartment = DriverComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建 Windows Update 当前驱动 WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator
            .ConnectServer(
                &BSTR::from(NAMESPACE),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &BSTR::new(),
                None,
            )
            .map_err(|error| format!("连接 Windows Update 当前驱动 WMI 失败：{error}"))?
    };
    if started.elapsed() >= SIGNED_DRIVER_WMI_TIMEOUT {
        return Err("读取 Windows Update 当前驱动 WMI 超时。".to_owned());
    }
    unsafe {
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOLE_AUTHENTICATION_CAPABILITIES(0),
        )
        .map_err(|error| format!("设置 Windows Update 当前驱动 WMI 权限失败：{error}"))?;
    }
    let enumerator: IEnumWbemClassObject = unsafe {
        services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(QUERY),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(|error| format!("查询 Windows Update 当前驱动 WMI 失败：{error}"))?
    };

    let mut rows = Vec::new();
    loop {
        if started.elapsed() >= SIGNED_DRIVER_WMI_TIMEOUT {
            return Err("读取 Windows Update 当前驱动 WMI 超时。".to_owned());
        }
        let mut objects = [None];
        let mut returned = 0u32;
        let status = unsafe {
            enumerator.Next(
                SIGNED_DRIVER_WMI_ENUM_TIMEOUT_MS,
                &mut objects,
                &mut returned,
            )
        };
        if status.0 == WBEM_S_TIMEDOUT.0 {
            if returned == 0 {
                continue;
            }
        } else if status.0 == WBEM_S_FALSE.0 {
            if returned == 0 {
                break;
            }
            return Err("Windows Update 当前驱动 WMI 返回不完整的枚举状态。".to_owned());
        } else if status.0 < 0 {
            return Err(format!("读取 Windows Update 当前驱动 WMI 失败：{status:?}"));
        } else if returned == 0 {
            return Err("Windows Update 当前驱动 WMI 未完成枚举，却未返回对象。".to_owned());
        }
        if returned != 1 {
            return Err("Windows Update 当前驱动 WMI 返回了异常的对象数量。".to_owned());
        }
        let Some(object) = objects[0].take() else {
            return Err("Windows Update 当前驱动 WMI 返回空对象。".to_owned());
        };
        if rows.len() >= MAX_SIGNED_DRIVER_INFO_ROWS {
            return Err("Windows Update 当前驱动 WMI 记录超过安全上限。".to_owned());
        }
        rows.push(read_signed_driver_update_info_row(&object));
    }
    Ok(rows)
}

fn read_signed_driver_update_info_row(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
) -> SignedDriverUpdateInfo {
    SignedDriverUpdateInfo {
        hardware_ids: read_signed_driver_hardware_ids(object).unwrap_or_default(),
        version: read_signed_driver_version(object).unwrap_or_default(),
        date: read_signed_driver_date(object).unwrap_or_default(),
    }
}

fn signed_driver_property_variant(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    name: &str,
) -> Option<DriverVariantGuard> {
    use windows::core::PCWSTR;

    let property = name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut value = DriverVariantGuard::default();
    unsafe {
        object
            .Get(
                PCWSTR::from_raw(property.as_ptr()),
                0,
                &mut value.0,
                None,
                None,
            )
            .ok()?;
    }
    Some(value)
}

fn signed_driver_variant_type(value: &DriverVariantGuard) -> windows::Win32::System::Com::VARENUM {
    unsafe { value.0.Anonymous.Anonymous.vt }
}

fn signed_driver_bstr(value: &DriverVariantGuard) -> Option<String> {
    use windows::Win32::System::Com::VT_BSTR;

    if signed_driver_variant_type(value) != VT_BSTR {
        return None;
    }
    let bstr = unsafe { &value.0.Anonymous.Anonymous.Anonymous.bstrVal };
    String::from_utf16(bstr.as_wide()).ok()
}

fn read_signed_driver_hardware_ids(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
) -> Option<Vec<String>> {
    use windows::Win32::System::Com::{
        VT_ARRAY, VT_BSTR, VT_EMPTY, VT_NULL, VT_TYPEMASK, VT_VARIANT,
    };
    use windows::Win32::System::Ole::{
        SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
    };

    let value = signed_driver_property_variant(object, "HardwareID")?;
    let value_type = signed_driver_variant_type(&value);
    if value_type == VT_EMPTY || value_type == VT_NULL {
        return Some(Vec::new());
    }
    if value_type == VT_BSTR {
        return Some(vec![signed_driver_bstr(&value)?]);
    }
    if value_type.0 & VT_ARRAY.0 == 0 {
        return None;
    }
    let element_type = value_type.0 & VT_TYPEMASK.0;
    if element_type != VT_BSTR.0 && element_type != VT_VARIANT.0 {
        return None;
    }
    let safe_array = unsafe { value.0.Anonymous.Anonymous.Anonymous.parray };
    if safe_array.is_null() || unsafe { SafeArrayGetDim(safe_array) } != 1 {
        return None;
    }
    let lower = unsafe { SafeArrayGetLBound(safe_array, 1).ok()? };
    let upper = unsafe { SafeArrayGetUBound(safe_array, 1).ok()? };
    if upper < lower {
        return Some(Vec::new());
    }
    let count = usize::try_from(i64::from(upper) - i64::from(lower) + 1).ok()?;
    if count > MAX_HARDWARE_IDS_PER_DRIVER {
        return None;
    }
    let mut hardware_ids = Vec::with_capacity(count);
    for index in lower..=upper {
        let hardware_id = if element_type == VT_BSTR.0 {
            let mut raw = std::ptr::null::<u16>();
            unsafe {
                SafeArrayGetElement(safe_array, &index, (&mut raw as *mut *const u16).cast())
                    .ok()?;
            }
            let bstr = unsafe { windows::core::BSTR::from_raw(raw) };
            String::from_utf16(bstr.as_wide()).ok()?
        } else {
            let mut element = windows::Win32::System::Com::VARIANT::default();
            unsafe {
                SafeArrayGetElement(
                    safe_array,
                    &index,
                    (&mut element as *mut windows::Win32::System::Com::VARIANT).cast(),
                )
                .ok()?;
            }
            let element = DriverVariantGuard(element);
            match signed_driver_variant_type(&element) {
                VT_EMPTY | VT_NULL => continue,
                VT_BSTR => signed_driver_bstr(&element)?,
                _ => return None,
            }
        };
        hardware_ids.push(hardware_id);
    }
    Some(hardware_ids)
}

fn read_signed_driver_version(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
) -> Option<String> {
    use windows::Win32::System::Com::{VT_EMPTY, VT_NULL};

    let value = signed_driver_property_variant(object, "DriverVersion")?;
    if matches!(signed_driver_variant_type(&value), VT_EMPTY | VT_NULL) {
        return Some(String::new());
    }
    signed_driver_bstr(&value)
}

fn read_signed_driver_date(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
) -> Option<String> {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Com::{VT_BSTR, VT_DATE, VT_EMPTY, VT_NULL};
    use windows::Win32::System::Ole::VariantTimeToSystemTime;

    let value = signed_driver_property_variant(object, "DriverDate")?;
    match signed_driver_variant_type(&value) {
        VT_EMPTY | VT_NULL => Some(String::new()),
        VT_BSTR => parse_dmtf_driver_date(&signed_driver_bstr(&value)?),
        VT_DATE => {
            let oa_date = unsafe { value.0.Anonymous.Anonymous.Anonymous.date };
            let mut system_time = SYSTEMTIME::default();
            if unsafe { VariantTimeToSystemTime(oa_date, &mut system_time) } == 0 {
                return None;
            }
            format_signed_driver_date(&system_time)
        }
        _ => None,
    }
}

fn parse_dmtf_driver_date(value: &str) -> Option<String> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx,
    };

    let bytes = value.as_bytes();
    if bytes.len() != 25 || bytes[14] != b'.' || !matches!(bytes[21], b'+' | b'-') {
        return None;
    }
    let year = parse_dmtf_component(&bytes[0..4])?;
    let month = parse_dmtf_component(&bytes[4..6])?;
    let day = parse_dmtf_component(&bytes[6..8])?;
    let hour = parse_dmtf_component(&bytes[8..10])?;
    let minute = parse_dmtf_component(&bytes[10..12])?;
    let second = parse_dmtf_component(&bytes[12..14])?;
    // Validate the full six-digit microsecond field even though date-only output does not use it.
    if !bytes[15..21].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let offset = parse_dmtf_component(&bytes[22..25])?;
    if month == 0 || month > 12 || day == 0 || day > 31 || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let signed_offset = if bytes[21] == b'+' {
        i64::from(offset)
    } else {
        -i64::from(offset)
    };
    let local_time = SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDayOfWeek: 0,
        wDay: day,
        wHour: hour,
        wMinute: minute,
        wSecond: second,
        wMilliseconds: 0,
    };
    let mut local_file_time = FILETIME::default();
    if unsafe { SystemTimeToFileTime(&local_time, &mut local_file_time) }.0 == 0 {
        return None;
    }
    let local_ticks = (u64::from(local_file_time.dwHighDateTime) << 32)
        | u64::from(local_file_time.dwLowDateTime);
    let utc_ticks = i128::from(local_ticks) - i128::from(signed_offset) * 600_000_000;
    if !(0..=i128::from(u64::MAX)).contains(&utc_ticks) {
        return None;
    }
    let utc_ticks = utc_ticks as u64;
    let utc_file_time = FILETIME {
        dwLowDateTime: utc_ticks as u32,
        dwHighDateTime: (utc_ticks >> 32) as u32,
    };
    let mut utc_time = SYSTEMTIME::default();
    if unsafe { FileTimeToSystemTime(&utc_file_time, &mut utc_time) }.0 == 0 {
        return None;
    }
    let mut current_zone_time = SYSTEMTIME::default();
    if unsafe { SystemTimeToTzSpecificLocalTimeEx(None, &utc_time, &mut current_zone_time) }.0 == 0
    {
        return None;
    }
    format_signed_driver_date(&current_zone_time)
}

fn parse_dmtf_component(value: &[u8]) -> Option<u16> {
    if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
        return None;
    }
    value.iter().try_fold(0u16, |number, digit| {
        number
            .checked_mul(10)?
            .checked_add(u16::from(*digit - b'0'))
    })
}

fn format_signed_driver_date(value: &windows::Win32::Foundation::SYSTEMTIME) -> Option<String> {
    if value.wYear == 0 || value.wMonth == 0 || value.wDay == 0 {
        return None;
    }
    Some(format!(
        "{:04}-{:02}-{:02}",
        value.wYear, value.wMonth, value.wDay
    ))
}

fn read_active_driver_names_wmi() -> Result<HashSet<String>, String> {
    use windows::core::{BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE, VT_BSTR, VT_EMPTY, VT_NULL,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_FALSE, WBEM_S_TIMEDOUT,
    };

    const CLSID_WBEM_LOCATOR: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
    const NAMESPACE: &str = "ROOT\\cimv2";
    const QUERY: &str = "SELECT InfName FROM Win32_PnPSignedDriver";
    const ENUM_TIMEOUT_MS: i32 = 1_000;

    let started = Instant::now();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化设备驱动 WMI 失败：{error}"))?;
    let _com_apartment = DriverComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建设备驱动 WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator
            .ConnectServer(
                &BSTR::from(NAMESPACE),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &BSTR::new(),
                None,
            )
            .map_err(|error| format!("连接设备驱动 WMI 命名空间失败：{error}"))?
    };
    if started.elapsed() >= SCAN_TIMEOUT {
        return Err("连接设备驱动 WMI 超时。".to_owned());
    }
    unsafe {
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOLE_AUTHENTICATION_CAPABILITIES(0),
        )
        .map_err(|error| format!("设置设备驱动 WMI 权限失败：{error}"))?;
    }
    let enumerator: IEnumWbemClassObject = unsafe {
        services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(QUERY),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(|error| format!("执行设备驱动 WMI 查询失败：{error}"))?
    };
    if started.elapsed() >= SCAN_TIMEOUT {
        return Err("准备设备驱动 WMI 枚举超时。".to_owned());
    }

    let mut enumerated = 0usize;
    let mut names = HashSet::new();
    loop {
        let mut objects = [None];
        let mut returned = 0u32;
        let status = unsafe { enumerator.Next(ENUM_TIMEOUT_MS, &mut objects, &mut returned) };
        if status.0 == WBEM_S_TIMEDOUT.0 {
            if started.elapsed() >= SCAN_TIMEOUT {
                return Err("读取当前设备驱动超时。".to_owned());
            }
            if returned == 0 {
                continue;
            }
        } else if status.0 == WBEM_S_FALSE.0 {
            if returned == 0 {
                break;
            }
            return Err("设备驱动 WMI 返回不完整的枚举状态。".to_owned());
        } else if status.0 < 0 {
            return Err(format!("读取设备驱动 WMI 结果失败：{status:?}"));
        } else if returned == 0 {
            return Err("设备驱动 WMI 未完成枚举，却未返回对象。".to_owned());
        }

        if started.elapsed() >= SCAN_TIMEOUT {
            return Err("读取当前设备驱动超时。".to_owned());
        }
        if returned != 1 {
            return Err("设备驱动 WMI 返回了异常的对象数量。".to_owned());
        }
        enumerated = enumerated.saturating_add(returned as usize);
        if enumerated > MAX_ACTIVE_DRIVER_ROWS {
            return Err("设备驱动 WMI 记录超过安全上限。".to_owned());
        }
        let Some(object) = objects[0].take() else {
            return Err("设备驱动 WMI 返回空对象。".to_owned());
        };
        let property = "InfName"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let mut value = DriverVariantGuard::default();
        unsafe {
            object
                .Get(
                    PCWSTR::from_raw(property.as_ptr()),
                    0,
                    &mut value.0,
                    None,
                    None,
                )
                .map_err(|error| format!("读取设备驱动 INF 名称失败：{error}"))?;
            match value.0.Anonymous.Anonymous.vt {
                VT_NULL | VT_EMPTY => {}
                VT_BSTR => {
                    let name = value.0.Anonymous.Anonymous.Anonymous.bstrVal.to_string();
                    if validate_driver_package_name(&name) {
                        names.insert(name.to_ascii_lowercase());
                    }
                }
                _ => return Err("设备驱动 WMI 返回异常的 INF 名称类型。".to_owned()),
            }
        }
    }
    Ok(names)
}

fn read_oem_folder_map_registry() -> Result<std::collections::HashMap<String, Vec<String>>, String>
{
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
    };
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    const REGISTRY_PATH: &str = "SYSTEM\\DriverDatabase\\DriverInfFiles";
    const MAX_SUBKEY_NAME_UNITS: usize = 512;

    let path = REGISTRY_PATH
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut root_handle = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(path.as_ptr()),
            0,
            KEY_READ,
            &mut root_handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(std::collections::HashMap::new());
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "打开驱动目录注册表失败：Win32 error {}。",
            status.0
        ));
    }
    let root = DriverRegistryKey(root_handle);
    let mut result = std::collections::HashMap::new();
    let mut index = 0u32;
    let mut total_bytes = 0usize;
    loop {
        let mut name_buffer = vec![0u16; MAX_SUBKEY_NAME_UNITS];
        let mut name_length = name_buffer.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                root.0,
                index,
                PWSTR::from_raw(name_buffer.as_mut_ptr()),
                &mut name_length,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status == ERROR_MORE_DATA {
            return Err("驱动目录注册表子项名称超过安全上限。".to_owned());
        }
        if status != ERROR_SUCCESS {
            return Err(format!(
                "枚举驱动目录注册表失败：Win32 error {}。",
                status.0
            ));
        }
        index = index.saturating_add(1);
        if index as usize > MAX_DRIVER_PACKAGE_COUNT {
            return Err("驱动目录注册表子项超过安全上限。".to_owned());
        }
        let name = String::from_utf16(&name_buffer[..name_length as usize])
            .map_err(|_| "驱动目录注册表含无效 UTF-16 子项名称。".to_owned())?;
        if !validate_driver_package_name(&name) {
            continue;
        }

        let child_path = name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let mut child_handle = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                root.0,
                PCWSTR::from_raw(child_path.as_ptr()),
                0,
                KEY_READ,
                &mut child_handle,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!(
                "打开驱动目录注册表子项失败：Win32 error {}。",
                status.0
            ));
        }
        let child = DriverRegistryKey(child_handle);
        let (folders, value_bytes) = read_driver_folder_value(child.0)?;
        total_bytes = total_bytes.saturating_add(value_bytes);
        if total_bytes > MAX_DRIVER_REGISTRY_TOTAL_BYTES {
            return Err("驱动目录注册表数据超过安全上限。".to_owned());
        }
        result.insert(name.to_ascii_lowercase(), folders);
    }
    Ok(result)
}

fn windows_driver_updates_disabled() -> Result<bool, String> {
    // Missing values mean that the corresponding policy is not configured. Any read error
    // or malformed value is unknown and must stop the scan/install instead of treating it as
    // an enabled update policy.
    let excludes_quality_driver_updates = read_registry_dword(
        "SOFTWARE\\Policies\\Microsoft\\Windows\\WindowsUpdate",
        "ExcludeWUDriversInQualityUpdate",
    )?;
    if excludes_quality_driver_updates == Some(1) {
        return Ok(true);
    }
    if excludes_quality_driver_updates.is_some_and(|value| value != 0) {
        return Err("Windows Update 驱动排除策略值无效；无法确认驱动更新是否允许。".to_owned());
    }
    let search_order = read_registry_dword(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\DriverSearching",
        "SearchOrderConfig",
    )?;
    if search_order.is_some_and(|value| value > 1) {
        return Err("Windows 驱动搜索策略值无效；无法确认驱动更新是否允许。".to_owned());
    }
    Ok(search_order == Some(0))
}

fn read_registry_dword(registry_path: &str, value_name: &str) -> Result<Option<u32>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY,
        REG_DWORD, REG_VALUE_TYPE,
    };

    let path = registry_path
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let value_name_wide = value_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut handle = HKEY::default();
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(path.as_ptr()),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    if open_status == ERROR_FILE_NOT_FOUND || open_status == ERROR_PATH_NOT_FOUND {
        return Ok(None);
    }
    if open_status != ERROR_SUCCESS {
        return Err(format!(
            "无法读取 Windows 驱动更新策略注册表键 {registry_path}（Win32 error {}）。",
            open_status.0
        ));
    }
    let key = DriverRegistryKey(handle);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut byte_count = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR::from_raw(value_name_wide.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut byte_count),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "无法读取 Windows 驱动更新策略值 {registry_path}\\{value_name}（Win32 error {}）。",
            status.0
        ));
    }
    if value_type != REG_DWORD || byte_count != std::mem::size_of::<u32>() as u32 {
        return Err(format!(
            "Windows 驱动更新策略值 {registry_path}\\{value_name} 不是有效 REG_DWORD；策略状态未知。"
        ));
    }
    let mut value = 0u32;
    let mut actual_type = REG_VALUE_TYPE(0);
    let mut actual_byte_count = byte_count;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR::from_raw(value_name_wide.as_ptr()),
            None,
            Some(&mut actual_type),
            Some((&mut value as *mut u32).cast::<u8>()),
            Some(&mut actual_byte_count),
        )
    };
    if status != ERROR_SUCCESS
        || actual_type != REG_DWORD
        || actual_byte_count != std::mem::size_of::<u32>() as u32
    {
        return Err(format!(
            "复核 Windows 驱动更新策略值 {registry_path}\\{value_name} 失败或读取期间发生变化；策略状态未知。"
        ));
    }
    Ok(Some(value))
}

fn read_driver_folder_value(
    key: windows::Win32::System::Registry::HKEY,
) -> Result<(Vec<String>, usize), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegQueryValueExW, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let mut value_type = REG_VALUE_TYPE(0);
    let mut byte_count = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::null(),
            None,
            Some(&mut value_type),
            None,
            Some(&mut byte_count),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok((Vec::new(), 0));
    }
    if status != ERROR_SUCCESS {
        return Err(format!(
            "读取驱动目录注册表值失败：Win32 error {}。",
            status.0
        ));
    }
    if value_type != REG_SZ && value_type != REG_EXPAND_SZ && value_type != REG_MULTI_SZ {
        // PowerShell's RegistryKey.GetValue returns a non-string value here; the old
        // pipeline filtered those values out instead of treating them as folder names.
        return Ok((Vec::new(), 0));
    }
    let byte_count_usize = byte_count as usize;
    if byte_count_usize == 0 {
        return Ok((Vec::new(), 0));
    }
    if byte_count_usize > MAX_DRIVER_REGISTRY_VALUE_BYTES || byte_count_usize % 2 != 0 {
        return Err("驱动目录注册表值超过大小上限或不是有效 UTF-16。".to_owned());
    }
    let mut units = vec![0u16; byte_count_usize / 2];
    let mut actual_byte_count = byte_count;
    let mut actual_type = REG_VALUE_TYPE(0);
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::null(),
            None,
            Some(&mut actual_type),
            Some(units.as_mut_ptr().cast::<u8>()),
            Some(&mut actual_byte_count),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!(
            "复核驱动目录注册表值失败：Win32 error {}。",
            status.0
        ));
    }
    if actual_byte_count > byte_count {
        return Err("驱动目录注册表值读取期间发生变化。".to_owned());
    }
    let actual_byte_count = actual_byte_count as usize;
    if actual_byte_count % 2 != 0 || actual_type != value_type {
        return Err("驱动目录注册表值读取期间发生变化。".to_owned());
    }
    units.truncate(actual_byte_count / 2);
    let folders = if actual_type == REG_SZ {
        vec![decode_registry_string(&units)?]
    } else if actual_type == REG_EXPAND_SZ {
        let value = decode_registry_string(&units)?;
        vec![expand_registry_environment_string(&value)?]
    } else {
        decode_registry_multi_string(&units)?
    };
    if folders.len() > MAX_DRIVER_FOLDER_COUNT_PER_PACKAGE {
        return Err("单个驱动包的目录映射超过安全上限。".to_owned());
    }
    Ok((
        folders
            .into_iter()
            .filter(|folder| !folder.is_empty())
            .collect(),
        actual_byte_count,
    ))
}

fn decode_registry_string(units: &[u16]) -> Result<String, String> {
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    if units[end..].iter().any(|unit| *unit != 0) {
        return Err("驱动目录注册表字符串包含无效的嵌入数据。".to_owned());
    }
    String::from_utf16(&units[..end])
        .map_err(|_| "驱动目录注册表字符串包含无效 UTF-16。".to_owned())
}

fn decode_registry_multi_string(units: &[u16]) -> Result<Vec<String>, String> {
    if units.len() < 2 || units[units.len() - 2..].iter().any(|unit| *unit != 0) {
        return Err("驱动目录注册表多字符串缺少双零结束符。".to_owned());
    }
    let mut values = Vec::new();
    let mut start = 0usize;
    for (index, unit) in units.iter().enumerate() {
        if *unit != 0 {
            continue;
        }
        if index == start {
            if units[index..].iter().any(|remaining| *remaining != 0) {
                return Err("驱动目录注册表多字符串格式异常。".to_owned());
            }
            return Ok(values);
        }
        values.push(
            String::from_utf16(&units[start..index])
                .map_err(|_| "驱动目录注册表多字符串包含无效 UTF-16。".to_owned())?,
        );
        start = index + 1;
    }
    Err("驱动目录注册表多字符串缺少结束符。".to_owned())
}

fn expand_registry_environment_string(value: &str) -> Result<String, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;

    let source = value
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let required = unsafe { ExpandEnvironmentStringsW(PCWSTR::from_raw(source.as_ptr()), None) };
    if required == 0 || required > 32_768 {
        return Err("展开驱动目录环境变量失败或超过安全上限。".to_owned());
    }
    let mut expanded = vec![0u16; required as usize];
    let written = unsafe {
        ExpandEnvironmentStringsW(PCWSTR::from_raw(source.as_ptr()), Some(&mut expanded))
    };
    if written == 0 || written > required {
        return Err("展开驱动目录环境变量失败。".to_owned());
    }
    let length = written.saturating_sub(1) as usize;
    String::from_utf16(&expanded[..length])
        .map_err(|_| "展开后的驱动目录包含无效 UTF-16。".to_owned())
}

#[derive(Default)]
struct DriverVariantGuard(windows::Win32::System::Com::VARIANT);

impl Drop for DriverVariantGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Ole::VariantClear(&mut self.0) };
    }
}

struct DriverComApartment;

impl Drop for DriverComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

struct DriverRegistryKey(windows::Win32::System::Registry::HKEY);

impl Drop for DriverRegistryKey {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
    }
}

fn driver_store_root() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join("DriverStore")
        .join("FileRepository")
}

fn safe_child_name(value: &str) -> bool {
    !value.is_empty()
        && !value
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':'))
        && !value.contains("..")
        && Path::new(value)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

fn export_identity_matches(selected: &KuduDriverExportSelection, current: &RawKuduDriver) -> bool {
    selected
        .published_name
        .eq_ignore_ascii_case(&current.published_name)
        && selected
            .original_name
            .eq_ignore_ascii_case(&current.original_name)
        && selected.provider.eq_ignore_ascii_case(&current.provider)
        && selected
            .class_name
            .eq_ignore_ascii_case(&current.class_name)
        && selected.version.eq_ignore_ascii_case(&current.version)
}

fn export_item(
    published_name: &str,
    status: KuduDriverExportItemStatus,
    output_directory: String,
    exported_inf_path: Option<String>,
    error: Option<String>,
) -> KuduDriverExportItemResult {
    KuduDriverExportItemResult {
        published_name: published_name.to_owned(),
        status,
        output_directory,
        exported_inf_path,
        error,
    }
}

fn validate_driver_export_target(target: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(target);
    if !path.is_absolute() {
        return Err("驱动导出目标必须是绝对路径。".to_owned());
    }
    let mut ancestor = path.as_path();
    loop {
        let metadata = fs::symlink_metadata(ancestor)
            .map_err(|error| format!("驱动导出目标或其父目录不可用：{error}"))?;
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            return Err(
                "驱动导出目标及其父目录必须是普通目录，不能包含链接或重解析点。".to_owned(),
            );
        }
        let Some(parent) = ancestor.parent() else {
            break;
        };
        if parent == ancestor {
            break;
        }
        ancestor = parent;
    }
    fs::canonicalize(&path).map_err(|error| format!("规范化驱动导出目标失败：{error}"))
}

fn create_unique_driver_export_directory(parent: &Path) -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    for attempt in 0..16u8 {
        let path = parent.join(format!(
            "AntiDefender-Drivers-{}-{timestamp}-{attempt}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("创建新的驱动导出目录失败：{error}")),
        }
    }
    Err("无法创建不覆盖已有内容的唯一驱动导出目录。".to_owned())
}

fn resolve_confirmed_driver_export_directory(
    parent: &Path,
    output_directory: &str,
) -> Result<PathBuf, String> {
    let candidate = PathBuf::from(output_directory);
    if !candidate.is_absolute() {
        return Err("确认的驱动导出目录必须是绝对路径。".to_owned());
    }
    let name = candidate
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| {
            name.starts_with("AntiDefender-Drivers-")
                && name.len() <= 128
                && !name.chars().any(char::is_control)
        })
        .ok_or_else(|| "确认的驱动导出目录名无效。".to_owned())?;
    let candidate_parent = candidate
        .parent()
        .ok_or_else(|| "确认的驱动导出目录缺少父目录。".to_owned())?;
    let canonical_candidate_parent =
        validate_driver_export_target(&candidate_parent.to_string_lossy())?;
    if canonical_candidate_parent != parent {
        return Err("确认的驱动导出目录不属于预览的父目录。".to_owned());
    }
    Ok(parent.join(name))
}

fn measure_driver_package_folders(folders: &[String]) -> (String, Option<u64>) {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    let mut total = 0u64;
    let mut complete = true;
    let driver_store = driver_store_root();
    for folder in folders {
        if !safe_child_name(folder) || !seen.insert(folder.to_ascii_lowercase()) {
            if !safe_child_name(folder) {
                complete = false;
            }
            continue;
        }
        let path = driver_store.join(folder);
        paths.push(path.to_string_lossy().into_owned());
        match directory_size(&path) {
            Ok(size) => total = total.saturating_add(size),
            Err(_) => complete = false,
        }
    }
    if paths.is_empty() {
        return (String::new(), None);
    }
    (paths.join("; "), complete.then_some(total))
}

fn directory_size(root: &Path) -> Result<u64, String> {
    let root_metadata =
        fs::symlink_metadata(root).map_err(|error| format!("读取驱动包目录大小失败：{error}"))?;
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err("驱动包目录不是普通目录。".to_owned());
    }
    let mut stack = vec![root.to_path_buf()];
    let mut total = 0u64;
    let mut visited = 0usize;
    while let Some(directory) = stack.pop() {
        visited += 1;
        if visited > 100_000 {
            return Err("驱动包目录超过大小扫描上限。".to_owned());
        }
        let entries =
            fs::read_dir(directory).map_err(|error| format!("读取驱动包目录失败：{error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("读取驱动包条目失败：{error}"))?;
            let metadata = fs::symlink_metadata(entry.path())
                .map_err(|error| format!("读取驱动包文件信息失败：{error}"))?;
            if metadata.file_type().is_symlink() {
                return Err("驱动包目录包含重解析点，无法准确计算大小。".to_owned());
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            } else if metadata.is_dir() {
                stack.push(entry.path());
            } else {
                return Err("驱动包目录包含无法识别的文件类型。".to_owned());
            }
        }
    }
    Ok(total)
}

fn find_inf_file(root: &Path) -> Result<Option<PathBuf>, String> {
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0usize;
    while let Some(directory) = stack.pop() {
        if visited >= 50_000 {
            return Err("驱动回滚副本超过目录扫描安全上限。".to_owned());
        }
        visited += 1;
        let entries =
            fs::read_dir(&directory).map_err(|error| format!("读取驱动回滚副本失败：{error}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_file()
                && path.extension().is_some_and(|extension| {
                    extension.to_string_lossy().eq_ignore_ascii_case("inf")
                })
            {
                return Ok(Some(path));
            }
            if metadata.is_dir() {
                stack.push(path);
            }
        }
    }
    Ok(None)
}

fn find_inf_file_matching(
    root: &Path,
    expected_file_name: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    let Some(expected_file_name) = expected_file_name else {
        return find_inf_file(root);
    };
    if !safe_child_name(expected_file_name)
        || !Path::new(expected_file_name)
            .extension()
            .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("inf"))
    {
        return Ok(None);
    }
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0usize;
    while let Some(directory) = stack.pop() {
        if visited >= 50_000 {
            return Err("驱动导出结果超过目录扫描安全上限。".to_owned());
        }
        visited += 1;
        let entries =
            fs::read_dir(&directory).map_err(|error| format!("读取驱动导出目录失败：{error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("读取驱动导出条目失败：{error}"))?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("读取驱动导出文件信息失败：{error}"))?;
            if is_reparse_point(&metadata) {
                continue;
            }
            if metadata.is_file()
                && path.file_name().is_some_and(|name| {
                    name.to_string_lossy()
                        .eq_ignore_ascii_case(expected_file_name)
                })
            {
                return Ok(Some(path));
            }
            if metadata.is_dir() {
                stack.push(path);
            }
        }
    }
    Ok(None)
}

fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}

fn validate_exported_inf_path(backup_root: &Path, candidate: &str) -> Result<PathBuf, String> {
    let metadata = fs::symlink_metadata(backup_root)
        .map_err(|error| format!("驱动回滚目录不可用：{error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("驱动回滚目录必须是普通目录，不能是符号链接。".to_owned());
    }
    let root =
        fs::canonicalize(backup_root).map_err(|error| format!("驱动回滚目录不可用：{error}"))?;
    let candidate = PathBuf::from(candidate);
    if !candidate.is_absolute()
        || !candidate
            .extension()
            .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("inf"))
    {
        return Err("回滚文件必须是绝对路径的 INF 文件。".to_owned());
    }
    let canonical =
        fs::canonicalize(&candidate).map_err(|error| format!("回滚 INF 文件不可用：{error}"))?;
    if !canonical.starts_with(&root) || !canonical.is_file() {
        return Err("拒绝从驱动回滚目录之外的文件安装驱动。".to_owned());
    }
    let mut parent = canonical.as_path();
    while let Some(current) = parent.parent() {
        if current == root {
            break;
        }
        let metadata = fs::symlink_metadata(current)
            .map_err(|error| format!("验证回滚目录结构失败：{error}"))?;
        if metadata.file_type().is_symlink() {
            return Err("回滚路径中包含符号链接，拒绝安装驱动。".to_owned());
        }
        parent = current;
    }
    Ok(canonical)
}

fn list_rollback_inf_paths(backup_root: &Path) -> Result<Vec<String>, String> {
    let root_metadata = match fs::symlink_metadata(backup_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取驱动回滚目录失败：{error}")),
    };
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err("驱动回滚目录必须是普通目录，不能是符号链接。".to_owned());
    }
    let root =
        fs::canonicalize(backup_root).map_err(|error| format!("解析驱动回滚目录失败：{error}"))?;
    let mut stack = vec![root.clone()];
    let mut paths = Vec::new();
    let mut visited = 0usize;
    while let Some(directory) = stack.pop() {
        if visited >= 100_000 {
            return Err("驱动回滚副本超过目录扫描安全上限。".to_owned());
        }
        visited += 1;
        for entry in fs::read_dir(&directory)
            .map_err(|error| format!("读取驱动回滚副本失败：{error}"))?
            .flatten()
        {
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                stack.push(path);
                continue;
            }
            if !metadata.is_file()
                || !path.extension().is_some_and(|extension| {
                    extension.to_string_lossy().eq_ignore_ascii_case("inf")
                })
            {
                continue;
            }
            let Ok(relative) = path.strip_prefix(&root) else {
                continue;
            };
            let components = relative.components().collect::<Vec<_>>();
            if components.len() < 3 {
                continue;
            }
            let Some(run_dir) = components
                .first()
                .and_then(|part| part.as_os_str().to_str())
            else {
                continue;
            };
            let Some(package_dir) = components.get(1).and_then(|part| part.as_os_str().to_str())
            else {
                continue;
            };
            if !run_dir.starts_with("driver-rollback-")
                || !validate_driver_package_name(package_dir)
            {
                continue;
            }
            if let Ok(validated) = validate_exported_inf_path(&root, &path.to_string_lossy()) {
                paths.push(validated.to_string_lossy().into_owned());
                if paths.len() >= 500 {
                    return Ok(paths);
                }
            }
        }
    }
    paths.sort_unstable();
    Ok(paths)
}

#[derive(Default)]
struct CommandOutput {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    timed_out: bool,
    cancelled: bool,
}

fn run_native(
    program: &str,
    args: &[&str],
    timeout: Duration,
    maximum: usize,
) -> Result<CommandOutput, String> {
    let executable = if program.eq_ignore_ascii_case("pnputil.exe") {
        system_pnputil_path()?
    } else {
        PathBuf::from(program)
    };
    run_command(Command::new(executable).args(args), timeout, maximum)
}

fn run_native_cancelable(
    program: &str,
    args: &[&str],
    timeout: Duration,
    maximum: usize,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<CommandOutput, String> {
    let executable = if program.eq_ignore_ascii_case("pnputil.exe") {
        system_pnputil_path()?
    } else {
        PathBuf::from(program)
    };
    run_command_with_cancel(
        Command::new(executable).args(args),
        timeout,
        maximum,
        is_cancelled,
    )
}

fn system_pnputil_path() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(format!(
            "读取 Windows 系统目录失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let system_directory = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
    let pnputil = system_directory.join("pnputil.exe");
    if !pnputil.is_file() {
        return Err("Windows 系统目录中缺少 pnputil.exe。".to_owned());
    }
    Ok(pnputil)
}

fn run_command(
    command: &mut Command,
    timeout: Duration,
    maximum: usize,
) -> Result<CommandOutput, String> {
    let never_cancel = || false;
    run_command_with_cancel(command, timeout, maximum, &never_cancel)
}

fn run_command_with_cancel(
    command: &mut Command,
    timeout: Duration,
    maximum: usize,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<CommandOutput, String> {
    if is_cancelled() {
        return Ok(CommandOutput {
            cancelled: true,
            ..CommandOutput::default()
        });
    }
    let executable = PathBuf::from(command.get_program());
    let started_at = SystemTime::now();
    let log_started = Instant::now();
    let mut child = command
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            let message = format!(
                "启动 {} 失败：{error}",
                command.get_program().to_string_lossy()
            );
            let _ = crate::append_system_process_log(crate::SystemProcessLogCapture {
                executable: &executable,
                started_at,
                exit_code: None,
                elapsed: log_started.elapsed(),
                timed_out: false,
                cancelled: false,
                stdout: "",
                stderr: &message,
                stdout_truncated: false,
                stderr_truncated: false,
            });
            message
        })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "读取子进程标准输出失败。".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "读取子进程错误输出失败。".to_owned())?;
    let stdout_reader = thread::spawn(move || read_bounded(stdout, maximum));
    let stderr_reader = thread::spawn(move || read_bounded(stderr, maximum));
    let started = Instant::now();
    let mut timed_out = false;
    let mut cancelled = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if is_cancelled() => {
                cancelled = true;
                kill_process_tree(&mut child);
                break child
                    .wait()
                    .map_err(|error| format!("等待已取消的子进程结束失败：{error}"))?;
            }
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                timed_out = true;
                kill_process_tree(&mut child);
                break child
                    .wait()
                    .map_err(|error| format!("等待子进程结束失败：{error}"))?;
            }
            Err(error) => {
                kill_process_tree(&mut child);
                return Err(format!("检查子进程状态失败：{error}"));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| "标准输出读取线程异常结束。".to_owned())??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "错误输出读取线程异常结束。".to_owned())??;
    let output = CommandOutput {
        exit_code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        timed_out,
        cancelled,
    };
    let _ = crate::append_system_process_log(crate::SystemProcessLogCapture {
        executable: &executable,
        started_at,
        exit_code: output.exit_code,
        elapsed: log_started.elapsed(),
        timed_out: output.timed_out,
        cancelled: output.cancelled,
        stdout: &output.stdout,
        stderr: &output.stderr,
        stdout_truncated: false,
        stderr_truncated: false,
    });
    if output.timed_out {
        return Err(format!("命令执行超过 {} 秒，已终止。", timeout.as_secs()));
    }
    Ok(output)
}

fn read_bounded(mut reader: impl Read, maximum: usize) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("读取子进程输出失败：{error}"))?;
        if count == 0 {
            return Ok(output);
        }
        if output.len().saturating_add(count) > maximum {
            return Err("子进程输出超过安全上限。".to_owned());
        }
        output.extend_from_slice(&buffer[..count]);
    }
}

fn kill_process_tree(child: &mut Child) {
    let pid = child.id().to_string();
    let taskkill = PathBuf::from("taskkill.exe");
    let _ = crate::run_hidden_output(
        Command::new(&taskkill).args(["/PID", &pid, "/T", "/F"]),
        &taskkill,
    );
    let _ = child.kill();
}

fn command_error(action: &str, output: &CommandOutput) -> String {
    let detail = if !output.stderr.trim().is_empty() {
        output.stderr.trim()
    } else {
        output.stdout.trim()
    };
    if detail.is_empty() {
        format!("{action}失败，退出码 {:?}。", output.exit_code)
    } else {
        format!(
            "{action}失败：{}",
            detail.chars().take(500).collect::<String>()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        normalize_driver_clean_error, validate_exported_inf_path, WindowsKuduDriverManager,
    };
    use std::path::PathBuf;

    #[test]
    fn manager_requires_injected_backup_location_and_exported_inf_is_confined() {
        let _constructor = WindowsKuduDriverManager::new;
        assert!(validate_exported_inf_path(&PathBuf::from("missing"), "C:\\outside.inf").is_err());
    }

    #[test]
    fn driver_clean_normalizes_in_use_failures_and_bounds_other_errors() {
        assert_eq!(
            normalize_driver_clean_error("The package is currently in use"),
            "Driver is currently in use by a device"
        );
        assert_eq!(
            normalize_driver_clean_error(r"delete failed at C:\outside\secret.inf"),
            "Windows 驱动管理器拒绝删除该驱动包。"
        );
    }
}
