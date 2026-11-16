use std::path::{Path, PathBuf};

use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_store::{
    normalize_rule_pack_filename, parse_rule_store_index, CcleanerRuleStoreItem,
    MAX_RULE_STORE_INDEX_BYTES,
};
use app_core::ccleaner_rules::{
    build_ccleaner_rule_type_order, parse_rule_pack, parse_rule_pack_for_import, CcleanerRule,
    MAX_RULE_PACK_BYTES,
};
use app_core::error::AppError;
use app_core::operation_id::OperationId;

use crate::hosts_update::download_https_payload;

const RULE_STORE_INDEX_URL: &str =
    "https://gitee.com/kio0/c_cleaner_plus/raw/master/config_store.json";
const RULE_PACK_DOWNLOAD_BASE: &str = "https://gitee.com/kio0/c_cleaner_plus/raw/master/config";
const MAX_LEGACY_CACHE_ENTRIES: usize = 4096;
const MAX_LEGACY_CACHE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CachedRulePack {
    pub filename: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RulePackDownloadOutcome {
    pub path: PathBuf,
    pub used_cached_fallback: bool,
}

#[derive(Clone, Debug)]
pub struct RulePackImportOutcome {
    pub builtin_rules: Option<Vec<CcleanerRule>>,
    pub custom_rules: Vec<CcleanerRule>,
    pub rule_type_order: Option<Vec<bool>>,
    pub added_rules: usize,
    pub skipped_duplicates: usize,
    pub used_cached_fallback: bool,
    pub state_applied: bool,
    pub warning: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCcleanerRuleStore;

impl WindowsCcleanerRuleStore {
    pub fn list_cached_rule_packs(&self) -> Result<Vec<CachedRulePack>, AppError> {
        let directory = rule_pack_cache_directory()?;
        migrate_legacy_rule_pack_cache(&directory)?;
        list_cached_rule_packs_in(&directory)
    }

    pub fn delete_cached_rule_pack(&self, filename: &str) -> Result<(), AppError> {
        delete_cached_rule_pack_in(&rule_pack_cache_directory()?, filename)
    }

    pub fn clear_cached_rule_packs(&self) -> Result<usize, AppError> {
        let directory = rule_pack_cache_directory()?;
        let packs = list_cached_rule_packs_in(&directory)?;
        for pack in &packs {
            delete_cached_rule_pack_in(&directory, &pack.filename)?;
        }
        Ok(packs.len())
    }

    pub fn open_cache_directory(&self) -> Result<(), AppError> {
        let directory = rule_pack_cache_directory()?;
        ensure_cache_path_safe(&directory)?;
        std::fs::create_dir_all(&directory)
            .map_err(|error| AppError::new(format!("创建规则包缓存目录失败：{error}")))?;
        ensure_cache_path_safe(&directory)?;
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

            let operation = "open".encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let executable = "explorer.exe"
                .encode_utf16()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let arguments = directory
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let result = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR::from_raw(operation.as_ptr()),
                    PCWSTR::from_raw(executable.as_ptr()),
                    PCWSTR::from_raw(arguments.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if result.0 as isize <= 32 {
                return Err(AppError::new(format!(
                    "打开规则包缓存目录失败（ShellExecute 返回 {}）。",
                    result.0 as isize
                )));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("C Cleaner Plus 规则商店仅支持 Windows。"))
        }
    }

    pub fn load_index(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<CcleanerRuleStoreItem>, AppError> {
        let bytes = download_https_payload(
            RULE_STORE_INDEX_URL,
            cancellation,
            MAX_RULE_STORE_INDEX_BYTES,
            "C Cleaner Plus 规则商店清单",
        )?;
        parse_rule_store_index(&bytes)
    }

    pub fn download_rule_pack(
        &self,
        item: &CcleanerRuleStoreItem,
        cancellation: &CancellationToken,
    ) -> Result<RulePackDownloadOutcome, AppError> {
        let filename = normalize_rule_pack_filename(&item.filename)
            .ok_or_else(|| AppError::new("规则商店文件名无效。"))?;
        let directory = rule_pack_cache_directory()?;
        let destination = directory.join(&filename);
        ensure_cache_path_safe(&directory)?;
        let encoded_filename =
            url::form_urlencoded::byte_serialize(filename.as_bytes()).collect::<String>();
        let url = format!("{RULE_PACK_DOWNLOAD_BASE}/{encoded_filename}");
        let download = download_https_payload(
            &url,
            cancellation,
            MAX_RULE_PACK_BYTES,
            "C Cleaner Plus 规则包",
        )
        .and_then(|bytes| {
            validate_rule_pack_bytes(&bytes)?;
            Ok(bytes)
        });
        let bytes = match download {
            Ok(bytes) => bytes,
            Err(error) => {
                return resolve_cached_fallback(
                    error,
                    cancellation.is_cancelled(),
                    &directory,
                    &destination,
                    bundled_rule_pack(&filename).as_deref(),
                );
            }
        };
        ensure_cache_path_safe(&directory)?;
        std::fs::create_dir_all(&directory)
            .map_err(|error| AppError::new(format!("无法创建规则包缓存目录：{error}")))?;
        ensure_cache_path_safe(&directory)?;
        write_cache_file_atomically(&destination, &bytes)?;
        Ok(RulePackDownloadOutcome {
            path: destination,
            used_cached_fallback: false,
        })
    }

    pub fn download_and_import_rule_pack(
        &self,
        item: &CcleanerRuleStoreItem,
        cancellation: &CancellationToken,
    ) -> Result<RulePackImportOutcome, AppError> {
        let download = self.download_rule_pack(item, cancellation)?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("规则包导入已取消。"));
        }
        validate_cached_rule_pack(&download.path)?;
        let bytes = std::fs::read(&download.path)
            .map_err(|error| AppError::new(format!("读取下载规则包失败：{error}")))?;
        let json = std::str::from_utf8(&bytes)
            .map_err(|error| AppError::new(format!("规则包不是有效 UTF-8：{error}")))?;
        let (imported, saved_state, pack_duplicates) = parse_rule_pack_for_import(json)?;

        let (mut all_rules, _) = crate::load_default_ccleaner_rules_for_manager()?;
        let existing_custom = crate::load_custom_ccleaner_rules()?;
        all_rules.extend(existing_custom);
        let mut identities = crate::default_ccleaner_rule_import_identities()?;
        identities.extend(
            all_rules
                .iter()
                .filter(|rule| rule.is_custom)
                .map(rule_import_identity),
        );
        let mut added_rules = 0;
        let mut skipped_duplicates = pack_duplicates;
        for mut rule in imported {
            rule.is_custom = true;
            if identities.insert(rule_import_identity(&rule)) {
                all_rules.push(rule);
                added_rules += 1;
            } else {
                skipped_duplicates += 1;
            }
        }

        let state_applied = saved_state.is_some();
        if let Some(state) = saved_state.as_ref() {
            crate::apply_imported_ccleaner_rule_state(&mut all_rules, state)?;
        }
        let rule_type_order = state_applied.then(|| build_ccleaner_rule_type_order(&all_rules));
        let custom_rules = all_rules
            .iter()
            .filter(|rule| rule.is_custom)
            .cloned()
            .collect::<Vec<_>>();
        let builtin_rules = all_rules
            .iter()
            .filter(|rule| !rule.is_custom)
            .cloned()
            .collect::<Vec<_>>();

        if cancellation.is_cancelled() {
            return Err(AppError::new("规则包导入已取消。"));
        }
        if added_rules > 0 || state_applied {
            crate::save_custom_ccleaner_rules(&custom_rules)?;
        }
        let warning = if state_applied {
            crate::save_default_ccleaner_rule_state(&builtin_rules)
                .err()
                .map(|error| error.to_string())
        } else {
            None
        };

        Ok(RulePackImportOutcome {
            builtin_rules: state_applied.then_some(builtin_rules),
            custom_rules,
            rule_type_order,
            added_rules,
            skipped_duplicates,
            used_cached_fallback: download.used_cached_fallback,
            state_applied,
            warning,
        })
    }
}

fn rule_import_identity(rule: &CcleanerRule) -> String {
    serde_json::to_string(&(
        rule.name.as_str(),
        rule.path.as_str(),
        rule.kind.as_str(),
        rule.pattern.as_str(),
    ))
    .unwrap_or_default()
}

fn list_cached_rule_packs_in(directory: &Path) -> Result<Vec<CachedRulePack>, AppError> {
    ensure_cache_path_safe(directory)?;
    let mut packs = Vec::new();
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(packs),
        Err(error) => return Err(AppError::new(format!("读取规则包缓存目录失败：{error}"))),
    };
    for entry in entries {
        let entry =
            entry.map_err(|error| AppError::new(format!("读取规则包缓存目录条目失败：{error}")))?;
        let Some(filename) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if normalize_rule_pack_filename(&filename).is_none() {
            continue;
        }
        let path = entry.path();
        ensure_cache_path_safe(&path)?;
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| AppError::new(format!("读取规则包缓存信息失败：{error}")))?;
        if !metadata.file_type().is_file() || metadata.len() > MAX_RULE_PACK_BYTES as u64 {
            continue;
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| AppError::new(format!("读取规则包缓存失败：{error}")))?;
        let Ok(content) = std::str::from_utf8(&bytes) else {
            continue;
        };
        if parse_rule_pack(content).is_err() {
            continue;
        }
        packs.push(CachedRulePack {
            filename,
            size_bytes: metadata.len(),
        });
    }
    packs.sort_by_key(|pack| pack.filename.to_lowercase());
    Ok(packs)
}

fn validate_rule_pack_bytes(bytes: &[u8]) -> Result<(), AppError> {
    if bytes.len() > MAX_RULE_PACK_BYTES {
        return Err(AppError::new("规则包超过 4 MiB 大小限制。"));
    }
    let content = std::str::from_utf8(bytes)
        .map_err(|error| AppError::new(format!("规则包不是有效 UTF-8：{error}")))?;
    parse_rule_pack(content).map(|_| ())
}

fn validate_cached_rule_pack(path: &Path) -> Result<(), AppError> {
    ensure_cache_path_safe(path)?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取规则包缓存信息失败：{error}")))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_RULE_PACK_BYTES as u64 {
        return Err(AppError::new("规则包缓存不是大小受限的普通文件。"));
    }
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::new(format!("读取规则包缓存失败：{error}")))?;
    validate_rule_pack_bytes(&bytes)
}

fn resolve_cached_fallback(
    download_error: AppError,
    cancelled: bool,
    cache_directory: &Path,
    cached_path: &Path,
    bundled_content: Option<&[u8]>,
) -> Result<RulePackDownloadOutcome, AppError> {
    if cancelled {
        return Err(download_error);
    }
    if validate_cached_rule_pack(cached_path).is_ok() {
        return Ok(RulePackDownloadOutcome {
            path: cached_path.to_path_buf(),
            used_cached_fallback: true,
        });
    }
    if let Some(content) = bundled_content {
        validate_rule_pack_bytes(content)?;
        ensure_cache_path_safe(cache_directory)?;
        std::fs::create_dir_all(cache_directory)
            .map_err(|error| AppError::new(format!("创建规则包缓存目录失败：{error}")))?;
        ensure_cache_path_safe(cache_directory)?;
        write_cache_file_atomically(cached_path, content)?;
        return Ok(RulePackDownloadOutcome {
            path: cached_path.to_path_buf(),
            used_cached_fallback: true,
        });
    }
    Err(download_error)
}

fn bundled_rule_pack(filename: &str) -> Option<Vec<u8>> {
    let filename = normalize_rule_pack_filename(filename)?;
    let executable = std::env::current_exe().ok()?;
    let current_directory = std::env::current_dir().ok();
    let roots = executable
        .ancestors()
        .map(Path::to_path_buf)
        .chain(current_directory)
        .collect::<Vec<_>>();
    bundled_rule_pack_in_roots(&roots, &filename)
}

fn bundled_rule_pack_in_roots(roots: &[PathBuf], filename: &str) -> Option<Vec<u8>> {
    use std::io::Read;

    let filename = normalize_rule_pack_filename(filename)?;
    for root in roots {
        let candidates = [
            root.join(&filename),
            root.join("config").join(&filename),
            root.join("runtimes")
                .join("cCleanerPlus")
                .join("upstream")
                .join("config")
                .join(&filename),
            root.join("scripts")
                .join("cCleanerPlus")
                .join("upstream")
                .join("config")
                .join(&filename),
        ];
        for path in candidates {
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if !metadata.file_type().is_file() || metadata.len() > MAX_RULE_PACK_BYTES as u64 {
                continue;
            }
            let Ok(file) = std::fs::File::open(path) else {
                continue;
            };
            let mut bytes = Vec::with_capacity(metadata.len() as usize);
            if file
                .take((MAX_RULE_PACK_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
                .is_err()
                || bytes.len() > MAX_RULE_PACK_BYTES
            {
                continue;
            }
            if validate_rule_pack_bytes(&bytes).is_ok() {
                return Some(bytes);
            }
        }
    }
    None
}

fn delete_cached_rule_pack_in(directory: &Path, filename: &str) -> Result<(), AppError> {
    let filename = normalize_rule_pack_filename(filename)
        .ok_or_else(|| AppError::new("规则包文件名无效。"))?;
    let path = directory.join(filename);
    ensure_cache_path_safe(directory)?;
    ensure_cache_path_safe(&path)?;
    let metadata = std::fs::symlink_metadata(&path)
        .map_err(|error| AppError::new(format!("读取规则包缓存信息失败：{error}")))?;
    if !metadata.file_type().is_file() {
        return Err(AppError::new("目标不是普通规则包文件，拒绝删除。"));
    }
    std::fs::remove_file(&path)
        .map_err(|error| AppError::new(format!("删除规则包缓存失败：{error}")))
}

fn rule_pack_cache_directory() -> Result<PathBuf, AppError> {
    let directory = crate::current_ccleaner_data_directory()?.join("ccleaner-rule-packs");
    if !directory.is_absolute() {
        return Err(AppError::new(
            "C Cleaner Plus 配置目录必须是绝对路径，无法缓存规则包。",
        ));
    }
    Ok(directory)
}

fn migrate_legacy_rule_pack_cache(destination: &Path) -> Result<(), AppError> {
    let selected_directory = crate::current_ccleaner_data_directory()?;
    migrate_legacy_rule_pack_cache_from(&selected_directory, destination)?;
    let Some(application_directory) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
    else {
        return Ok(());
    };
    let locator = application_directory.join("cdisk_cleaner_bootstrap.json");
    if !locator.exists() {
        return Ok(());
    }
    ensure_cache_path_safe(&locator)?;
    let locator_metadata = std::fs::symlink_metadata(&locator)
        .map_err(|error| AppError::new(format!("读取旧版规则缓存定位文件失败：{error}")))?;
    if !locator_metadata.file_type().is_file() || locator_metadata.len() > 64 * 1024 {
        return Err(AppError::new(
            "旧版规则缓存定位文件不是有效的小型普通文件。",
        ));
    }
    let locator_bytes = std::fs::read(&locator)
        .map_err(|error| AppError::new(format!("读取旧版规则缓存定位文件失败：{error}")))?;
    let locator_json: serde_json::Value = serde_json::from_slice(&locator_bytes)
        .map_err(|error| AppError::new(format!("解析旧版规则缓存定位文件失败：{error}")))?;
    let Some(config_directory) = locator_json
        .get("config_dir")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return Ok(());
    };
    let source = PathBuf::from(config_directory);
    if !source.is_absolute() || source == destination {
        return Ok(());
    }
    migrate_legacy_rule_pack_cache_from(&source, destination)
}

fn migrate_legacy_rule_pack_cache_from(source: &Path, destination: &Path) -> Result<(), AppError> {
    ensure_cache_path_safe(source)?;
    use std::hash::{Hash, Hasher};
    let mut source_hasher = std::collections::hash_map::DefaultHasher::new();
    source.to_string_lossy().hash(&mut source_hasher);
    let marker = destination.join(format!(
        "legacy-config-dir-cache-{:016x}-migrated-v1.state",
        source_hasher.finish()
    ));
    ensure_cache_path_safe(&marker)?;
    if marker.exists() {
        return Ok(());
    }
    let entries = match std::fs::read_dir(source) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AppError::new(format!(
                "读取旧版规则包缓存目录失败：{error}"
            )));
        }
    };
    std::fs::create_dir_all(destination)
        .map_err(|error| AppError::new(format!("创建规则包缓存目录失败：{error}")))?;
    ensure_cache_path_safe(destination)?;
    let mut scanned_entries = 0usize;
    let mut copied_bytes = 0u64;
    for entry in entries {
        if scanned_entries >= MAX_LEGACY_CACHE_ENTRIES {
            break;
        }
        scanned_entries += 1;
        let entry =
            entry.map_err(|error| AppError::new(format!("读取旧版规则包缓存条目失败：{error}")))?;
        let Some(filename) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if normalize_rule_pack_filename(&filename).is_none() {
            continue;
        }
        let source_file = entry.path();
        ensure_cache_path_safe(&source_file)?;
        let metadata = std::fs::symlink_metadata(&source_file)
            .map_err(|error| AppError::new(format!("读取旧版规则包信息失败：{error}")))?;
        if !metadata.file_type().is_file()
            || metadata.len() > MAX_RULE_PACK_BYTES as u64
            || copied_bytes.saturating_add(metadata.len()) > MAX_LEGACY_CACHE_BYTES
        {
            continue;
        }
        let bytes = std::fs::read(&source_file)
            .map_err(|error| AppError::new(format!("读取旧版规则包失败：{error}")))?;
        let Ok(content) = std::str::from_utf8(&bytes) else {
            continue;
        };
        if parse_rule_pack(content).is_err() {
            continue;
        }
        let target = destination.join(filename);
        ensure_cache_path_safe(&target)?;
        if target.exists() {
            continue;
        }
        write_cache_file_atomically(&target, &bytes)?;
        copied_bytes = copied_bytes.saturating_add(bytes.len() as u64);
    }
    write_cache_file_atomically(&marker, b"copied-legacy-rule-packs-v1\n")
}

fn ensure_cache_path_safe(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
        };

        let mut current = Some(path);
        while let Some(ancestor) = current {
            let wide = ancestor
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                let error = std::io::Error::last_os_error();
                if matches!(
                    error.raw_os_error(),
                    Some(code) if code == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.0 as i32
                        || code == windows::Win32::Foundation::ERROR_PATH_NOT_FOUND.0 as i32
                ) {
                    current = ancestor.parent();
                    continue;
                }
                return Err(AppError::new(format!(
                    "检查规则包缓存路径失败：{}：{error}",
                    ancestor.display()
                )));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(AppError::new(format!(
                    "规则包缓存路径包含重解析点：{}",
                    ancestor.display()
                )));
            }
            current = ancestor.parent();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        return Err(AppError::new("C Cleaner Plus 规则商店仅支持 Windows。"));
    }
    Ok(())
}

fn write_cache_file_atomically(destination: &Path, bytes: &[u8]) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::io::Write;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };

        ensure_cache_path_safe(destination)?;
        let parent = destination
            .parent()
            .ok_or_else(|| AppError::new("规则包缓存文件缺少父目录。"))?;
        let temporary = parent.join(format!("rule-pack-{}.tmp", OperationId::new()));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| AppError::new(format!("创建规则包临时文件失败：{error}")))?;
        if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&temporary);
            return Err(AppError::new(format!("写入规则包临时文件失败：{error}")));
        }
        drop(file);
        ensure_cache_path_safe(destination)?;
        let source = temporary
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let target = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if !moved.as_bool() {
            let error = std::io::Error::last_os_error();
            let _ = std::fs::remove_file(&temporary);
            return Err(AppError::new(format!("保存规则包缓存失败：{error}")));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (destination, bytes);
        Err(AppError::new("C Cleaner Plus 规则商店仅支持 Windows。"))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        bundled_rule_pack_in_roots, delete_cached_rule_pack_in, ensure_cache_path_safe,
        list_cached_rule_packs_in, migrate_legacy_rule_pack_cache_from, resolve_cached_fallback,
        write_cache_file_atomically,
    };
    use app_core::operation_id::OperationId;

    #[test]
    fn cache_writer_atomically_creates_and_replaces_rule_packs() {
        let directory =
            std::env::temp_dir().join(format!("ccleaner-rule-store-{}", OperationId::new()));
        std::fs::create_dir(&directory).expect("create isolated test directory");
        let destination = directory.join("sample_rules.json");

        ensure_cache_path_safe(&directory).expect("ordinary local temp directory is safe");
        write_cache_file_atomically(&destination, br#"[{"name":"first"}]"#)
            .expect("write initial cache");
        write_cache_file_atomically(&destination, br#"[{"name":"second"}]"#)
            .expect("atomically replace cache");

        assert_eq!(
            std::fs::read(&destination).expect("read cached pack"),
            br#"[{"name":"second"}]"#
        );
        std::fs::remove_dir_all(&directory).expect("remove isolated test directory");
    }

    #[test]
    fn cache_manager_only_lists_valid_rule_packs_and_deletes_a_bare_filename() {
        let directory =
            std::env::temp_dir().join(format!("ccleaner-cache-manager-{}", OperationId::new()));
        std::fs::create_dir(&directory).expect("create isolated test directory");
        let valid_filename = "valid_pack.json";
        let valid_path = directory.join(valid_filename);
        let invalid_path = directory.join("invalid.json");
        std::fs::write(&valid_path, r#"[["sample","C:\\Temp","dir",true,"test"]]"#)
            .expect("write valid rule pack");
        std::fs::write(&invalid_path, "not a rule pack").expect("write invalid rule pack");

        let listed = list_cached_rule_packs_in(&directory).expect("list valid cached packs");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].filename, valid_filename);
        assert!(delete_cached_rule_pack_in(&directory, "../invalid.json").is_err());
        delete_cached_rule_pack_in(&directory, valid_filename).expect("delete selected pack");
        assert!(!valid_path.exists());
        assert!(invalid_path.exists());
        std::fs::remove_dir_all(&directory).expect("remove isolated test directory");
    }

    #[test]
    fn legacy_cache_migration_copies_once_and_preserves_existing_newer_cache() {
        let root =
            std::env::temp_dir().join(format!("ccleaner-legacy-cache-{}", OperationId::new()));
        let source = root.join("legacy-config");
        let destination = root.join("new-cache");
        std::fs::create_dir_all(&source).expect("create legacy cache directory");
        std::fs::create_dir_all(&destination).expect("create new cache directory");
        let copied = source.join("legacy_pack.json");
        let invalid = source.join("invalid.json");
        std::fs::write(&copied, r#"[["legacy","C:\\Temp","dir",true,"old"]]"#)
            .expect("write legacy package");
        std::fs::write(&invalid, "invalid").expect("write invalid package");
        let existing = destination.join("existing_pack.json");
        std::fs::write(&existing, b"newer-cache").expect("write existing new cache");
        std::fs::write(
            source.join("existing_pack.json"),
            r#"[["legacy","C:\\Temp","dir",true,"old"]]"#,
        )
        .expect("write same-name legacy package");

        migrate_legacy_rule_pack_cache_from(&source, &destination).expect("migrate legacy cache");
        assert_eq!(
            std::fs::read(destination.join("legacy_pack.json")).unwrap(),
            std::fs::read(&copied).unwrap()
        );
        assert_eq!(std::fs::read(&existing).unwrap(), b"newer-cache");
        assert!(copied.exists(), "migration must preserve the old cache");
        std::fs::write(
            source.join("later_pack.json"),
            r#"[["later","C:\\Temp","dir",true,"old"]]"#,
        )
        .expect("write package after first migration");
        migrate_legacy_rule_pack_cache_from(&source, &destination).expect("repeat migration");
        assert!(!destination.join("later_pack.json").exists());
        std::fs::remove_dir_all(&root).expect("remove isolated test directory");
    }

    #[test]
    fn remote_failure_uses_only_valid_cache_and_never_masks_cancellation() {
        let directory =
            std::env::temp_dir().join(format!("ccleaner-cache-fallback-{}", OperationId::new()));
        std::fs::create_dir(&directory).expect("create isolated test directory");
        let valid_path = directory.join("valid_pack.json");
        std::fs::write(&valid_path, r#"[["valid","C:\\Temp","dir",true,"test"]]"#)
            .expect("write valid cache");
        let outcome = resolve_cached_fallback(
            app_core::error::AppError::new("remote failed"),
            false,
            &directory,
            &valid_path,
            None,
        )
        .expect("use valid cache after remote failure");
        assert!(outcome.used_cached_fallback);
        assert_eq!(outcome.path, valid_path);
        assert!(resolve_cached_fallback(
            app_core::error::AppError::new("cancelled"),
            true,
            &directory,
            &valid_path,
            Some(br#"[["builtin","C:\\Temp","dir",true,"sample"]]"#),
        )
        .is_err());
        let invalid_path = directory.join("invalid_pack.json");
        std::fs::write(&invalid_path, "invalid").expect("write invalid cache");
        assert!(resolve_cached_fallback(
            app_core::error::AppError::new("remote failed"),
            false,
            &directory,
            &invalid_path,
            None,
        )
        .is_err());
        std::fs::remove_dir_all(&directory).expect("remove isolated test directory");
    }

    #[test]
    fn resolves_a_valid_pack_from_packaged_resource_directories() {
        let root =
            std::env::temp_dir().join(format!("ccleaner-packaged-rules-{}", OperationId::new()));
        let directory = root
            .join("runtimes")
            .join("cCleanerPlus")
            .join("upstream")
            .join("config");
        std::fs::create_dir_all(&directory).expect("create packaged resource directory");
        let content = br#"[["builtin","C:\\Temp","dir",true,"sample"]]"#;
        std::fs::write(directory.join("common_custom_rules.json"), content)
            .expect("write packaged rule fixture");

        let resolved =
            bundled_rule_pack_in_roots(std::slice::from_ref(&root), "common_custom_rules.json")
                .expect("resolve a supported packaged rule pack");
        assert_eq!(resolved, content);
        assert!(bundled_rule_pack_in_roots(
            std::slice::from_ref(&root),
            "../common_custom_rules.json"
        )
        .is_none());
        assert!(bundled_rule_pack_in_roots(std::slice::from_ref(&root), "missing.json").is_none());
        std::fs::remove_dir_all(root).expect("remove isolated test directory");
    }

    #[test]
    fn remote_failure_materializes_a_valid_embedded_pack_in_the_cache() {
        let root =
            std::env::temp_dir().join(format!("ccleaner-bundled-fallback-{}", OperationId::new()));
        let cache = root.join("rule-cache");
        let path = cache.join("common_custom_rules.json");
        let bundled = br#"[["builtin","C:\\Temp","dir",true,"sample"]]"#;

        let outcome = resolve_cached_fallback(
            app_core::error::AppError::new("remote failed"),
            false,
            &cache,
            &path,
            Some(bundled),
        )
        .expect("use embedded pack after remote and cache misses");

        assert!(outcome.used_cached_fallback);
        assert_eq!(outcome.path, path);
        assert_eq!(std::fs::read(&outcome.path).unwrap(), bundled);
        assert_eq!(list_cached_rule_packs_in(&cache).unwrap().len(), 1);
        std::fs::remove_dir_all(root).expect("remove isolated test directory");
    }
}
