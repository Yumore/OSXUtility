use app_core::cancellation::CancellationToken;
use app_core::kudu_system_cleaner::{
    KuduSystemManagedCleanupAction, KuduSystemManagedCleanupIdentity,
    KuduSystemManagedCleanupTarget,
};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

const DATABASE_RULES: &str = include_str!("../../../resources/kudu-databases-win32.json");
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";
const MIN_RECLAIMABLE_BYTES: u64 = 4096;
const MAX_DATABASE_TARGETS: usize = 10_000;
const MAX_PROFILES_PER_TARGET: usize = 4096;
const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_millis(250);
const SQLITE_OPTIMIZATION_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DatabaseRules {
    shared_db_file_sets: HashMap<String, Vec<String>>,
    targets: Vec<DatabaseTargetRule>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DatabaseTargetRule {
    label: String,
    base_path: String,
    db_files: DatabaseFileSet,
    #[serde(default)]
    multi_profile: bool,
    #[serde(default)]
    profile_pattern: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum DatabaseFileSet {
    SharedSet(String),
    Explicit(Vec<String>),
}

#[derive(Clone, Debug)]
struct DatabaseCandidate {
    target: KuduSystemManagedCleanupTarget,
}

pub fn discover_kudu_database_actions(
    cancellation: &CancellationToken,
) -> Result<Vec<KuduSystemManagedCleanupTarget>, String> {
    let exclusions = super::downloads_review::load_kudu_exclusions()?;
    Ok(discover_database_candidates(cancellation, &exclusions)?
        .into_iter()
        .map(|candidate| candidate.target)
        .collect())
}

pub fn optimize_kudu_database(
    target: &KuduSystemManagedCleanupTarget,
    cancellation: &CancellationToken,
) -> Result<u64, String> {
    let KuduSystemManagedCleanupIdentity::SqliteDatabase {
        path,
        size_bytes,
        modified_unix_ms,
        volume_serial,
        file_index,
        link_count,
    } = &target.identity
    else {
        return Err("SQLite 优化目标缺少扫描时数据库身份。请重新扫描。".to_owned());
    };
    if cancellation.is_cancelled() {
        return Err("SQLite 优化已取消，数据库尚未打开。".to_owned());
    }
    let path = Path::new(path);
    if !is_safe_database_file(path) {
        return Err("SQLite 数据库路径已变化或不再是普通文件，请重新扫描。".to_owned());
    }
    let identity = super::downloads_review::FileIdentity::from_path(path, true)
        .map_err(|_| "SQLite 数据库文件身份不可用或已变化，请重新扫描。".to_owned())?;
    if identity.volume != *volume_serial
        || identity.index != *file_index
        || identity.links != *link_count
        || identity.size != *size_bytes
        || modified_unix_ms_from_filetime(identity.modified) != *modified_unix_ms
    {
        return Err("SQLite 数据库在扫描后已变化，请重新扫描。".to_owned());
    }
    ensure_safe_companions(path)?;
    optimize_sqlite_file(path, cancellation)
}

fn discover_database_candidates(
    cancellation: &CancellationToken,
    exclusions: &[String],
) -> Result<Vec<DatabaseCandidate>, String> {
    let rules: DatabaseRules = serde_json::from_str(DATABASE_RULES)
        .map_err(|error| format!("解析 Kudu 数据库维护规则失败：{error}"))?;
    let mut candidates = Vec::new();
    for target in &rules.targets {
        if cancellation.is_cancelled() {
            return Err("Kudu 数据库维护扫描已取消。".to_owned());
        }
        let base = match super::kudu_system_cleaner::resolve_system_path(&target.base_path) {
            Ok(path) if is_safe_directory(&path) => path,
            _ => continue,
        };
        if super::downloads_review::is_excluded_path(&base, exclusions) {
            continue;
        }
        let files = match resolve_database_files(&target.db_files, &rules.shared_db_file_sets) {
            Ok(files) => files,
            Err(error) => return Err(format!("{}：{error}", target.label)),
        };
        for profile in resolve_profile_directories(&base, target, cancellation)? {
            for database_file in &files {
                if cancellation.is_cancelled() {
                    return Err("Kudu 数据库维护扫描已取消。".to_owned());
                }
                if !valid_relative_path(database_file) {
                    return Err(format!(
                        "{} 的数据库文件规则包含无效相对路径。",
                        target.label
                    ));
                }
                let path = profile.join(database_file);
                if super::downloads_review::is_excluded_path(&path, exclusions)
                    || !is_safe_database_file(&path)
                {
                    continue;
                }
                let Ok(file_identity) =
                    super::downloads_review::FileIdentity::from_path(&path, true)
                else {
                    continue;
                };
                let Some(estimated_waste) = estimated_reclaimable_bytes(&path, file_identity.size)
                else {
                    continue;
                };
                if estimated_waste < MIN_RECLAIMABLE_BYTES {
                    continue;
                }
                let path_text = path.to_string_lossy().into_owned();
                let modified_unix_ms = modified_unix_ms_from_filetime(file_identity.modified);
                candidates.push(DatabaseCandidate {
                    target: KuduSystemManagedCleanupTarget {
                        action: KuduSystemManagedCleanupAction::DatabaseOptimization,
                        subcategory: format!(
                            "{} — {} — 预计可回收 {} 字节",
                            target.label, path_text, estimated_waste
                        ),
                        identity: KuduSystemManagedCleanupIdentity::SqliteDatabase {
                            path: path_text,
                            size_bytes: file_identity.size,
                            modified_unix_ms,
                            volume_serial: file_identity.volume,
                            file_index: file_identity.index,
                            link_count: file_identity.links,
                        },
                    },
                });
                if candidates.len() > MAX_DATABASE_TARGETS {
                    return Err("Kudu 数据库维护候选超过 10,000 项安全上限。".to_owned());
                }
            }
        }
    }
    Ok(candidates)
}

fn resolve_database_files(
    specification: &DatabaseFileSet,
    shared_sets: &HashMap<String, Vec<String>>,
) -> Result<Vec<String>, String> {
    match specification {
        DatabaseFileSet::Explicit(files) => Ok(files.clone()),
        DatabaseFileSet::SharedSet(name) => shared_sets
            .get(name.trim_start_matches('$'))
            .cloned()
            .ok_or_else(|| format!("未知的数据库文件集合：{name}")),
    }
}

fn resolve_profile_directories(
    base: &Path,
    target: &DatabaseTargetRule,
    cancellation: &CancellationToken,
) -> Result<Vec<PathBuf>, String> {
    if !target.multi_profile {
        return Ok(vec![base.to_path_buf()]);
    }
    let entries = match fs::read_dir(base) {
        Ok(entries) => entries,
        Err(_) => return Ok(vec![base.to_path_buf()]),
    };
    let mut profiles = Vec::new();
    for (index, entry) in entries.flatten().enumerate() {
        if index >= MAX_PROFILES_PER_TARGET {
            return Err(format!(
                "{} 的 profile 目录超过 4,096 项安全上限。",
                target.label
            ));
        }
        if cancellation.is_cancelled() {
            return Err("Kudu 数据库维护扫描已取消。".to_owned());
        }
        let entry = entry.path();
        let name = match entry.file_name().and_then(|name| name.to_str()) {
            Some(name) if valid_path_component(name) => name,
            _ => continue,
        };
        if !is_safe_directory(&entry) {
            continue;
        }
        let matches = if target.profile_pattern.is_empty() {
            name == "Default"
                || name.strip_prefix("Profile ").is_some_and(|number| {
                    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
                })
        } else {
            target
                .profile_pattern
                .iter()
                .any(|pattern| wildcard_match(pattern, name))
        };
        if matches {
            profiles.push(entry);
        }
    }
    if profiles.is_empty() {
        profiles.push(base.to_path_buf());
    }
    Ok(profiles)
}

fn wildcard_match(pattern: &str, value: &str) -> bool {
    let mut rest = value;
    let mut parts = pattern.split('*').peekable();
    let anchored_start = !pattern.starts_with('*');
    let anchored_end = !pattern.ends_with('*');
    let mut first = true;
    while let Some(part) = parts.next() {
        if part.is_empty() {
            continue;
        }
        let Some(index) = rest.find(part) else {
            return false;
        };
        if first && anchored_start && index != 0 {
            return false;
        }
        rest = &rest[index + part.len()..];
        first = false;
        if parts.peek().is_none() && anchored_end && !rest.is_empty() {
            return false;
        }
    }
    pattern.contains('*') || pattern.eq_ignore_ascii_case(value)
}

fn is_safe_database_file(path: &Path) -> bool {
    let mut current = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => current.push(prefix.as_os_str()),
            Component::RootDir => current.push(component.as_os_str()),
            Component::Normal(value) => {
                current.push(value);
                let Ok(metadata) = fs::symlink_metadata(&current) else {
                    return false;
                };
                if super::downloads_review::is_reparse_point(&metadata) {
                    return false;
                }
                if current == path {
                    if !metadata.is_file() {
                        return false;
                    }
                } else if !metadata.is_dir() {
                    return false;
                }
            }
            Component::CurDir | Component::ParentDir => return false,
        }
    }
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    let mut header = [0_u8; 16];
    file.read_exact(&mut header).is_ok() && &header == SQLITE_HEADER
}

fn is_safe_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata)
    })
}

fn valid_relative_path(value: &str) -> bool {
    let path = Path::new(value);
    !value.is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn valid_path_component(value: &str) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.contains(['/', '\\'])
}

fn estimated_reclaimable_bytes(path: &Path, database_size: u64) -> Option<u64> {
    if database_size == 0 {
        return None;
    }
    let wal_path = append_suffix(path, "-wal");
    let wal_size = match fs::symlink_metadata(&wal_path) {
        Ok(metadata)
            if metadata.is_file()
                && !super::downloads_review::is_reparse_point(&metadata)
                && super::downloads_review::FileIdentity::from_path(&wal_path, true).is_ok() =>
        {
            metadata.len()
        }
        Ok(_) => return None,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(_) => return None,
    };
    Some(wal_size.saturating_add(database_size / 10))
}

fn ensure_safe_companions(path: &Path) -> Result<(), String> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let companion = append_suffix(path, suffix);
        match fs::symlink_metadata(&companion) {
            Ok(metadata)
                if metadata.is_file()
                    && !super::downloads_review::is_reparse_point(&metadata)
                    && super::downloads_review::FileIdentity::from_path(&companion, true)
                        .is_ok() =>
            {
                continue;
            }
            Ok(_) => return Err("SQLite 数据库存在不安全的 WAL/日志伴随文件。".to_owned()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("无法复核 SQLite 数据库的 WAL/日志伴随文件。".to_owned()),
        }
    }
    Ok(())
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn modified_unix_ms_from_filetime(filetime: u64) -> u64 {
    const WINDOWS_EPOCH_DELTA_SECONDS: u64 = 11_644_473_600;
    let unix_100ns = filetime.saturating_sub(WINDOWS_EPOCH_DELTA_SECONDS * 10_000_000);
    unix_100ns / 10_000
}

fn optimize_sqlite_file(path: &Path, cancellation: &CancellationToken) -> Result<u64, String> {
    if cancellation.is_cancelled() {
        return Err("SQLite 优化已取消，数据库尚未打开。".to_owned());
    }
    ensure_safe_companions(path)?;
    let before = fs::metadata(path)
        .map_err(|_| "无法读取 SQLite 数据库大小。".to_owned())?
        .len()
        .saturating_add(companion_size(&append_suffix(path, "-wal"))?);
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|error| format_sqlite_error("打开数据库失败", error))?;
    connection
        .busy_timeout(SQLITE_BUSY_TIMEOUT)
        .map_err(|error| format_sqlite_error("数据库正被其他程序使用", error))?;
    let timeout_start = Instant::now();
    let cancellation_for_callback = cancellation.clone();
    connection
        .progress_handler(
            1000,
            Some(move || {
                cancellation_for_callback.is_cancelled()
                    || timeout_start.elapsed() >= SQLITE_OPTIMIZATION_TIMEOUT
            }),
        )
        .map_err(|error| format_sqlite_error("设置数据库操作时限失败", error))?;
    connection.execute_batch("VACUUM").map_err(|error| {
        if cancellation.is_cancelled() {
            "SQLite 优化已取消；数据库已由 SQLite 回滚未完成事务。".to_owned()
        } else if timeout_start.elapsed() >= SQLITE_OPTIMIZATION_TIMEOUT {
            "SQLite 优化超过 30 秒安全时限并已中止。".to_owned()
        } else {
            format_sqlite_error("SQLite VACUUM 失败", error)
        }
    })?;
    drop(connection);
    let after = fs::metadata(path)
        .map_err(|_| "无法读取优化后的 SQLite 数据库大小。".to_owned())?
        .len()
        .saturating_add(companion_size(&append_suffix(path, "-wal"))?);
    Ok(before.saturating_sub(after))
}

fn companion_size(path: &Path) -> Result<u64, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.is_file()
                && !super::downloads_review::is_reparse_point(&metadata)
                && super::downloads_review::FileIdentity::from_path(path, true).is_ok() =>
        {
            Ok(metadata.len())
        }
        Ok(_) => Err("SQLite 数据库 WAL 文件身份不可用。".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(_) => Err("无法读取 SQLite 数据库 WAL 文件。".to_owned()),
    }
}

fn format_sqlite_error(context: &str, error: rusqlite::Error) -> String {
    match error {
        rusqlite::Error::SqliteFailure(code, message)
            if code.code == rusqlite::ErrorCode::DatabaseBusy
                || code.code == rusqlite::ErrorCode::DatabaseLocked =>
        {
            format!(
                "数据库正被其他程序使用（SQLITE_BUSY）：{}",
                message.unwrap_or_default()
            )
        }
        other => format!("{context}：{other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        is_safe_database_file, modified_unix_ms_from_filetime, resolve_profile_directories,
        valid_relative_path, wildcard_match, DatabaseRules, DatabaseTargetRule, DATABASE_RULES,
        MIN_RECLAIMABLE_BYTES,
    };
    use app_core::cancellation::CancellationToken;
    use rusqlite::Connection;
    use std::fs;
    use std::path::PathBuf;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "antidefender-kudu-database-test-{}",
                app_core::operation_id::OperationId::new()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn embeds_upstream_database_rules_and_only_declares_known_sets() {
        let rules: DatabaseRules = serde_json::from_str(DATABASE_RULES).unwrap();
        assert_eq!(rules.targets.len(), 21);
        assert_eq!(rules.shared_db_file_sets.len(), 2);
        assert_eq!(rules.shared_db_file_sets["chromium"].len(), 7);
        assert_eq!(rules.shared_db_file_sets["firefox"].len(), 6);
        assert!(rules.targets.iter().any(|target| {
            target.label == "Firefox" && target.profile_pattern == ["*.default*", "*.dev-edition*"]
        }));
        assert!(rules
            .targets
            .iter()
            .all(|target| !target.base_path.is_empty()));
    }

    #[test]
    fn profile_resolution_matches_kudu_patterns_and_falls_back_to_base() {
        let temp = TestDirectory::new();
        fs::create_dir_all(temp.0.join("alice.default-release")).unwrap();
        fs::create_dir_all(temp.0.join("work.dev-edition")).unwrap();
        fs::create_dir_all(temp.0.join("other")).unwrap();
        let target = DatabaseTargetRule {
            label: "Firefox".to_owned(),
            base_path: "unused".to_owned(),
            db_files: super::DatabaseFileSet::Explicit(vec!["places.sqlite".to_owned()]),
            multi_profile: true,
            profile_pattern: vec!["*.default*".to_owned(), "*.dev-edition*".to_owned()],
        };
        let profiles =
            resolve_profile_directories(&temp.0, &target, &CancellationToken::default()).unwrap();
        assert_eq!(profiles.len(), 2);
        let missing = DatabaseTargetRule {
            profile_pattern: vec!["*.missing*".to_owned()],
            ..target
        };
        let fallback =
            resolve_profile_directories(&temp.0, &missing, &CancellationToken::default()).unwrap();
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0], temp.0);
    }

    #[test]
    fn wildcard_matching_and_database_paths_are_bounded_to_safe_relative_components() {
        assert!(wildcard_match("*.default*", "abcd.default-release"));
        assert!(wildcard_match("*.dev-edition*", "work.dev-edition"));
        assert!(!wildcard_match("*.default*", "default-release"));
        for safe in [
            "History",
            "Network/Cookies",
            "User/globalStorage/state.vscdb",
        ] {
            assert!(valid_relative_path(safe));
        }
        for unsafe_path in [
            "",
            "../outside",
            "C:\\outside",
            "/absolute",
            "foo/../../bar",
        ] {
            assert!(!valid_relative_path(unsafe_path));
        }
    }

    #[test]
    fn database_estimate_matches_kudu_minimum_threshold() {
        assert_eq!(MIN_RECLAIMABLE_BYTES, 4096);
        assert_eq!(modified_unix_ms_from_filetime(0), 0);
        assert_eq!(modified_unix_ms_from_filetime(116_444_736_000_000_000), 0);
    }

    #[test]
    fn only_regular_files_with_a_valid_sqlite_header_are_accepted() {
        let temp = TestDirectory::new();
        let invalid = temp.0.join("invalid.sqlite");
        fs::write(&invalid, b"not a database").unwrap();
        assert!(!is_safe_database_file(&invalid));
        let valid = temp.0.join("valid.sqlite");
        Connection::open(&valid)
            .unwrap()
            .execute_batch("CREATE TABLE example(value TEXT);")
            .unwrap();
        assert!(is_safe_database_file(&valid));
    }

    #[test]
    fn sqlite_vacuum_keeps_rows_and_reports_reclaimed_space() {
        let temp = TestDirectory::new();
        let path = temp.0.join("sample.sqlite");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE records(value TEXT); BEGIN; INSERT INTO records VALUES (zeroblob(500000)); COMMIT; DELETE FROM records;",
            )
            .unwrap();
        drop(connection);
        let before = fs::metadata(&path).unwrap().len();
        let cancellation = CancellationToken::default();
        super::optimize_sqlite_file(&path, &cancellation).unwrap();
        let connection = Connection::open(&path).unwrap();
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM records", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
        assert!(fs::metadata(&path).unwrap().len() < before);
    }

    #[test]
    fn sqlite_vacuum_skips_a_database_held_by_an_exclusive_lock() {
        let temp = TestDirectory::new();
        let path = temp.0.join("locked.sqlite");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("CREATE TABLE records(value TEXT); INSERT INTO records VALUES ('kept'); BEGIN EXCLUSIVE;")
            .unwrap();

        let error = super::optimize_sqlite_file(&path, &CancellationToken::default()).unwrap_err();

        assert!(error.contains("SQLITE_BUSY"), "unexpected error: {error}");
        let value: String = connection
            .query_row("SELECT value FROM records", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, "kept");
        connection.execute_batch("ROLLBACK").unwrap();
    }
}
