use app_core::cancellation::CancellationToken;
use app_core::kudu_system_cleaner::{
    validate_system_clean_request, validate_system_clean_scan, KuduAppSpaceInstalledProgram,
    KuduSystemCleanExecutionResult, KuduSystemCleanItem, KuduSystemCleanProgress,
    KuduSystemCleanRetryResult, KuduSystemCleanScanResult, KuduSystemCleanTargetResult,
    KuduSystemCleanerProvider, KuduSystemManagedCleanupAction, KuduSystemManagedCleanupIdentity,
    KuduSystemManagedCleanupTarget, KUDU_SYSTEM_CLEANER_MAX_ITEMS,
};
use app_core::operation_id::OperationId;
use serde::Deserialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_SCAN_DEPTH: usize = 50;
const MAX_SCAN_ENTRIES: usize = 250_000;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(120);
const SCAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(500);
const MAX_RECURSIVE_APP_RULE_DIRECTORIES: usize = 100_000;

const SYSTEM_RULES: &str = include_str!("../../../resources/kudu-system-win32.json");
const GPU_CACHE_RULES: &str = include_str!("../../../resources/kudu-gpu-cache-win32.json");
const GAMING_CACHE_RULES: &str = include_str!("../../../resources/kudu-gaming-win32.json");
const STEAM_RULES: &str = include_str!("../../../resources/kudu-steam-win32.json");
const APP_CLEANER_RULES: &str = include_str!("../../../resources/kudu-app-cleaner-win32.json");
const BROWSER_CACHE_RULES: &str = include_str!("../../../resources/kudu-browsers-win32.json");
const MISC_RULES: &str = include_str!("../../../resources/kudu-misc-win32.json");
const MAX_STEAM_METADATA_BYTES: u64 = 1024 * 1024;
const MAX_STEAM_METADATA_TOTAL_BYTES: usize = 64 * 1024 * 1024;
const MAX_STEAM_LIBRARIES: usize = 256;
const MAX_STEAM_MANIFESTS: usize = 4096;
const MAX_BROWSER_PROFILES_PER_ROOT: usize = 4096;
const MAX_BROWSER_CACHE_TARGETS: usize = 100_000;
const MAX_CACHED_CLEANUP_RETRIES: usize = 100;
const CLEANUP_RETRY_LIFETIME: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SystemRules {
    clean_targets: Vec<SystemTarget>,
    #[serde(default)]
    single_file_targets: Vec<SingleFileTarget>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GpuCacheRules {
    apps: Vec<GpuCacheApp>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GpuCacheApp {
    name: String,
    paths: Vec<String>,
    cache_reset: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GamingCacheRules {
    apps: Vec<GamingCacheApp>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GamingCacheApp {
    id: String,
    name: String,
    paths: Vec<String>,
    #[serde(default)]
    cache_reset: bool,
    #[serde(default)]
    min_age_days: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppCleanerRules {
    apps: Vec<AppCleanerRule>,
    #[serde(default)]
    unsupported_targets: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserCacheRules {
    chromium_cache_dirs: BrowserCacheDirectories,
    chromium: Vec<ChromiumBrowserRule>,
    firefox: FirefoxBrowserRule,
    #[serde(default)]
    firefox_forks: Vec<FirefoxBrowserRule>,
}

#[derive(Clone, Debug, Deserialize)]
struct BrowserCacheDirectories {
    profile: Vec<BrowserCacheDirectory>,
    #[serde(default)]
    shared: Vec<BrowserCacheDirectory>,
}

#[derive(Clone, Debug, Deserialize)]
struct BrowserCacheDirectory {
    dir: String,
    label: String,
}

#[derive(Clone, Debug, Deserialize)]
struct ChromiumBrowserRule {
    key: String,
    base: String,
}

#[derive(Clone, Debug, Deserialize)]
struct FirefoxBrowserRule {
    #[serde(default)]
    key: Option<String>,
    base: String,
    cache: String,
}

#[derive(Clone, Debug)]
struct BrowserCacheTarget {
    subcategory: String,
    path: PathBuf,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppCleanerRule {
    id: String,
    name: String,
    paths: Vec<String>,
    #[serde(default)]
    child_subdir: Option<String>,
    #[serde(default)]
    min_age_days: Option<u64>,
    #[serde(default)]
    cache_reset: bool,
    #[serde(default)]
    recursive_match: Option<RecursiveAppMatch>,
    #[serde(default)]
    file_match: Option<AppFileMatch>,
    #[serde(default)]
    cleanup_action: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppFileMatch {
    names: Vec<String>,
    #[serde(default)]
    child_dir_suffix: Option<String>,
    min_age_days: u64,
    #[serde(default)]
    skip_if_child_exists: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecursiveAppMatch {
    anchor: String,
    targets: Vec<String>,
    #[serde(default)]
    excluded_ancestors: Vec<String>,
    #[serde(default)]
    max_depth: Option<usize>,
    #[serde(default)]
    anchor_paths: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SteamRules {
    libraries: Vec<String>,
    redist_patterns: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SystemTarget {
    path: String,
    subcategory: String,
    #[serde(default)]
    needs_admin: bool,
    #[serde(default)]
    child_subdir: Option<String>,
    #[serde(default)]
    cleanup_action: Option<String>,
    #[serde(default)]
    cache_reset: bool,
    #[serde(default)]
    direct_file_extension: Option<String>,
    #[serde(default)]
    bypass_recency_cutoff: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SingleFileTarget {
    path: String,
    subcategory: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MiscRules {
    #[serde(default)]
    protected_event_logs: Vec<String>,
}

#[derive(Clone, Debug)]
struct Candidate {
    path: PathBuf,
    size_bytes: u64,
    modified_unix_ms: u64,
}

struct ScanContext<'a> {
    cancellation: Option<&'a CancellationToken>,
    exclusions: &'a [String],
    cutoff: SystemTime,
    started: Option<Instant>,
    last_progress: Option<Instant>,
    visited: usize,
    total_found: usize,
    total_size: u64,
    completed_targets: usize,
    total_targets: usize,
    current_path: PathBuf,
    progress: Option<&'a dyn Fn(KuduSystemCleanProgress)>,
    cancelled: bool,
    exceeded_limit: bool,
}

impl Default for ScanContext<'_> {
    fn default() -> Self {
        Self {
            cancellation: None,
            exclusions: &[],
            cutoff: UNIX_EPOCH,
            started: None,
            last_progress: None,
            visited: 0,
            total_found: 0,
            total_size: 0,
            completed_targets: 0,
            total_targets: 0,
            current_path: PathBuf::new(),
            progress: None,
            cancelled: false,
            exceeded_limit: false,
        }
    }
}

impl ScanContext<'_> {
    fn checkpoint(&mut self, path: &Path) -> bool {
        self.current_path = path.to_path_buf();
        if self
            .cancellation
            .is_some_and(CancellationToken::is_cancelled)
        {
            self.cancelled = true;
            return false;
        }
        if self.visited >= MAX_SCAN_ENTRIES
            || self
                .started
                .is_some_and(|started| started.elapsed() >= MAX_SCAN_DURATION)
        {
            self.exceeded_limit = true;
            return false;
        }
        self.visited = self.visited.saturating_add(1);
        let now = Instant::now();
        if self.last_progress.map_or(true, |last| {
            now.duration_since(last) >= SCAN_PROGRESS_INTERVAL
        }) {
            self.last_progress = Some(now);
            if let Some(progress) = self.progress {
                progress(KuduSystemCleanProgress {
                    current_path: path.to_string_lossy().into_owned(),
                    completed_targets: self.completed_targets,
                    total_targets: self.total_targets,
                    items_found: self.total_found,
                    bytes_found: self.total_size,
                });
            }
        }
        true
    }
}

#[derive(Default)]
pub struct WindowsKuduSystemCleaner {
    scan: Mutex<Option<KuduSystemCleanSession>>,
    retry_runs: Mutex<HashMap<String, CleanupRetryRun>>,
}

#[derive(Clone)]
struct KuduSystemCleanSession {
    result: KuduSystemCleanScanResult,
    identities: HashMap<String, super::downloads_review::FileIdentity>,
}

#[derive(Clone)]
struct CleanupRetryRun {
    scan_id: String,
    ids: Vec<String>,
    expires_at: Instant,
}

impl KuduSystemCleanerProvider for WindowsKuduSystemCleaner {
    fn scan(
        &self,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduSystemCleanProgress),
    ) -> Result<KuduSystemCleanScanResult, String> {
        let started = Instant::now();
        let rules: SystemRules = serde_json::from_str(SYSTEM_RULES)
            .map_err(|error| format!("解析 Kudu 系统清理规则失败：{error}"))?;
        let gpu_cache_rules: GpuCacheRules = serde_json::from_str(GPU_CACHE_RULES)
            .map_err(|error| format!("解析 Kudu GPU 缓存规则失败：{error}"))?;
        let gaming_cache_rules: GamingCacheRules = serde_json::from_str(GAMING_CACHE_RULES)
            .map_err(|error| format!("解析 Kudu 游戏启动器缓存规则失败：{error}"))?;
        let steam_rules: SteamRules = serde_json::from_str(STEAM_RULES)
            .map_err(|error| format!("解析 Kudu Steam 规则失败：{error}"))?;
        let app_cleaner_rules: AppCleanerRules = serde_json::from_str(APP_CLEANER_RULES)
            .map_err(|error| format!("解析 Kudu 应用清理规则失败：{error}"))?;
        let browser_cache_rules: BrowserCacheRules = serde_json::from_str(BROWSER_CACHE_RULES)
            .map_err(|error| format!("解析 Kudu 浏览器缓存规则失败：{error}"))?;
        let misc: MiscRules = serde_json::from_str(MISC_RULES)
            .map_err(|error| format!("解析 Kudu 清理保护规则失败：{error}"))?;
        let exclusions = super::downloads_review::load_kudu_exclusions()?;
        let steam_libraries = steam_library_paths(&steam_rules, &exclusions);
        let browser_cache_targets =
            resolve_browser_cache_targets(&browser_cache_rules, cancellation, &exclusions)?;
        let skip_recent_minutes = super::downloads_review::load_kudu_skip_recent_minutes()?;
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(skip_recent_minutes.saturating_mul(60)))
            .unwrap_or(UNIX_EPOCH);
        let elevated = super::win11_debloat_start_menu::is_elevated();
        let target_count = rules.clean_targets.len()
            + rules.single_file_targets.len()
            + gpu_cache_rules.apps.len()
            + gaming_cache_rules
                .apps
                .iter()
                .filter(|target| target.id != "steam-shader-cache")
                .count()
            + app_cleaner_rules.apps.len()
            + browser_cache_targets.len()
            + steam_libraries.len().saturating_mul(2);
        let mut context = ScanContext {
            cancellation: Some(cancellation),
            exclusions: &exclusions,
            cutoff,
            started: Some(started),
            last_progress: Some(started),
            total_targets: target_count,
            progress: Some(progress),
            ..ScanContext::default()
        };
        let inventory = super::scan_software_uninstall_inventory().ok();
        let app_space_inventory = inventory
            .as_ref()
            .map(|audit| {
                audit
                    .entries
                    .iter()
                    .filter(|entry| {
                        !entry.system_component && !entry.uninstall_command.trim().is_empty()
                    })
                    .map(|entry| KuduAppSpaceInstalledProgram {
                        name: entry.name.clone(),
                        publisher: entry.publisher.clone(),
                        estimated_size_bytes: entry.estimated_size_bytes,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let app_space_inventory_scan_error_count =
            inventory.as_ref().map_or(0, |audit| audit.scan_error_count);
        let app_space_inventory_omitted_count =
            inventory.as_ref().map_or(0, |audit| audit.omitted_count);
        let mut result = KuduSystemCleanScanResult {
            scan_id: OperationId::new().to_string(),
            app_space_inventory,
            app_space_inventory_available: inventory.is_some(),
            app_space_inventory_scan_error_count,
            app_space_inventory_omitted_count,
            native_managed_actions_allowed: exclusions.is_empty(),
            ..KuduSystemCleanScanResult::default()
        };
        result
            .unsupported_targets
            .extend(app_cleaner_rules.unsupported_targets.iter().cloned());
        for target in &rules.clean_targets {
            if cancellation.is_cancelled() {
                return Err("Kudu 系统清理扫描已取消。".to_owned());
            }
            if target.needs_admin && !elevated {
                result
                    .skipped_for_elevation
                    .push(target.subcategory.clone());
                context.completed_targets += 1;
                continue;
            }
            if target.cleanup_action.is_some() {
                let action = match target.cleanup_action.as_deref() {
                    Some("delivery-optimization") => {
                        Some(KuduSystemManagedCleanupAction::DeliveryOptimization)
                    }
                    Some("windows-components") => {
                        Some(KuduSystemManagedCleanupAction::WindowsComponents)
                    }
                    _ => None,
                };
                if let Some(action) = action {
                    result.managed_actions.push(KuduSystemManagedCleanupTarget {
                        action,
                        subcategory: target.subcategory.clone(),
                        identity: KuduSystemManagedCleanupIdentity::None,
                    });
                } else {
                    result.unsupported_targets.push(target.subcategory.clone());
                }
                context.completed_targets += 1;
                continue;
            }
            let path = match resolve_system_path(&target.path) {
                Ok(path) => path,
                Err(_) => {
                    result.unsupported_targets.push(target.subcategory.clone());
                    context.completed_targets += 1;
                    continue;
                }
            };
            let paths = if let Some(child_subdir) = target.child_subdir.as_deref() {
                resolve_child_subdirs(&path, child_subdir).unwrap_or_default()
            } else {
                vec![path]
            };
            let mut target_result = KuduSystemCleanTargetResult {
                subcategory: target.subcategory.clone(),
                optional_cache_reset: target.cache_reset,
                ..KuduSystemCleanTargetResult::default()
            };
            let bypass_recency_cutoff =
                target.direct_file_extension.is_some() && target.bypass_recency_cutoff;
            for root in paths {
                let candidates = if let Some(extension) = target.direct_file_extension.as_deref() {
                    if target.child_subdir.is_some() || !valid_direct_file_extension(extension) {
                        result.unsupported_targets.push(target.subcategory.clone());
                        Vec::new()
                    } else {
                        collect_direct_extension_files(
                            &root,
                            extension,
                            bypass_recency_cutoff,
                            &mut context,
                        )?
                    }
                } else {
                    collect_root(&root, &misc.protected_event_logs, &mut context)?
                };
                for candidate in candidates {
                    if context.total_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
                        return Err("Kudu 系统清理扫描结果超过 100,000 项安全上限。".to_owned());
                    }
                    target_result.total_size_bytes = target_result
                        .total_size_bytes
                        .saturating_add(candidate.size_bytes);
                    context.total_found = context.total_found.saturating_add(1);
                    context.total_size = context.total_size.saturating_add(candidate.size_bytes);
                    target_result.items.push(KuduSystemCleanItem {
                        id: OperationId::new().to_string(),
                        subcategory: target.subcategory.clone(),
                        path: candidate.path.to_string_lossy().into_owned(),
                        size_bytes: candidate.size_bytes,
                        modified_unix_ms: candidate.modified_unix_ms,
                        recency_cutoff_unix_ms: if bypass_recency_cutoff {
                            u64::MAX
                        } else {
                            system_time_unix_ms(&context.cutoff)
                        },
                        bypass_recency_cutoff,
                        selected: !target.cache_reset && !bypass_recency_cutoff,
                    });
                }
            }
            if !target_result.items.is_empty() {
                result.targets.push(target_result);
            }
            context.completed_targets += 1;
        }
        for target in &gpu_cache_rules.apps {
            if cancellation.is_cancelled() {
                return Err("Kudu GPU 缓存扫描已取消。".to_owned());
            }
            if !target.cache_reset {
                result.unsupported_targets.push(target.name.clone());
                context.completed_targets += 1;
                continue;
            }
            let mut target_result = KuduSystemCleanTargetResult {
                subcategory: target.name.clone(),
                optional_cache_reset: true,
                ..KuduSystemCleanTargetResult::default()
            };
            for target_path in &target.paths {
                let root = match resolve_system_path(target_path) {
                    Ok(path) => path,
                    Err(_) => {
                        result.unsupported_targets.push(target.name.clone());
                        continue;
                    }
                };
                let candidates = collect_root(&root, &misc.protected_event_logs, &mut context)?;
                for candidate in candidates {
                    if context.total_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
                        return Err("Kudu GPU 缓存扫描结果超过 100,000 项安全上限。".to_owned());
                    }
                    target_result.total_size_bytes = target_result
                        .total_size_bytes
                        .saturating_add(candidate.size_bytes);
                    context.total_found = context.total_found.saturating_add(1);
                    context.total_size = context.total_size.saturating_add(candidate.size_bytes);
                    target_result.items.push(KuduSystemCleanItem {
                        id: OperationId::new().to_string(),
                        subcategory: target.name.clone(),
                        path: candidate.path.to_string_lossy().into_owned(),
                        size_bytes: candidate.size_bytes,
                        modified_unix_ms: candidate.modified_unix_ms,
                        recency_cutoff_unix_ms: system_time_unix_ms(&context.cutoff),
                        bypass_recency_cutoff: false,
                        selected: false,
                    });
                }
            }
            if !target_result.items.is_empty() {
                result.targets.push(target_result);
            }
            context.completed_targets += 1;
        }
        for target in &gaming_cache_rules.apps {
            if target.id == "steam-shader-cache" {
                continue;
            }
            if cancellation.is_cancelled() {
                return Err("Kudu 游戏启动器缓存扫描已取消。".to_owned());
            }
            let display_name = format!("游戏启动器：{}", target.name);
            let original_cutoff = context.cutoff;
            if let Some(min_age_days) = target.min_age_days {
                let rule_cutoff = SystemTime::now()
                    .checked_sub(Duration::from_secs(min_age_days.saturating_mul(86_400)))
                    .unwrap_or(UNIX_EPOCH);
                context.cutoff = original_cutoff.min(rule_cutoff);
            }
            let mut target_result = KuduSystemCleanTargetResult {
                subcategory: display_name.clone(),
                optional_cache_reset: target.cache_reset,
                ..KuduSystemCleanTargetResult::default()
            };
            for target_path in &target.paths {
                let root = match resolve_system_path(target_path) {
                    Ok(path) => path,
                    Err(_) => {
                        result.unsupported_targets.push(display_name.clone());
                        continue;
                    }
                };
                let candidates = collect_root(&root, &misc.protected_event_logs, &mut context)?;
                for candidate in candidates {
                    if context.total_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
                        return Err(
                            "Kudu 游戏启动器缓存扫描结果超过 100,000 项安全上限。".to_owned()
                        );
                    }
                    target_result.total_size_bytes = target_result
                        .total_size_bytes
                        .saturating_add(candidate.size_bytes);
                    context.total_found = context.total_found.saturating_add(1);
                    context.total_size = context.total_size.saturating_add(candidate.size_bytes);
                    target_result.items.push(KuduSystemCleanItem {
                        id: OperationId::new().to_string(),
                        subcategory: display_name.clone(),
                        path: candidate.path.to_string_lossy().into_owned(),
                        size_bytes: candidate.size_bytes,
                        modified_unix_ms: candidate.modified_unix_ms,
                        recency_cutoff_unix_ms: system_time_unix_ms(&context.cutoff),
                        bypass_recency_cutoff: false,
                        selected: !target.cache_reset,
                    });
                }
            }
            context.cutoff = original_cutoff;
            if !target_result.items.is_empty() {
                result.targets.push(target_result);
            }
            context.completed_targets += 1;
        }
        for library in &steam_libraries {
            if cancellation.is_cancelled() {
                return Err("Kudu Steam 缓存扫描已取消。".to_owned());
            }
            let steamapps = library.join("steamapps");
            let app_names = steam_app_names(&steamapps, &exclusions, cancellation, &mut context)?;
            let shader_cache_root = steamapps.join("shadercache");
            if !super::downloads_review::is_excluded_path(&shader_cache_root, &exclusions)
                && safe_steam_directory(&shader_cache_root)
            {
                if let Ok(entries) = std::fs::read_dir(&shader_cache_root) {
                    for entry in entries.flatten() {
                        steam_scan_checkpoint(&entry.path(), cancellation, &mut context)?;
                        if cancellation.is_cancelled() {
                            return Err("Kudu Steam 着色器缓存扫描已取消。".to_owned());
                        }
                        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                            continue;
                        }
                        let app_id = entry.file_name().to_string_lossy().into_owned();
                        if app_id.is_empty() || !app_id.bytes().all(|byte| byte.is_ascii_digit()) {
                            continue;
                        }
                        let cache_path = entry.path();
                        let candidates =
                            collect_root(&cache_path, &misc.protected_event_logs, &mut context)?;
                        let name = app_names
                            .get(&app_id)
                            .cloned()
                            .unwrap_or_else(|| format!("Unknown ({app_id})"));
                        if let Some(target) = target_from_candidates(
                            format!("{name} — Steam Shader Cache"),
                            true,
                            candidates,
                            &mut context,
                        )? {
                            result.targets.push(target);
                        }
                    }
                }
            }
            context.completed_targets += 1;

            let common = steamapps.join("common");
            if !super::downloads_review::is_excluded_path(&common, &exclusions)
                && safe_steam_directory(&common)
            {
                if let Ok(games) = std::fs::read_dir(&common) {
                    for game in games.flatten() {
                        steam_scan_checkpoint(&game.path(), cancellation, &mut context)?;
                        if cancellation.is_cancelled() {
                            return Err("Kudu Steam 运行库扫描已取消。".to_owned());
                        }
                        if !game.file_type().is_ok_and(|kind| kind.is_dir()) {
                            continue;
                        }
                        let game_dir = game.path();
                        if super::downloads_review::is_excluded_path(&game_dir, &exclusions) {
                            continue;
                        }
                        let game_name = sanitize_steam_label(&game.file_name().to_string_lossy());
                        if game_name.is_empty() {
                            continue;
                        }
                        let mut paths = Vec::new();
                        let mut seen_paths = HashSet::new();
                        for pattern in &steam_rules.redist_patterns {
                            if !safe_steam_redist_pattern(pattern) {
                                continue;
                            }
                            let relative = PathBuf::from(pattern.replace('/', "\\"));
                            let candidate = game_dir.join(&relative);
                            if seen_paths.insert(candidate.to_string_lossy().to_lowercase()) {
                                paths.push(candidate);
                            }
                        }
                        if let Ok(subdirs) = std::fs::read_dir(&game_dir) {
                            for subdir in subdirs.flatten() {
                                steam_scan_checkpoint(&subdir.path(), cancellation, &mut context)?;
                                if !subdir.file_type().is_ok_and(|kind| kind.is_dir()) {
                                    continue;
                                }
                                for pattern in &steam_rules.redist_patterns {
                                    if !safe_steam_redist_pattern(pattern) {
                                        continue;
                                    }
                                    let relative = PathBuf::from(pattern.replace('/', "\\"));
                                    let candidate = subdir.path().join(relative);
                                    if seen_paths.insert(candidate.to_string_lossy().to_lowercase())
                                    {
                                        paths.push(candidate);
                                    }
                                }
                            }
                        }
                        let mut candidates = Vec::new();
                        for path in paths {
                            candidates.extend(collect_root(
                                &path,
                                &misc.protected_event_logs,
                                &mut context,
                            )?);
                        }
                        if let Some(target) = target_from_candidates(
                            format!("{game_name} — Steam Redistributables"),
                            false,
                            candidates,
                            &mut context,
                        )? {
                            result.targets.push(target);
                        }
                    }
                }
            }
            context.completed_targets += 1;
        }
        let mut scanned_app_paths: HashSet<String> = result
            .targets
            .iter()
            .flat_map(|target| &target.items)
            .map(|item| item.path.to_lowercase())
            .collect();
        for browser_target in &browser_cache_targets {
            if cancellation.is_cancelled() {
                return Err("Kudu 浏览器缓存扫描已取消。".to_owned());
            }
            let candidates = collect_root(
                &browser_target.path,
                &misc.protected_event_logs,
                &mut context,
            )?;
            let mut target_result = KuduSystemCleanTargetResult {
                subcategory: browser_target.subcategory.clone(),
                optional_cache_reset: false,
                ..KuduSystemCleanTargetResult::default()
            };
            for candidate in candidates {
                let candidate_path = candidate.path.to_string_lossy().into_owned();
                if !scanned_app_paths.insert(candidate_path.to_lowercase()) {
                    continue;
                }
                if context.total_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
                    return Err("Kudu 浏览器缓存扫描结果超过 100,000 项安全上限。".to_owned());
                }
                target_result.total_size_bytes = target_result
                    .total_size_bytes
                    .saturating_add(candidate.size_bytes);
                context.total_found = context.total_found.saturating_add(1);
                context.total_size = context.total_size.saturating_add(candidate.size_bytes);
                target_result.items.push(KuduSystemCleanItem {
                    id: OperationId::new().to_string(),
                    subcategory: target_result.subcategory.clone(),
                    path: candidate_path,
                    size_bytes: candidate.size_bytes,
                    modified_unix_ms: candidate.modified_unix_ms,
                    recency_cutoff_unix_ms: system_time_unix_ms(&context.cutoff),
                    bypass_recency_cutoff: false,
                    selected: true,
                });
            }
            if !target_result.items.is_empty() {
                result.targets.push(target_result);
            }
            context.completed_targets += 1;
        }
        for app in &app_cleaner_rules.apps {
            if cancellation.is_cancelled() {
                return Err("Kudu 应用缓存扫描已取消。".to_owned());
            }
            if app.cleanup_action.is_some() {
                context.completed_targets += 1;
                continue;
            }
            let original_cutoff = context.cutoff;
            if let Some(min_age_days) = app.min_age_days {
                let rule_cutoff = SystemTime::now()
                    .checked_sub(Duration::from_secs(min_age_days.saturating_mul(86_400)))
                    .unwrap_or(UNIX_EPOCH);
                context.cutoff = original_cutoff.min(rule_cutoff);
            }
            let mut target_result = KuduSystemCleanTargetResult {
                subcategory: format!("应用缓存：{}", app.name),
                optional_cache_reset: app.cache_reset,
                ..KuduSystemCleanTargetResult::default()
            };
            let mut unsupported = false;
            if let Some(file_match) = app.file_match.as_ref() {
                let file_cutoff = SystemTime::now()
                    .checked_sub(Duration::from_secs(
                        file_match.min_age_days.saturating_mul(86_400),
                    ))
                    .unwrap_or(UNIX_EPOCH);
                context.cutoff = context.cutoff.min(file_cutoff);
            }
            for target_path in &app.paths {
                let root = match resolve_system_path(target_path) {
                    Ok(path) => path,
                    Err(_) => {
                        unsupported = true;
                        continue;
                    }
                };
                if super::downloads_review::is_excluded_path(&root, &exclusions) {
                    continue;
                }
                if let Some(file_match) = app.file_match.as_ref() {
                    let candidates = scan_app_matching_files(
                        &root,
                        file_match,
                        &exclusions,
                        cancellation,
                        &mut context,
                    )?;
                    for candidate in candidates {
                        let candidate_path = candidate.path.to_string_lossy().into_owned();
                        if !scanned_app_paths.insert(candidate_path.to_lowercase()) {
                            continue;
                        }
                        if context.total_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
                            return Err(
                                "Kudu 应用文件缓存扫描结果超过 100,000 项安全上限。".to_owned()
                            );
                        }
                        target_result.total_size_bytes = target_result
                            .total_size_bytes
                            .saturating_add(candidate.size_bytes);
                        context.total_found = context.total_found.saturating_add(1);
                        context.total_size =
                            context.total_size.saturating_add(candidate.size_bytes);
                        target_result.items.push(KuduSystemCleanItem {
                            id: OperationId::new().to_string(),
                            subcategory: target_result.subcategory.clone(),
                            path: candidate_path,
                            size_bytes: candidate.size_bytes,
                            modified_unix_ms: candidate.modified_unix_ms,
                            recency_cutoff_unix_ms: system_time_unix_ms(&context.cutoff),
                            bypass_recency_cutoff: false,
                            selected: true,
                        });
                    }
                    continue;
                }
                let roots = if let Some(recursive_match) = app.recursive_match.as_ref() {
                    resolve_recursive_app_targets(
                        &root,
                        recursive_match,
                        &exclusions,
                        cancellation,
                        &mut context,
                    )?
                } else if let Some(child_subdir) = app.child_subdir.as_deref() {
                    match resolve_child_subdirs(&root, child_subdir) {
                        Ok(paths) => paths,
                        Err(_) => {
                            unsupported = true;
                            continue;
                        }
                    }
                } else {
                    vec![root]
                };
                for scan_root in roots {
                    let candidates =
                        collect_root(&scan_root, &misc.protected_event_logs, &mut context)?;
                    for candidate in candidates {
                        let candidate_path = candidate.path.to_string_lossy().into_owned();
                        if !scanned_app_paths.insert(candidate_path.to_lowercase()) {
                            continue;
                        }
                        if context.total_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
                            return Err("Kudu 应用缓存扫描结果超过 100,000 项安全上限。".to_owned());
                        }
                        target_result.total_size_bytes = target_result
                            .total_size_bytes
                            .saturating_add(candidate.size_bytes);
                        context.total_found = context.total_found.saturating_add(1);
                        context.total_size =
                            context.total_size.saturating_add(candidate.size_bytes);
                        target_result.items.push(KuduSystemCleanItem {
                            id: OperationId::new().to_string(),
                            subcategory: target_result.subcategory.clone(),
                            path: candidate_path,
                            size_bytes: candidate.size_bytes,
                            modified_unix_ms: candidate.modified_unix_ms,
                            recency_cutoff_unix_ms: system_time_unix_ms(&context.cutoff),
                            bypass_recency_cutoff: false,
                            selected: !app.cache_reset,
                        });
                    }
                }
            }
            context.cutoff = original_cutoff;
            if unsupported {
                result
                    .unsupported_targets
                    .push(format!("{} ({})", app.name, app.id));
            }
            if !target_result.items.is_empty() {
                result.targets.push(target_result);
            }
            context.completed_targets += 1;
        }
        for target in &rules.single_file_targets {
            if cancellation.is_cancelled() {
                return Err("Kudu 系统清理扫描已取消。".to_owned());
            }
            if let Ok(path) = resolve_system_path(&target.path) {
                if !super::downloads_review::is_excluded_path(&path, &exclusions) {
                    if let Ok(metadata) = std::fs::symlink_metadata(&path) {
                        if metadata.is_file()
                            && !super::downloads_review::is_reparse_point(&metadata)
                            && metadata.modified().is_ok_and(|modified| modified <= cutoff)
                        {
                            let size_bytes = metadata.len();
                            let modified_unix_ms = modified_unix_ms(&metadata);
                            let item = KuduSystemCleanItem {
                                id: OperationId::new().to_string(),
                                subcategory: target.subcategory.clone(),
                                path: path.to_string_lossy().into_owned(),
                                size_bytes,
                                modified_unix_ms,
                                recency_cutoff_unix_ms: system_time_unix_ms(&cutoff),
                                bypass_recency_cutoff: false,
                                selected: true,
                            };
                            context.total_found = context.total_found.saturating_add(1);
                            context.total_size = context.total_size.saturating_add(size_bytes);
                            result.targets.push(KuduSystemCleanTargetResult {
                                subcategory: target.subcategory.clone(),
                                optional_cache_reset: false,
                                items: vec![item],
                                total_size_bytes: size_bytes,
                            });
                        }
                    }
                }
            }
            context.completed_targets += 1;
        }
        if !result.native_managed_actions_allowed {
            result.managed_actions.clear();
        }
        result.duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        validate_system_clean_scan(&result)?;
        let mut identities = HashMap::new();
        for target in &mut result.targets {
            target.items.retain(|item| {
                match super::downloads_review::FileIdentity::from_path(Path::new(&item.path), false)
                {
                    Ok(identity) => {
                        identities.insert(item.id.clone(), identity);
                        true
                    }
                    Err(_) => false,
                }
            });
            target.total_size_bytes = target
                .items
                .iter()
                .fold(0_u64, |sum, item| sum.saturating_add(item.size_bytes));
        }
        result.targets.retain(|target| !target.items.is_empty());
        *self
            .scan
            .lock()
            .map_err(|_| "Kudu 系统清理扫描状态锁已损坏。".to_owned())? =
            Some(KuduSystemCleanSession {
                result: result.clone(),
                identities,
            });
        Ok(result)
    }

    fn recycle_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        confirmation: &str,
        close_browsers_before_clean: bool,
    ) -> Result<KuduSystemCleanExecutionResult, String> {
        validate_system_clean_request(scan_id, ids, confirmation)?;
        let session = self
            .scan
            .lock()
            .map_err(|_| "Kudu 系统清理扫描状态锁已损坏。".to_owned())?
            .clone()
            .ok_or_else(|| "Kudu 系统清理扫描已过期，请重新扫描。".to_owned())?;
        if session.result.scan_id != scan_id {
            return Err("Kudu 系统清理扫描会话已过期，请重新扫描。".to_owned());
        }
        let exclusions = super::downloads_review::load_kudu_exclusions()?;
        let skip_recent_minutes = super::downloads_review::load_kudu_skip_recent_minutes()?;
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(skip_recent_minutes.saturating_mul(60)))
            .unwrap_or(UNIX_EPOCH);
        let mut selected = HashSet::new();
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            if !selected.insert(id.as_str()) {
                continue;
            }
            let item = session
                .result
                .targets
                .iter()
                .flat_map(|target| target.items.iter())
                .find(|item| item.id == *id)
                .ok_or_else(|| format!("清理候选 {id} 不属于当前扫描会话。"))?;
            let identity = session
                .identities
                .get(id)
                .cloned()
                .ok_or_else(|| format!("清理候选 {id} 缺少稳定文件身份，已拒绝处置。"))?;
            results.push((item.clone(), identity));
        }
        let mut result = KuduSystemCleanExecutionResult::default();
        if close_browsers_before_clean {
            let (terminated, failures) = close_kudu_browser_processes();
            result.browser_processes_terminated = terminated;
            result.browser_process_termination_failures = failures;
        }
        for (item, identity) in results {
            let path = PathBuf::from(&item.path);
            let candidate_cutoff = if item.bypass_recency_cutoff {
                SystemTime::now()
            } else {
                system_time_from_unix_ms(item.recency_cutoff_unix_ms).min(cutoff)
            };
            let checked = validate_recycle_candidate(
                &path,
                item.size_bytes,
                item.modified_unix_ms,
                &exclusions,
                candidate_cutoff,
            );
            let recovered = match checked {
                Ok(size) => size,
                Err(error) => {
                    result.failed.push((item.id, error));
                    continue;
                }
            };
            match recycle_candidate(&path, &item, &identity, &exclusions, candidate_cutoff) {
                Ok(()) => {
                    result.bytes_recovered = result.bytes_recovered.saturating_add(recovered);
                    result.recycled_ids.push(item.id);
                }
                Err(error) => result.failed.push((item.id, error)),
            }
        }
        if let Ok(mut active) = self.scan.lock() {
            if let Some(active) = active
                .as_mut()
                .filter(|active| active.result.scan_id == scan_id)
            {
                for target in &mut active.result.targets {
                    target
                        .items
                        .retain(|item| !result.recycled_ids.contains(&item.id));
                    target.total_size_bytes = target
                        .items
                        .iter()
                        .fold(0_u64, |sum, item| sum.saturating_add(item.size_bytes));
                }
                active
                    .result
                    .targets
                    .retain(|target| !target.items.is_empty());
                for id in &result.recycled_ids {
                    active.identities.remove(id);
                }
            }
        }
        Ok(result)
    }

    fn cache_failed_cleanup_receipt(&self, receipt_id: &str, scan_id: &str, failed_ids: &[String]) {
        if !app_core::kudu_history::valid_receipt_id(receipt_id) || failed_ids.is_empty() {
            return;
        }
        let Ok(session) = self.scan.lock() else {
            return;
        };
        let Some(session) = session
            .as_ref()
            .filter(|session| session.result.scan_id == scan_id)
        else {
            return;
        };
        let ids = failed_ids
            .iter()
            .filter(|id| session.identities.contains_key(*id))
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        let Ok(mut retry_runs) = self.retry_runs.lock() else {
            return;
        };
        let now = Instant::now();
        retry_runs.retain(|_, run| run.expires_at > now);
        retry_runs.insert(
            receipt_id.to_owned(),
            CleanupRetryRun {
                scan_id: scan_id.to_owned(),
                ids,
                expires_at: now + CLEANUP_RETRY_LIFETIME,
            },
        );
        while retry_runs.len() > MAX_CACHED_CLEANUP_RETRIES {
            let oldest = retry_runs
                .iter()
                .min_by_key(|(_, run)| run.expires_at)
                .map(|(id, _)| id.clone());
            if let Some(oldest) = oldest {
                retry_runs.remove(&oldest);
            } else {
                break;
            }
        }
    }

    fn cleanup_receipt_retryable_count(&self, receipt_id: &str) -> usize {
        let Ok(session) = self.scan.lock() else {
            return 0;
        };
        let Some(session) = session.as_ref() else {
            return 0;
        };
        let Ok(mut retry_runs) = self.retry_runs.lock() else {
            return 0;
        };
        let now = Instant::now();
        retry_runs.retain(|_, run| run.expires_at > now);
        let Some(run) = retry_runs.get(receipt_id) else {
            return 0;
        };
        if run.scan_id != session.result.scan_id {
            return 0;
        }
        run.ids
            .iter()
            .filter(|id| session.identities.contains_key(*id))
            .count()
    }

    fn retry_cleanup_receipt(
        &self,
        receipt_id: &str,
        confirmed: bool,
    ) -> Result<KuduSystemCleanRetryResult, String> {
        if !confirmed {
            return Err("重试清理收据需要用户明确确认。".to_owned());
        }
        if !app_core::kudu_history::valid_receipt_id(receipt_id) {
            return Err("清理收据 ID 无效。".to_owned());
        }
        let (scan_id, ids, items) = {
            let session = self
                .scan
                .lock()
                .map_err(|_| "Kudu 系统清理扫描状态锁已损坏。".to_owned())?;
            let session = session
                .as_ref()
                .ok_or_else(|| "清理扫描已过期，请重新扫描。".to_owned())?;
            let mut retry_runs = self
                .retry_runs
                .lock()
                .map_err(|_| "清理收据重试缓存锁已损坏。".to_owned())?;
            let now = Instant::now();
            retry_runs.retain(|_, run| run.expires_at > now);
            let run = retry_runs
                .get(receipt_id)
                .ok_or_else(|| "清理收据重试期限已过，或失败候选已失效。".to_owned())?;
            if session.result.scan_id != run.scan_id {
                return Err("清理收据对应的扫描会话已过期，请重新扫描。".to_owned());
            }
            let ids = run
                .ids
                .iter()
                .filter(|id| session.identities.contains_key(*id))
                .cloned()
                .collect::<Vec<_>>();
            if ids.is_empty() {
                return Err("失败候选已失效，请重新扫描。".to_owned());
            }
            let items = session
                .result
                .targets
                .iter()
                .flat_map(|target| target.items.iter())
                .filter(|item| ids.contains(&item.id))
                .cloned()
                .collect::<Vec<_>>();
            if items.len() != ids.len() {
                return Err("部分清理失败候选已失效，请重新扫描。".to_owned());
            }
            (run.scan_id.clone(), ids, items)
        };
        let close_browsers =
            super::downloads_review::load_kudu_close_browsers_before_clean().unwrap_or(false);
        let execution = self.recycle_selected(
            &scan_id,
            &ids,
            app_core::kudu_system_cleaner::KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
            close_browsers,
        )?;
        Ok(KuduSystemCleanRetryResult {
            scan_id,
            items,
            execution,
        })
    }

    fn clear_cleanup_receipt_retries(&self) {
        if let Ok(mut retry_runs) = self.retry_runs.lock() {
            retry_runs.clear();
        }
    }
}

const KUDU_BROWSER_PROCESS_NAMES: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "brave.exe",
    "vivaldi.exe",
    "opera.exe",
    "firefox.exe",
    "arc.exe",
    "chromium.exe",
    "thorium.exe",
    "supermium.exe",
    "helium.exe",
    "cromite.exe",
    "catsxp.exe",
    "librewolf.exe",
    "waterfox.exe",
    "floorp.exe",
    "zen.exe",
];

fn is_kudu_browser_process(name: &str) -> bool {
    KUDU_BROWSER_PROCESS_NAMES
        .iter()
        .any(|browser| name.eq_ignore_ascii_case(browser))
}

fn close_kudu_browser_processes() -> (Vec<String>, Vec<(String, String)>) {
    use app_core::process_management::ProcessManagementProvider;

    let provider = super::high_resource_process::WindowsProcessProvider;
    let processes = match provider.snapshot() {
        Ok(processes) => processes,
        Err(error) => {
            return (
                Vec::new(),
                vec![("浏览器进程列表".to_owned(), error.to_string())],
            );
        }
    };
    let mut terminated = Vec::new();
    let mut failures = Vec::new();
    for process in processes
        .into_iter()
        .filter(|process| is_kudu_browser_process(&process.name))
    {
        let display_name = format!("{} (PID {})", process.name, process.process_id);
        match provider.terminate_and_wait(&process, 5_000) {
            Ok(true) => terminated.push(display_name),
            Ok(false) => failures.push((display_name, "进程未在时限内退出。".to_owned())),
            Err(error) => failures.push((display_name, error.to_string())),
        }
    }
    (terminated, failures)
}

fn validate_recycle_candidate(
    path: &Path,
    expected_size: u64,
    expected_modified: u64,
    exclusions: &[String],
    cutoff: SystemTime,
) -> Result<u64, String> {
    if super::downloads_review::is_excluded_path(path, exclusions) {
        return Err("候选已被排除规则保护。".to_owned());
    }
    let metadata =
        std::fs::symlink_metadata(path).map_err(|error| format!("读取候选状态失败：{error}"))?;
    if super::downloads_review::is_reparse_point(&metadata) {
        return Err("候选已变为重解析点，已跳过。".to_owned());
    }
    let modified = modified_unix_ms(&metadata);
    if modified != expected_modified {
        return Err("候选修改时间已变化，请重新扫描。".to_owned());
    }
    if metadata.is_file() {
        if metadata.len() != expected_size
            || !metadata.modified().is_ok_and(|modified| modified <= cutoff)
        {
            return Err("候选大小或最近修改保护状态已变化。".to_owned());
        }
        return Ok(metadata.len());
    }
    if !metadata.is_dir() {
        return Err("候选已不是普通文件或目录。".to_owned());
    }
    let misc: MiscRules = serde_json::from_str(MISC_RULES)
        .map_err(|error| format!("解析 Kudu 清理保护规则失败：{error}"))?;
    if !metadata.modified().is_ok_and(|modified| modified <= cutoff) {
        return Err("候选目录最近有变化，已保留。".to_owned());
    }
    let size =
        validate_candidate_directory(path, exclusions, cutoff, &misc.protected_event_logs, 50)?;
    if size != expected_size {
        return Err("候选目录内容已变化，请重新扫描。".to_owned());
    }
    Ok(size)
}

fn validate_candidate_directory(
    directory: &Path,
    exclusions: &[String],
    cutoff: SystemTime,
    protected_event_logs: &[String],
    depth: usize,
) -> Result<u64, String> {
    if depth == 0 || super::downloads_review::is_excluded_path(directory, exclusions) {
        return Err("候选目录超出扫描边界或包含排除路径。".to_owned());
    }
    let mut total = 0_u64;
    for entry in
        std::fs::read_dir(directory).map_err(|error| format!("读取候选目录失败：{error}"))?
    {
        let entry = entry.map_err(|error| format!("枚举候选目录失败：{error}"))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if directory.ends_with("winevt\\Logs")
            && protected_event_logs
                .iter()
                .any(|item| item.eq_ignore_ascii_case(&name))
        {
            return Err("候选目录包含受保护的 Windows 事件日志。".to_owned());
        }
        if super::downloads_review::is_excluded_path(&path, exclusions) {
            return Err("候选目录包含排除路径。".to_owned());
        }
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| format!("读取候选内容失败：{error}"))?;
        if super::downloads_review::is_reparse_point(&metadata) {
            return Err("候选目录包含重解析点，已跳过。".to_owned());
        }
        if metadata.is_dir() {
            total = total.saturating_add(validate_candidate_directory(
                &path,
                exclusions,
                cutoff,
                protected_event_logs,
                depth - 1,
            )?);
        } else if metadata.is_file() && metadata.modified().is_ok_and(|modified| modified <= cutoff)
        {
            total = total.saturating_add(metadata.len());
        } else {
            return Err("候选目录包含近期文件或特殊文件。".to_owned());
        }
    }
    Ok(total)
}

fn recycle_candidate(
    path: &Path,
    item: &KuduSystemCleanItem,
    expected_identity: &super::downloads_review::FileIdentity,
    exclusions: &[String],
    cutoff: SystemTime,
) -> Result<(), String> {
    recycle_candidate_with_extra_validation(
        path,
        item,
        expected_identity,
        exclusions,
        cutoff,
        |_| Ok(()),
    )
    .map_err(|error| error.message)
}

#[derive(Debug)]
pub(super) struct RecycleCandidateError {
    pub(super) message: String,
    pub(super) needs_elevation: bool,
}

impl RecycleCandidateError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            needs_elevation: false,
        }
    }

    fn from_io(message: impl Into<String>, error: std::io::Error) -> Self {
        Self {
            message: format!("{}：{error}", message.into()),
            // Win32 ERROR_ACCESS_DENIED. Keep other failures distinct from an
            // elevation request; sharing violations and stale candidates do
            // not become permission failures.
            needs_elevation: error.raw_os_error() == Some(5),
        }
    }

    fn from_io_for_path(
        message: impl Into<String>,
        path: &Path,
        expected_identity: &super::downloads_review::FileIdentity,
        error: std::io::Error,
    ) -> Self {
        let error_code = error.raw_os_error();
        let mut result = Self::from_io(message, error);
        if let Some(hint) =
            super::kudu_file_lock::sharing_violation_hint(path, error_code, expected_identity)
        {
            result.message.push_str("；");
            result.message.push_str(&hint);
        }
        result
    }
}

pub(super) fn recycle_candidate_with_extra_validation(
    path: &Path,
    item: &KuduSystemCleanItem,
    expected_identity: &super::downloads_review::FileIdentity,
    exclusions: &[String],
    cutoff: SystemTime,
    validate_candidate: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), RecycleCandidateError> {
    let parent = path
        .parent()
        .ok_or_else(|| RecycleCandidateError::new("候选没有有效的父目录。"))?;
    let claimed = parent.join(format!(".AntiDefender-Kudu-{}", item.id));
    if claimed.exists() {
        return Err(RecycleCandidateError::new("清理暂存路径已存在，已跳过。"));
    }
    validate_candidate(path).map_err(RecycleCandidateError::new)?;
    let current_identity = super::downloads_review::FileIdentity::from_path(path, false)
        .map_err(RecycleCandidateError::new)?;
    if &current_identity != expected_identity {
        return Err(RecycleCandidateError::new(
            "候选文件身份已变化，请重新扫描。",
        ));
    }
    std::fs::rename(path, &claimed).map_err(|error| {
        RecycleCandidateError::from_io_for_path("暂存候选失败", path, expected_identity, error)
    })?;
    let claimed_identity = super::downloads_review::FileIdentity::from_path(&claimed, false);
    if !claimed_identity.is_ok_and(|identity| expected_identity.matches_after_move(&identity)) {
        return restore_claimed_path(
            &claimed,
            path,
            expected_identity,
            RecycleCandidateError::new("暂存后候选文件身份发生变化。"),
        );
    }
    match validate_recycle_candidate(
        &claimed,
        item.size_bytes,
        item.modified_unix_ms,
        exclusions,
        cutoff,
    ) {
        Ok(_) => match validate_candidate(&claimed) {
            Ok(()) => match recycle_path(&claimed, expected_identity) {
                Ok(()) => Ok(()),
                Err(error) => restore_claimed_path(&claimed, path, expected_identity, error),
            },
            Err(error) => restore_claimed_path(
                &claimed,
                path,
                expected_identity,
                RecycleCandidateError::new(error),
            ),
        },
        Err(error) => restore_claimed_path(
            &claimed,
            path,
            expected_identity,
            RecycleCandidateError::new(error),
        ),
    }
}

fn restore_claimed_path(
    claimed: &Path,
    original: &Path,
    expected_identity: &super::downloads_review::FileIdentity,
    reason: RecycleCandidateError,
) -> Result<(), RecycleCandidateError> {
    if !claimed.exists() {
        return Err(RecycleCandidateError {
            message: format!(
                "{} 暂存候选已不存在，请检查回收站和原路径。",
                reason.message
            ),
            needs_elevation: reason.needs_elevation,
        });
    }
    if original.exists() {
        return Err(RecycleCandidateError {
            message: format!(
                "{} 无法覆盖已出现的原路径；请手动检查：{}",
                reason.message,
                claimed.display()
            ),
            needs_elevation: reason.needs_elevation,
        });
    }
    std::fs::rename(claimed, original).map_err(|error| {
        let mut failure = RecycleCandidateError {
            message: format!(
                "{} 自动恢复失败（{error}）；请检查：{}",
                reason.message,
                claimed.display()
            ),
            needs_elevation: reason.needs_elevation || error.raw_os_error() == Some(5),
        };
        if let Some(hint) = super::kudu_file_lock::sharing_violation_hint(
            claimed,
            error.raw_os_error(),
            expected_identity,
        ) {
            failure.message.push_str("；");
            failure.message.push_str(&hint);
        }
        failure
    })?;
    Err(RecycleCandidateError {
        message: format!("{} 候选已恢复原路径。", reason.message),
        needs_elevation: reason.needs_elevation,
    })
}

fn recycle_path(
    path: &Path,
    expected_identity: &super::downloads_review::FileIdentity,
) -> Result<(), RecycleCandidateError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    let mut from = path.as_os_str().encode_wide().collect::<Vec<_>>();
    from.extend([0, 0]);
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: windows::Win32::Foundation::HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        fAnyOperationsAborted: false.into(),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let code = unsafe { SHFileOperationW(&mut operation) };
    if code == 0 && !operation.fAnyOperationsAborted.as_bool() {
        Ok(())
    } else {
        let mut message = format!("移入回收站失败，Windows 错误代码 {code}。");
        if let Some(hint) =
            super::kudu_file_lock::sharing_violation_hint(path, Some(code), expected_identity)
        {
            message.push_str("；");
            message.push_str(&hint);
        }
        Err(RecycleCandidateError {
            message,
            needs_elevation: code == 5,
        })
    }
}

fn collect_root(
    root: &Path,
    protected_event_logs: &[String],
    context: &mut ScanContext<'_>,
) -> Result<Vec<Candidate>, String> {
    if super::downloads_review::is_excluded_path(root, context.exclusions) {
        return Ok(Vec::new());
    }
    let metadata = match std::fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Ok(Vec::new()),
    };
    if super::downloads_review::is_reparse_point(&metadata) {
        return Ok(Vec::new());
    }
    if metadata.is_file() {
        if metadata
            .modified()
            .is_ok_and(|modified| modified <= context.cutoff)
        {
            return Ok(vec![Candidate {
                path: root.to_path_buf(),
                size_bytes: metadata.len(),
                modified_unix_ms: modified_unix_ms(&metadata),
            }]);
        }
        return Ok(Vec::new());
    }
    if !metadata.is_dir() {
        return Ok(Vec::new());
    }
    let (candidates, complete, total_size) =
        collect_directory(root, MAX_SCAN_DEPTH, protected_event_logs, context)?;
    if complete && !candidates.is_empty() {
        let modified_unix_ms = modified_unix_ms(&metadata);
        return Ok(vec![Candidate {
            path: root.to_path_buf(),
            size_bytes: total_size,
            modified_unix_ms,
        }]);
    }
    Ok(candidates)
}

fn valid_direct_file_extension(extension: &str) -> bool {
    !extension.is_empty()
        && extension.len() <= 16
        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn collect_direct_extension_files(
    root: &Path,
    extension: &str,
    bypass_recency_cutoff: bool,
    context: &mut ScanContext<'_>,
) -> Result<Vec<Candidate>, String> {
    if !valid_direct_file_extension(extension)
        || super::downloads_review::is_excluded_path(root, context.exclusions)
    {
        return Ok(Vec::new());
    }
    if !context.checkpoint(root) {
        if context.cancelled {
            return Err("Kudu 系统清理扫描已取消。".to_owned());
        }
        return Err("Kudu 系统清理扫描达到 250,000 个目录项或 120 秒安全上限。".to_owned());
    }
    match std::fs::symlink_metadata(root) {
        Ok(metadata)
            if metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata) => {}
        _ => return Ok(Vec::new()),
    }
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => return Ok(Vec::new()),
    };
    let mut candidates = Vec::new();
    for entry in entries {
        if context
            .cancellation
            .is_some_and(CancellationToken::is_cancelled)
        {
            context.cancelled = true;
            return Err("Kudu 系统清理扫描已取消。".to_owned());
        }
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if !context.checkpoint(&path) {
            if context.cancelled {
                return Err("Kudu 系统清理扫描已取消。".to_owned());
            }
            return Err("Kudu 系统清理扫描达到 250,000 个目录项或 120 秒安全上限。".to_owned());
        }
        if path
            .extension()
            .is_none_or(|candidate| !candidate.to_string_lossy().eq_ignore_ascii_case(extension))
            || super::downloads_review::is_excluded_path(&path, context.exclusions)
        {
            continue;
        }
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata)
                if metadata.is_file() && !super::downloads_review::is_reparse_point(&metadata) =>
            {
                metadata
            }
            _ => continue,
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if !bypass_recency_cutoff && modified > context.cutoff {
            continue;
        }
        candidates.push(Candidate {
            path,
            size_bytes: metadata.len(),
            modified_unix_ms: modified_unix_ms(&metadata),
        });
    }
    Ok(candidates)
}

fn collect_directory(
    directory: &Path,
    depth: usize,
    protected_event_logs: &[String],
    context: &mut ScanContext<'_>,
) -> Result<(Vec<Candidate>, bool, u64), String> {
    if depth == 0 || !context.checkpoint(directory) {
        if context.cancelled {
            return Err("Kudu 系统清理扫描已取消。".to_owned());
        }
        if context.exceeded_limit {
            return Err("Kudu 系统清理扫描达到 250,000 个目录项或 120 秒安全上限。".to_owned());
        }
        return Ok((Vec::new(), false, 0));
    }
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return Ok((Vec::new(), false, 0)),
    };
    let mut candidates = Vec::new();
    let mut complete = true;
    let mut total_size = 0_u64;
    for entry in entries {
        if context
            .cancellation
            .is_some_and(CancellationToken::is_cancelled)
        {
            context.cancelled = true;
            return Err("Kudu 系统清理扫描已取消。".to_owned());
        }
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let path = entry.path();
        if !context.checkpoint(&path) {
            if context.cancelled {
                return Err("Kudu 系统清理扫描已取消。".to_owned());
            }
            return Err("Kudu 系统清理扫描达到 250,000 个目录项或 120 秒安全上限。".to_owned());
        }
        let file_name = entry.file_name().to_string_lossy().to_lowercase();
        if directory.ends_with("winevt\\Logs")
            && protected_event_logs
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&file_name))
        {
            complete = false;
            continue;
        }
        if super::downloads_review::is_excluded_path(&path, context.exclusions) {
            complete = false;
            continue;
        }
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        if super::downloads_review::is_reparse_point(&metadata) {
            complete = false;
            continue;
        }
        if metadata.is_dir() {
            let (nested, nested_complete, nested_size) =
                collect_directory(&path, depth - 1, protected_event_logs, context)?;
            if !nested_complete {
                complete = false;
            }
            total_size = total_size.saturating_add(nested_size);
            candidates.extend(nested);
        } else if metadata.is_file() {
            if metadata
                .modified()
                .is_ok_and(|modified| modified <= context.cutoff)
            {
                let size = metadata.len();
                total_size = total_size.saturating_add(size);
                candidates.push(Candidate {
                    path,
                    size_bytes: size,
                    modified_unix_ms: modified_unix_ms(&metadata),
                });
            } else {
                complete = false;
            }
        } else {
            complete = false;
        }
    }
    if complete && !candidates.is_empty() {
        let metadata = std::fs::symlink_metadata(directory).ok();
        let modified = metadata.as_ref().map(modified_unix_ms).unwrap_or_default();
        return Ok((
            vec![Candidate {
                path: directory.to_path_buf(),
                size_bytes: total_size,
                modified_unix_ms: modified,
            }],
            true,
            total_size,
        ));
    }
    Ok((candidates, complete, total_size))
}

fn resolve_child_subdirs(root: &Path, child_subdir: &str) -> Result<Vec<PathBuf>, String> {
    if child_subdir.contains(['/', '\\']) || child_subdir == "." || child_subdir == ".." {
        return Err("Kudu 子目录规则无效。".to_owned());
    }
    let mut results = Vec::new();
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(results),
        Err(error) => return Err(format!("读取 Kudu 清理目标失败：{error}")),
    };
    for entry in entries.flatten() {
        let parent = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let child = parent.join(child_subdir);
        if std::fs::symlink_metadata(&child).is_ok_and(|metadata| {
            metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata)
        }) {
            results.push(child);
        }
    }
    Ok(results)
}

fn resolve_browser_cache_targets(
    rules: &BrowserCacheRules,
    cancellation: &CancellationToken,
    exclusions: &[String],
) -> Result<Vec<BrowserCacheTarget>, String> {
    const CHROMIUM_BROWSERS: [(&str, &str, bool); 13] = [
        ("chrome", "Chrome", true),
        ("edge", "Edge", true),
        ("brave", "Brave", true),
        ("vivaldi", "Vivaldi", true),
        ("opera", "Opera", false),
        ("operaGX", "Opera GX", false),
        ("arc", "Arc", true),
        ("chromium", "Chromium", true),
        ("thorium", "Thorium", true),
        ("supermium", "Supermium", true),
        ("helium", "Helium", true),
        ("cromite", "Cromite", true),
        ("catsxp", "CatsXP", true),
    ];
    let mut targets = Vec::new();
    for browser in &rules.chromium {
        if cancellation.is_cancelled() {
            return Err("Kudu 浏览器缓存扫描已取消。".to_owned());
        }
        let (label, has_profiles) = CHROMIUM_BROWSERS
            .iter()
            .find(|(key, _, _)| *key == browser.key)
            .map(|(_, label, has_profiles)| (*label, *has_profiles))
            .ok_or_else(|| format!("不支持的 Kudu Chromium 浏览器规则：{}。", browser.key))?;
        let base = match resolve_system_path(&browser.base) {
            Ok(base) => base,
            Err(_) => continue,
        };
        if super::downloads_review::is_excluded_path(&base, exclusions) || !is_real_directory(&base)
        {
            continue;
        }
        let profiles = if has_profiles {
            browser_profiles(&base, cancellation)?
        } else {
            vec![None]
        };
        for cache in &rules.chromium_cache_dirs.shared {
            push_browser_cache_target(&mut targets, label, None, cache, &base, exclusions)?;
        }
        for profile in profiles {
            for cache in &rules.chromium_cache_dirs.profile {
                push_browser_cache_target(
                    &mut targets,
                    label,
                    profile.as_deref(),
                    cache,
                    &base,
                    exclusions,
                )?;
            }
        }
    }

    let mut firefox_browsers = Vec::with_capacity(1 + rules.firefox_forks.len());
    firefox_browsers.push(("Firefox", &rules.firefox, "entries"));
    for fork in &rules.firefox_forks {
        let Some(key) = fork.key.as_deref() else {
            return Err("Kudu Firefox 派生浏览器规则缺少 key。".to_owned());
        };
        if key == "zen" {
            // Zen is already represented in the upstream apps.json scanner.
            continue;
        }
        let label = match key {
            "librewolf" => "LibreWolf",
            "waterfox" => "Waterfox",
            "floorp" => "Floorp",
            _ => return Err(format!("不支持的 Kudu Firefox 派生浏览器规则：{key}。")),
        };
        firefox_browsers.push((label, fork, ""));
    }
    for (label, browser, suffix) in firefox_browsers {
        if cancellation.is_cancelled() {
            return Err("Kudu 浏览器缓存扫描已取消。".to_owned());
        }
        if resolve_system_path(&browser.base).is_err() {
            continue;
        }
        let cache_root = match resolve_system_path(&browser.cache) {
            Ok(path) => path,
            Err(_) => continue,
        };
        if super::downloads_review::is_excluded_path(&cache_root, exclusions)
            || !is_real_directory(&cache_root)
        {
            continue;
        }
        for profile in firefox_profile_directories(&cache_root, cancellation)? {
            let mut path = cache_root.join(&profile).join("cache2");
            if !suffix.is_empty() {
                path.push(suffix);
            }
            if !is_real_directory(&path)
                || super::downloads_review::is_excluded_path(&path, exclusions)
            {
                continue;
            }
            targets.push(BrowserCacheTarget {
                subcategory: format!("{label} - {profile} Cache"),
                path,
            });
            if targets.len() > MAX_BROWSER_CACHE_TARGETS {
                return Err("Kudu 浏览器缓存目标超过 100,000 项安全上限。".to_owned());
            }
        }
    }
    Ok(targets)
}

fn browser_profiles(
    base: &Path,
    cancellation: &CancellationToken,
) -> Result<Vec<Option<String>>, String> {
    let mut profiles = Vec::new();
    if is_real_directory(&base.join("Default")) {
        profiles.push(Some("Default".to_owned()));
    }
    let Ok(entries) = std::fs::read_dir(base) else {
        return Ok(profiles);
    };
    for (index, entry) in entries.flatten().enumerate() {
        if index >= MAX_BROWSER_PROFILES_PER_ROOT {
            return Err("Kudu 浏览器配置目录超过 4,096 项安全上限。".to_owned());
        }
        if cancellation.is_cancelled() {
            return Err("Kudu 浏览器缓存扫描已取消。".to_owned());
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("Profile ") || !valid_app_rule_component(&name) {
            continue;
        }
        if is_real_directory(&entry.path()) {
            profiles.push(Some(name));
        }
    }
    profiles.sort();
    Ok(profiles)
}

fn firefox_profile_directories(
    base: &Path,
    cancellation: &CancellationToken,
) -> Result<Vec<String>, String> {
    let mut profiles = Vec::new();
    let Ok(entries) = std::fs::read_dir(base) else {
        return Ok(profiles);
    };
    for (index, entry) in entries.flatten().enumerate() {
        if index >= MAX_BROWSER_PROFILES_PER_ROOT {
            return Err("Kudu Firefox 配置目录超过 4,096 项安全上限。".to_owned());
        }
        if cancellation.is_cancelled() {
            return Err("Kudu 浏览器缓存扫描已取消。".to_owned());
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if valid_app_rule_component(&name) && is_real_directory(&entry.path()) {
            profiles.push(name);
        }
    }
    profiles.sort_unstable();
    Ok(profiles)
}

fn push_browser_cache_target(
    targets: &mut Vec<BrowserCacheTarget>,
    browser: &str,
    profile: Option<&str>,
    cache: &BrowserCacheDirectory,
    base: &Path,
    exclusions: &[String],
) -> Result<(), String> {
    let relative = Path::new(&cache.dir);
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err("Kudu 浏览器缓存规则包含无效相对路径。".to_owned());
    }
    let mut path = base.to_path_buf();
    if let Some(profile) = profile {
        path.push(profile);
    }
    path.push(relative);
    if is_real_directory(&path) && !super::downloads_review::is_excluded_path(&path, exclusions) {
        let subcategory = match profile {
            Some(profile) => format!("{browser} - {profile} {}", cache.label),
            None => format!("{browser} - {}", cache.label),
        };
        targets.push(BrowserCacheTarget { subcategory, path });
        if targets.len() > MAX_BROWSER_CACHE_TARGETS {
            return Err("Kudu 浏览器缓存目标超过 100,000 项安全上限。".to_owned());
        }
    }
    Ok(())
}

fn is_real_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata)
    })
}

fn scan_app_matching_files(
    root: &Path,
    rule: &AppFileMatch,
    exclusions: &[String],
    cancellation: &CancellationToken,
    context: &mut ScanContext<'_>,
) -> Result<Vec<Candidate>, String> {
    if rule.names.is_empty()
        || rule.names.iter().any(|name| {
            name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".."
        })
        || rule.skip_if_child_exists.iter().any(|name| {
            name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".."
        })
        || rule
            .child_dir_suffix
            .as_ref()
            .is_some_and(|suffix| suffix.is_empty() || suffix.contains(['/', '\\']))
    {
        return Err("Kudu 应用文件匹配规则无效。".to_owned());
    }
    let normalize = |value: &str| value.to_lowercase();
    let names: HashSet<String> = rule.names.iter().map(|name| normalize(name)).collect();
    let blockers: HashSet<String> = rule
        .skip_if_child_exists
        .iter()
        .map(|name| normalize(name))
        .collect();
    let mut directories = Vec::new();
    if let Some(suffix) = rule.child_dir_suffix.as_deref() {
        let Ok(entries) = std::fs::read_dir(root) else {
            return Ok(Vec::new());
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !recursive_scan_checkpoint(&path, cancellation, context) {
                return Err("Kudu 应用文件匹配扫描已取消或达到全局目录项/时间上限。".to_owned());
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if !name.ends_with(&suffix.to_lowercase())
                || super::downloads_review::is_excluded_path(&path, exclusions)
            {
                continue;
            }
            if std::fs::symlink_metadata(&path).is_ok_and(|metadata| {
                metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata)
            }) {
                directories.push(path);
            }
        }
    } else {
        directories.push(root.to_path_buf());
    }

    let mut candidates = Vec::new();
    for directory in directories {
        if candidates.len() >= 5_000
            || super::downloads_review::is_excluded_path(&directory, exclusions)
        {
            continue;
        }
        if !recursive_scan_checkpoint(&directory, cancellation, context) {
            return Err("Kudu 应用文件匹配扫描已取消或达到全局目录项/时间上限。".to_owned());
        }
        if !std::fs::symlink_metadata(&directory).is_ok_and(|metadata| {
            metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata)
        }) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let entries: Vec<_> = entries.flatten().collect();
        if entries
            .iter()
            .any(|entry| blockers.contains(&entry.file_name().to_string_lossy().to_lowercase()))
        {
            continue;
        }
        for entry in entries {
            if candidates.len() >= 5_000 {
                break;
            }
            let path = entry.path();
            if !recursive_scan_checkpoint(&path, cancellation, context) {
                return Err("Kudu 应用文件匹配扫描已取消或达到全局目录项/时间上限。".to_owned());
            }
            if !names.contains(&entry.file_name().to_string_lossy().to_lowercase())
                || super::downloads_review::is_excluded_path(&path, exclusions)
            {
                continue;
            }
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.is_file()
                && !super::downloads_review::is_reparse_point(&metadata)
                && metadata
                    .modified()
                    .is_ok_and(|modified| modified <= context.cutoff)
            {
                candidates.push(Candidate {
                    path,
                    size_bytes: metadata.len(),
                    modified_unix_ms: modified_unix_ms(&metadata),
                });
            }
        }
    }
    Ok(candidates)
}

fn resolve_recursive_app_targets(
    root: &Path,
    rule: &RecursiveAppMatch,
    exclusions: &[String],
    cancellation: &CancellationToken,
    context: &mut ScanContext<'_>,
) -> Result<Vec<PathBuf>, String> {
    if !valid_app_rule_component(&rule.anchor)
        || rule.targets.is_empty()
        || rule
            .targets
            .iter()
            .chain(&rule.excluded_ancestors)
            .any(|name| !valid_app_rule_component(name))
    {
        return Err("Kudu 递归应用清理规则包含无效目录名。".to_owned());
    }
    let anchor = rule.anchor.to_lowercase();
    let targets: HashSet<String> = rule
        .targets
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let excluded_ancestors: HashSet<String> = rule
        .excluded_ancestors
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let max_depth = rule.max_depth.unwrap_or(12).clamp(1, 32);
    if super::downloads_review::is_excluded_path(root, exclusions) {
        return Ok(Vec::new());
    }
    let Ok(root_metadata) = std::fs::symlink_metadata(root) else {
        return Ok(Vec::new());
    };
    if !root_metadata.is_dir() || super::downloads_review::is_reparse_point(&root_metadata) {
        return Ok(Vec::new());
    }
    let starting_visited = context.visited;
    let mut roots = Vec::new();
    if let Some(patterns) = &rule.anchor_paths {
        for pattern in patterns {
            let segments: Vec<&str> = pattern.split('/').collect();
            if segments.is_empty()
                || segments
                    .last()
                    .map_or(true, |last| !last.eq_ignore_ascii_case(&rule.anchor))
                || segments
                    .iter()
                    .any(|segment| *segment != "*" && !valid_app_rule_component(segment))
            {
                return Err("Kudu 递归应用清理规则包含无效锚点路径。".to_owned());
            }
            let mut candidates = vec![root.to_path_buf()];
            for segment in segments {
                let mut next = Vec::new();
                for candidate in candidates {
                    if !recursive_app_checkpoint(
                        &candidate,
                        cancellation,
                        context,
                        starting_visited,
                    ) {
                        return Err(recursive_scan_stop_reason(cancellation));
                    }
                    if segment == "*" {
                        let Ok(entries) = std::fs::read_dir(&candidate) else {
                            continue;
                        };
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if !recursive_app_checkpoint(
                                &path,
                                cancellation,
                                context,
                                starting_visited,
                            ) {
                                return Err(recursive_scan_stop_reason(cancellation));
                            }
                            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                                continue;
                            };
                            if metadata.is_dir()
                                && !super::downloads_review::is_reparse_point(&metadata)
                                && !super::downloads_review::is_excluded_path(&path, exclusions)
                            {
                                next.push(path);
                            }
                        }
                    } else {
                        let path = candidate.join(segment);
                        if super::downloads_review::is_excluded_path(&path, exclusions) {
                            continue;
                        }
                        if std::fs::symlink_metadata(&path).is_ok_and(|metadata| {
                            metadata.is_dir()
                                && !super::downloads_review::is_reparse_point(&metadata)
                        }) {
                            next.push(path);
                        }
                    }
                }
                candidates = next;
                if candidates.is_empty() {
                    break;
                }
            }
            roots.extend(candidates.into_iter().map(|path| (path, true)));
        }
    } else {
        let below_anchor = root
            .file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&anchor));
        roots.push((root.to_path_buf(), below_anchor));
    }

    let mut resolved = Vec::new();
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    for (path, below_anchor) in roots {
        let key = path.to_string_lossy().to_lowercase();
        if seen.insert(key) {
            queue.push_back((path, 0_usize, below_anchor));
        }
    }
    while let Some((directory, depth, below_anchor)) = queue.pop_front() {
        if !recursive_app_checkpoint(&directory, cancellation, context, starting_visited) {
            return Err(recursive_scan_stop_reason(cancellation));
        }
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !recursive_app_checkpoint(&path, cancellation, context, starting_visited) {
                return Err(recursive_scan_stop_reason(cancellation));
            }
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if !metadata.is_dir()
                || super::downloads_review::is_reparse_point(&metadata)
                || super::downloads_review::is_excluded_path(&path, exclusions)
            {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if below_anchor && excluded_ancestors.contains(&name) {
                continue;
            }
            if below_anchor && targets.contains(&name) {
                resolved.push(path);
                continue;
            }
            if depth + 1 < max_depth {
                let key = path.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    queue.push_back((path, depth + 1, below_anchor || name == anchor));
                }
            }
        }
    }
    Ok(resolved)
}

fn recursive_scan_checkpoint(
    path: &Path,
    cancellation: &CancellationToken,
    context: &mut ScanContext<'_>,
) -> bool {
    !cancellation.is_cancelled() && context.checkpoint(path)
}

fn recursive_app_checkpoint(
    path: &Path,
    cancellation: &CancellationToken,
    context: &mut ScanContext<'_>,
    starting_visited: usize,
) -> bool {
    context.visited.saturating_sub(starting_visited) < MAX_RECURSIVE_APP_RULE_DIRECTORIES
        && recursive_scan_checkpoint(path, cancellation, context)
}

fn recursive_scan_stop_reason(cancellation: &CancellationToken) -> String {
    if cancellation.is_cancelled() {
        "Kudu 递归应用缓存扫描已取消。".to_owned()
    } else {
        "Kudu 递归应用缓存扫描达到单规则/全局目录项或运行时间上限。".to_owned()
    }
}

fn valid_app_rule_component(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}

pub(crate) fn resolve_system_path(path: &str) -> Result<PathBuf, String> {
    let profile = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .ok_or_else(|| "无法定位当前用户目录。".to_owned())?;
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| profile.join("AppData").join("Local"));
    let app_data = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| profile.join("AppData").join("Roaming"));
    let windows = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let program_data = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let program_files = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let program_files_x86 = std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    let system_drive = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
    let resolved = path
        .replace("${LOCALAPPDATA}", &local_app_data.to_string_lossy())
        .replace("${APPDATA}", &app_data.to_string_lossy())
        .replace("${HOME}", &profile.to_string_lossy())
        .replace("${WINDIR}", &windows.to_string_lossy())
        .replace("${PROGRAMDATA}", &program_data.to_string_lossy())
        .replace("${PROGRAMFILES_X86}", &program_files_x86.to_string_lossy())
        .replace("${PROGRAMFILES}", &program_files.to_string_lossy())
        .replace("${SYSTEMDRIVE}", &system_drive.to_string_lossy())
        .replace('/', "\\");
    if resolved.contains("${") || !Path::new(&resolved).is_absolute() {
        return Err("Kudu 系统清理规则包含未解析或相对路径。".to_owned());
    }
    Ok(PathBuf::from(resolved))
}

fn parse_vdf_quoted_pairs(content: &str) -> Vec<(String, String)> {
    let mut tokens = Vec::new();
    let mut chars = content.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '"' {
            continue;
        }
        let mut token = String::new();
        while let Some(character) = chars.next() {
            match character {
                '"' => break,
                '\\' => match chars.next() {
                    Some(escaped @ ('\\' | '"')) => token.push(escaped),
                    Some(other) => {
                        token.push('\\');
                        token.push(other);
                    }
                    None => token.push('\\'),
                },
                other => token.push(other),
            }
        }
        tokens.push(token);
    }
    tokens
        .windows(2)
        .map(|pair| (pair[0].clone(), pair[1].clone()))
        .collect()
}

fn read_steam_metadata(path: &Path) -> Result<String, String> {
    use std::io::Read;

    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("读取 Steam 元数据失败：{error}"))?;
    if !metadata.is_file()
        || super::downloads_review::is_reparse_point(&metadata)
        || metadata.len() > MAX_STEAM_METADATA_BYTES
    {
        return Err("Steam 元数据文件类型、链接状态或大小不符合限制。".to_owned());
    }
    let file =
        std::fs::File::open(path).map_err(|error| format!("读取 Steam 元数据失败：{error}"))?;
    let mut content = String::new();
    file.take(MAX_STEAM_METADATA_BYTES + 1)
        .read_to_string(&mut content)
        .map_err(|error| format!("读取 Steam 元数据失败：{error}"))?;
    if content.len() as u64 > MAX_STEAM_METADATA_BYTES {
        return Err("Steam 元数据文件超过 1 MiB 安全上限。".to_owned());
    }
    Ok(content)
}

fn steam_library_paths(rules: &SteamRules, exclusions: &[String]) -> Vec<PathBuf> {
    let configured_roots: Vec<PathBuf> = rules
        .libraries
        .iter()
        .filter_map(|path| resolve_system_path(path).ok())
        .collect();
    let mut candidates = configured_roots.clone();
    for root in configured_roots {
        let steamapps = root.join("steamapps");
        if super::downloads_review::is_excluded_path(&steamapps, exclusions)
            || !safe_steam_directory(&steamapps)
        {
            continue;
        }
        let vdf = steamapps.join("libraryfolders.vdf");
        if super::downloads_review::is_excluded_path(&vdf, exclusions) {
            continue;
        }
        let Ok(content) = read_steam_metadata(&vdf) else {
            continue;
        };
        candidates.extend(
            parse_vdf_quoted_pairs(&content)
                .into_iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case("path"))
                .map(|(_, path)| PathBuf::from(path))
                .filter(|path| path.is_absolute()),
        );
    }
    candidates.truncate(MAX_STEAM_LIBRARIES);

    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter_map(|candidate| {
            let steamapps = candidate.join("steamapps");
            if super::downloads_review::is_excluded_path(&steamapps, exclusions)
                || !safe_steam_directory(&steamapps)
            {
                return None;
            }
            let canonical = candidate.canonicalize().ok()?;
            let steamapps = canonical.join("steamapps");
            if super::downloads_review::is_excluded_path(&steamapps, exclusions)
                || !safe_steam_directory(&steamapps)
            {
                return None;
            }
            let key = canonical.to_string_lossy().to_lowercase();
            seen.insert(key).then_some(canonical)
        })
        .collect()
}

fn safe_steam_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata)
    })
}

fn steam_app_names(
    steamapps: &Path,
    exclusions: &[String],
    cancellation: &CancellationToken,
    context: &mut ScanContext<'_>,
) -> Result<HashMap<String, String>, String> {
    if super::downloads_review::is_excluded_path(steamapps, exclusions) {
        return Ok(HashMap::new());
    }
    let mut names = HashMap::new();
    let Ok(entries) = std::fs::read_dir(steamapps) else {
        return Ok(names);
    };
    let mut manifest_count = 0_usize;
    let mut metadata_bytes = 0_usize;
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        steam_scan_checkpoint(&path, cancellation, context)?;
        if super::downloads_review::is_excluded_path(&path, exclusions) {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let Some(app_id) = file_name
            .strip_prefix("appmanifest_")
            .and_then(|name| name.strip_suffix(".acf"))
            .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
        else {
            continue;
        };
        manifest_count = manifest_count.saturating_add(1);
        if manifest_count > MAX_STEAM_MANIFESTS {
            break;
        }
        let Ok(content) = read_steam_metadata(&path) else {
            continue;
        };
        metadata_bytes = metadata_bytes.saturating_add(content.len());
        if metadata_bytes > MAX_STEAM_METADATA_TOTAL_BYTES {
            break;
        }
        let pairs = parse_vdf_quoted_pairs(&content);
        let manifest_id = pairs
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("appid"))
            .map(|(_, value)| value.as_str());
        let name = pairs
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case("name"))
            .map(|(_, value)| sanitize_steam_label(value));
        if manifest_id == Some(app_id) {
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                names.insert(app_id.to_owned(), name);
            }
        }
    }
    Ok(names)
}

fn sanitize_steam_label(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(140)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn safe_steam_redist_pattern(pattern: &str) -> bool {
    if pattern.is_empty()
        || pattern.contains(':')
        || pattern.starts_with(['\\', '/'])
        || Path::new(pattern).is_absolute()
    {
        return false;
    }
    pattern
        .split(['/', '\\'])
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn target_from_candidates(
    subcategory: String,
    optional_cache_reset: bool,
    candidates: Vec<Candidate>,
    context: &mut ScanContext<'_>,
) -> Result<Option<KuduSystemCleanTargetResult>, String> {
    let total_size_bytes = candidates
        .iter()
        .fold(0_u64, |sum, item| sum.saturating_add(item.size_bytes));
    if total_size_bytes < 1024 {
        return Ok(None);
    }
    let mut target = KuduSystemCleanTargetResult {
        subcategory: subcategory.clone(),
        optional_cache_reset,
        total_size_bytes,
        ..KuduSystemCleanTargetResult::default()
    };
    for candidate in candidates {
        if context.total_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
            return Err("Kudu Steam 扫描结果超过 100,000 项安全上限。".to_owned());
        }
        context.total_found = context.total_found.saturating_add(1);
        context.total_size = context.total_size.saturating_add(candidate.size_bytes);
        target.items.push(KuduSystemCleanItem {
            id: OperationId::new().to_string(),
            subcategory: subcategory.clone(),
            path: candidate.path.to_string_lossy().into_owned(),
            size_bytes: candidate.size_bytes,
            modified_unix_ms: candidate.modified_unix_ms,
            recency_cutoff_unix_ms: system_time_unix_ms(&context.cutoff),
            bypass_recency_cutoff: false,
            selected: !optional_cache_reset,
        });
    }
    Ok(Some(target))
}

fn steam_scan_checkpoint(
    path: &Path,
    cancellation: &CancellationToken,
    context: &mut ScanContext<'_>,
) -> Result<(), String> {
    if context.checkpoint(path) {
        Ok(())
    } else if cancellation.is_cancelled() {
        Err("Kudu Steam 缓存扫描已取消。".to_owned())
    } else {
        Err("Kudu Steam 扫描达到 250,000 个目录项或 120 秒安全上限。".to_owned())
    }
}

fn modified_unix_ms(metadata: &std::fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or_default()
}

fn system_time_unix_ms(value: &SystemTime) -> u64 {
    value
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

fn system_time_from_unix_ms(value: u64) -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_millis(value))
        .unwrap_or(UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::{
        collect_root, is_kudu_browser_process, modified_unix_ms,
        recycle_candidate_with_extra_validation, resolve_system_path, system_time_from_unix_ms,
        system_time_unix_ms, validate_recycle_candidate, AppCleanerRules, AppFileMatch,
        BrowserCacheRules, Candidate, CleanupRetryRun, GamingCacheRules, GpuCacheRules,
        KuduSystemCleanSession, MiscRules, ScanContext, SteamRules, SystemRules,
        WindowsKuduSystemCleaner, APP_CLEANER_RULES, BROWSER_CACHE_RULES, GAMING_CACHE_RULES,
        GPU_CACHE_RULES, MAX_STEAM_METADATA_BYTES, STEAM_RULES, SYSTEM_RULES,
    };
    use crate::downloads_review::FileIdentity;
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_system_cleaner::{
        KuduSystemCleanItem, KuduSystemCleanScanResult, KuduSystemCleanTargetResult,
        KuduSystemCleanerProvider,
    };
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "antidefender-kudu-cleaner-test-{}",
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
    fn browser_force_close_allowlist_matches_upstream_and_excludes_other_processes() {
        for name in [
            "chrome.exe",
            "msedge.exe",
            "brave.exe",
            "vivaldi.exe",
            "opera.exe",
            "firefox.exe",
            "arc.exe",
            "chromium.exe",
            "thorium.exe",
            "supermium.exe",
            "helium.exe",
            "cromite.exe",
            "CatsXP.exe",
            "librewolf.exe",
            "waterfox.exe",
            "floorp.exe",
            "zen.exe",
        ] {
            assert!(is_kudu_browser_process(name));
        }
        assert!(is_kudu_browser_process("CHROME.EXE"));
        assert!(!is_kudu_browser_process("taskmgr.exe"));
        assert!(!is_kudu_browser_process("antiDefender.exe"));
    }

    #[test]
    fn cleanup_retry_cache_deduplicates_ids_and_requires_the_current_scan() {
        let cleaner = WindowsKuduSystemCleaner::default();
        let item = KuduSystemCleanItem {
            id: "candidate-1".to_owned(),
            subcategory: "System cache".to_owned(),
            path: "C:\\Temp\\cache.tmp".to_owned(),
            size_bytes: 10,
            modified_unix_ms: 1,
            recency_cutoff_unix_ms: 0,
            bypass_recency_cutoff: false,
            selected: true,
        };
        let scan_id = "scan-current".to_owned();
        *cleaner.scan.lock().unwrap() = Some(KuduSystemCleanSession {
            result: KuduSystemCleanScanResult {
                scan_id: scan_id.clone(),
                targets: vec![KuduSystemCleanTargetResult {
                    subcategory: "System cache".to_owned(),
                    optional_cache_reset: false,
                    items: vec![item],
                    total_size_bytes: 10,
                }],
                ..KuduSystemCleanScanResult::default()
            },
            identities: HashMap::from([(
                "candidate-1".to_owned(),
                FileIdentity {
                    volume: 1,
                    index: 2,
                    links: 1,
                    size: 10,
                    modified: 1,
                    created: 1,
                },
            )]),
        });

        let receipt_id = "123e4567-e89b-12d3-a456-426614174000";
        cleaner.cache_failed_cleanup_receipt(
            receipt_id,
            &scan_id,
            &[
                "candidate-1".to_owned(),
                "candidate-1".to_owned(),
                "unknown".to_owned(),
            ],
        );
        assert_eq!(cleaner.cleanup_receipt_retryable_count(receipt_id), 1);
        assert!(cleaner.retry_cleanup_receipt(receipt_id, false).is_err());

        cleaner
            .scan
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .result
            .scan_id = "scan-next".to_owned();
        assert_eq!(cleaner.cleanup_receipt_retryable_count(receipt_id), 0);
        cleaner.clear_cleanup_receipt_retries();
        assert_eq!(cleaner.cleanup_receipt_retryable_count(receipt_id), 0);

        cleaner.retry_runs.lock().unwrap().insert(
            receipt_id.to_owned(),
            CleanupRetryRun {
                scan_id: "scan-next".to_owned(),
                ids: vec!["candidate-1".to_owned()],
                expires_at: Instant::now() - Duration::from_secs(1),
            },
        );
        assert_eq!(cleaner.cleanup_receipt_retryable_count(receipt_id), 0);
    }

    #[test]
    fn cleanup_elevation_flag_requires_explicit_access_denied_code() {
        let denied = super::RecycleCandidateError::from_io(
            "cleanup failed",
            std::io::Error::from_raw_os_error(5),
        );
        assert!(denied.needs_elevation);

        let sharing_violation = super::RecycleCandidateError::from_io(
            "cleanup failed",
            std::io::Error::from_raw_os_error(32),
        );
        assert!(!sharing_violation.needs_elevation);

        let ordinary_failure = super::RecycleCandidateError::new("stale candidate");
        assert!(!ordinary_failure.needs_elevation);
    }

    #[test]
    fn extra_revalidation_runs_after_claim_and_restores_a_rejected_candidate() {
        let directory = TestDirectory::new();
        let path = directory.0.join("cache");
        fs::create_dir(&path).expect("create cache candidate");
        fs::write(path.join("stale.bin"), b"stale!").expect("write cache candidate");
        let metadata = fs::metadata(&path).expect("read cache metadata");
        let identity = FileIdentity::from_path(&path, false).expect("capture identity");
        let item = KuduSystemCleanItem {
            id: "candidate-1".to_owned(),
            subcategory: "AppData Local".to_owned(),
            path: path.to_string_lossy().into_owned(),
            size_bytes: 6,
            modified_unix_ms: system_time_unix_ms(&metadata.modified().unwrap()),
            recency_cutoff_unix_ms: u64::MAX,
            bypass_recency_cutoff: false,
            selected: true,
        };
        let cutoff = SystemTime::now() + Duration::from_secs(60);
        let validation_count = std::cell::Cell::new(0);

        let result = recycle_candidate_with_extra_validation(
            &path,
            &item,
            &identity,
            &[],
            cutoff,
            |candidate| {
                let count = validation_count.get() + 1;
                validation_count.set(count);
                if count == 1 {
                    assert_eq!(candidate, path.as_path());
                    Ok(())
                } else {
                    assert!(candidate
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with(".AntiDefender-Kudu-"));
                    Err("candidate changed after claim".to_owned())
                }
            },
        );

        let error = result.expect_err("post-claim rejection is reported");
        assert!(!error.needs_elevation);
        assert!(error.message.contains("candidate changed after claim"));
        assert_eq!(validation_count.get(), 2);
        assert!(path.is_dir(), "rejected candidate is restored to its path");
        assert!(!directory.0.join(".AntiDefender-Kudu-candidate-1").exists());
    }

    #[test]
    fn embeds_and_parses_upstream_windows_system_clean_rules() {
        let rules: SystemRules = serde_json::from_str(SYSTEM_RULES).unwrap();
        assert!(rules.clean_targets.len() >= 40);
        assert!(rules.clean_targets.iter().all(|target| !target
            .path
            .eq_ignore_ascii_case("${SYSTEMDRIVE}/Windows.old")));
        assert!(rules
            .clean_targets
            .iter()
            .any(|target| target.subcategory == "User Temp Files"
                && target.path.contains("LOCALAPPDATA")));
        assert!(
            rules
                .clean_targets
                .iter()
                .filter(|target| target.cleanup_action.is_some())
                .count()
                >= 2
        );
        assert!(rules
            .clean_targets
            .iter()
            .any(|target| target.subcategory == "Prefetch Data" && target.cache_reset));
        assert!(rules
            .clean_targets
            .iter()
            .any(|target| { target.subcategory == "User Temp Files" && !target.cache_reset }));
        let misc: MiscRules = serde_json::from_str(super::MISC_RULES).unwrap();
        assert!(misc
            .protected_event_logs
            .contains(&"security.evtx".to_owned()));
    }

    #[test]
    fn embeds_supported_windows_browser_cache_rules_without_sensitive_browser_data() {
        let rules: BrowserCacheRules = serde_json::from_str(BROWSER_CACHE_RULES).unwrap();
        assert_eq!(rules.chromium.len(), 13);
        assert_eq!(rules.chromium_cache_dirs.profile.len(), 7);
        assert_eq!(rules.chromium_cache_dirs.shared.len(), 7);
        assert!(rules.chromium.iter().any(|browser| {
            browser.key == "chrome" && browser.base.contains("Google/Chrome/User Data")
        }));
        assert_eq!(rules.firefox_forks.len(), 4);
        assert!(rules.firefox_forks.iter().any(|fork| {
            fork.key.as_deref() == Some("zen") && fork.cache.contains("Zen/Profiles")
        }));
        assert!(!rules.chromium_cache_dirs.profile.iter().any(|cache| {
            ["Cookies", "History", "Login Data", "Bookmarks"]
                .iter()
                .any(|sensitive| cache.dir.eq_ignore_ascii_case(sensitive))
        }));
    }

    #[test]
    fn chromium_profile_discovery_is_limited_to_default_and_direct_profile_directories() {
        let temp = TestDirectory::new();
        fs::create_dir_all(temp.0.join("Default")).unwrap();
        fs::create_dir_all(temp.0.join("Profile 1")).unwrap();
        fs::create_dir_all(temp.0.join("Profile 2").join("Nested")).unwrap();
        fs::create_dir_all(temp.0.join("System Profile")).unwrap();
        fs::write(temp.0.join("Profile 3"), "not a directory").unwrap();
        let profiles = super::browser_profiles(&temp.0, &CancellationToken::default()).unwrap();
        assert_eq!(
            profiles,
            [
                Some("Default".to_owned()),
                Some("Profile 1".to_owned()),
                Some("Profile 2".to_owned())
            ]
        );
    }

    #[test]
    fn firefox_profile_discovery_accepts_direct_profile_names_without_following_files() {
        let temp = TestDirectory::new();
        fs::create_dir_all(temp.0.join("abcd.default-release")).unwrap();
        fs::create_dir_all(temp.0.join("work").join("nested")).unwrap();
        fs::write(temp.0.join("profiles.ini"), "[Profile0]").unwrap();
        let profiles =
            super::firefox_profile_directories(&temp.0, &CancellationToken::default()).unwrap();
        assert_eq!(profiles, ["abcd.default-release", "work"]);
    }

    #[test]
    fn browser_cache_targets_reject_absolute_and_parent_relative_rule_paths() {
        let temp = TestDirectory::new();
        let cache = temp.0.join("Default").join("Cache");
        fs::create_dir_all(&cache).unwrap();
        let mut targets = Vec::new();
        let rule = super::BrowserCacheDirectory {
            dir: "Cache".to_owned(),
            label: "Cache".to_owned(),
        };
        super::push_browser_cache_target(
            &mut targets,
            "Chrome",
            Some("Default"),
            &rule,
            &temp.0,
            &[],
        )
        .unwrap();
        assert_eq!(targets.len(), 1);
        for invalid in ["..\\outside", "C:\\outside", ""] {
            let invalid_rule = super::BrowserCacheDirectory {
                dir: invalid.to_owned(),
                label: "invalid".to_owned(),
            };
            assert!(super::push_browser_cache_target(
                &mut targets,
                "Chrome",
                None,
                &invalid_rule,
                &temp.0,
                &[]
            )
            .is_err());
        }
    }

    #[test]
    fn embeds_gpu_shader_cache_rules_as_optional_local_only_resets() {
        let rules: GpuCacheRules = serde_json::from_str(GPU_CACHE_RULES).unwrap();
        assert_eq!(rules.apps.len(), 5);
        assert!(rules.apps.iter().all(|app| app.cache_reset));
        assert!(rules
            .apps
            .iter()
            .any(|app| app.name == "NVIDIA Shader Cache"
                && app.paths.iter().any(|path| path.contains("${PROGRAMDATA}"))));
        assert!(rules
            .apps
            .iter()
            .flat_map(|app| &app.paths)
            .any(|path| { path.contains("${HOME}") && resolve_system_path(path).is_ok() }));
    }

    #[test]
    fn embeds_launcher_cache_rules_and_preserves_minimum_age_and_opt_in_flags() {
        let rules: GamingCacheRules = serde_json::from_str(GAMING_CACHE_RULES).unwrap();
        assert!(rules.apps.len() >= 15);
        assert!(rules.apps.iter().any(|app| {
            app.name == "Epic Games Launcher Web Cache" && app.min_age_days == Some(7)
        }));
        assert!(rules.apps.iter().any(|app| app.id == "steam-shader-cache"
            && app.name == "Steam Shader Pre-Cache"
            && app.cache_reset));
        assert!(rules
            .apps
            .iter()
            .any(|app| app.name == "Steam Launcher" && !app.cache_reset));
    }

    #[test]
    fn embeds_supported_app_cleaner_rules_and_lists_advanced_rules_as_unsupported() {
        let rules: AppCleanerRules = serde_json::from_str(APP_CLEANER_RULES).unwrap();
        assert_eq!(rules.apps.len(), 152);
        assert!(rules.unsupported_targets.is_empty());
        assert!(rules.apps.iter().any(|app| {
            app.id == "jetbrains"
                && app.child_subdir.as_deref() == Some("caches")
                && !app.cache_reset
        }));
        assert!(rules.apps.iter().any(|app| {
            app.id == "claude-logs" && app.min_age_days == Some(7) && !app.cache_reset
        }));
        assert!(rules.apps.iter().all(|app| {
            !app.paths.is_empty()
                && app.paths.iter().all(|path| !path.trim().is_empty())
                && !app.id.is_empty()
                && !app.name.is_empty()
        }));
        assert!(rules.apps.iter().any(|app| {
            app.id == "webview2"
                && app.recursive_match.as_ref().is_some_and(|rule| {
                    rule.anchor == "EBWebView"
                        && rule
                            .anchor_paths
                            .as_ref()
                            .is_some_and(|paths| !paths.is_empty())
                })
        }));
        assert!(rules.apps.iter().any(|app| {
            app.id == "electron-updater-artifacts"
                && app.file_match.as_ref().is_some_and(|rule| {
                    rule.min_age_days == 14 && rule.child_dir_suffix.as_deref() == Some("-updater")
                })
        }));
        let mut actions: Vec<_> = rules
            .apps
            .iter()
            .filter_map(|app| app.cleanup_action.as_deref())
            .collect();
        actions.sort_unstable();
        assert_eq!(actions, ["docker-build-prune", "pnpm-prune", "uv-prune"]);
    }

    #[test]
    fn recursive_app_cache_match_only_returns_named_targets_beneath_anchor() {
        let temp = TestDirectory::new();
        let anchor = temp.0.join("Partitions");
        let cache = anchor.join("Profile").join("Cache");
        let storage = anchor.join("Profile").join("IndexedDB");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&storage).unwrap();
        let rule = super::RecursiveAppMatch {
            anchor: "Partitions".to_owned(),
            targets: vec!["Cache".to_owned()],
            excluded_ancestors: vec!["IndexedDB".to_owned()],
            max_depth: Some(8),
            anchor_paths: None,
        };
        let cancellation = CancellationToken::default();
        let mut context = ScanContext::default();

        let resolved =
            super::resolve_recursive_app_targets(&anchor, &rule, &[], &cancellation, &mut context)
                .unwrap();

        assert_eq!(resolved, vec![cache]);
    }

    #[test]
    fn recursive_app_anchor_wildcards_are_bounded_and_do_not_follow_links() {
        let temp = TestDirectory::new();
        let anchor = temp
            .0
            .join("Zoom")
            .join("data")
            .join("WebviewCacheX64")
            .join("123")
            .join("EBWebView");
        let cache = anchor.join("Default").join("Cache");
        fs::create_dir_all(&cache).unwrap();
        let rule = super::RecursiveAppMatch {
            anchor: "EBWebView".to_owned(),
            targets: vec!["Cache".to_owned()],
            excluded_ancestors: Vec::new(),
            max_depth: Some(12),
            anchor_paths: Some(vec!["Zoom/data/WebviewCacheX64/*/EBWebView".to_owned()]),
        };
        let cancellation = CancellationToken::default();
        let mut context = ScanContext::default();

        let resolved =
            super::resolve_recursive_app_targets(&temp.0, &rule, &[], &cancellation, &mut context)
                .unwrap();

        assert_eq!(resolved, vec![cache]);
    }

    #[test]
    fn app_file_match_selects_only_stale_allowlisted_root_files_without_pending_updates() {
        let temp = TestDirectory::new();
        let pending = temp.0.join("blocked-updater");
        let eligible = temp.0.join("release-updater");
        fs::create_dir_all(&pending).unwrap();
        fs::create_dir_all(&eligible).unwrap();
        fs::write(pending.join("installer.exe"), b"blocked").unwrap();
        fs::write(pending.join("pending"), b"pending marker").unwrap();
        let eligible_file = eligible.join("installer.exe");
        fs::write(&eligible_file, b"eligible installer").unwrap();
        fs::write(eligible.join("unlisted.exe"), b"unlisted").unwrap();
        let nested = eligible.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("installer.exe"), b"nested").unwrap();
        let old = SystemTime::now() - Duration::from_secs(20 * 86_400);
        for path in [pending.join("installer.exe"), eligible_file.clone()] {
            fs::OpenOptions::new()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let rule = AppFileMatch {
            names: vec!["installer.exe".to_owned(), "current.blockmap".to_owned()],
            child_dir_suffix: Some("-updater".to_owned()),
            min_age_days: 14,
            skip_if_child_exists: vec!["pending".to_owned()],
        };
        let cancellation = CancellationToken::default();
        let mut context = ScanContext {
            cutoff: SystemTime::now() - Duration::from_secs(14 * 86_400),
            ..ScanContext::default()
        };

        let candidates =
            super::scan_app_matching_files(&temp.0, &rule, &[], &cancellation, &mut context)
                .unwrap();

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].path, eligible_file);
    }

    #[test]
    fn parses_steam_library_paths_and_escapes_from_vdf() {
        let pairs = super::parse_vdf_quoted_pairs(
            r#""libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" } "1" { "path" "D:\\Games\\Steam Library" } }"#,
        );
        let paths: Vec<_> = pairs
            .into_iter()
            .filter(|(key, _)| key == "path")
            .map(|(_, value)| value)
            .collect();
        assert_eq!(
            paths,
            [
                r"C:\Program Files (x86)\Steam".to_owned(),
                r"D:\Games\Steam Library".to_owned()
            ]
        );
    }

    #[test]
    fn discovers_vdf_libraries_and_honors_excluded_steamapps_roots() {
        let temp = TestDirectory::new();
        let primary = temp.0.join("primary");
        let secondary = temp.0.join("secondary");
        let primary_apps = primary.join("steamapps");
        fs::create_dir_all(&primary_apps).unwrap();
        fs::create_dir_all(secondary.join("steamapps")).unwrap();
        let encoded_path = secondary.to_string_lossy().replace('\\', "\\\\");
        fs::write(
            primary_apps.join("libraryfolders.vdf"),
            format!("\"libraryfolders\" {{ \"0\" {{ \"path\" \"{encoded_path}\" }} }}"),
        )
        .unwrap();
        let rules = SteamRules {
            libraries: vec![primary.to_string_lossy().into_owned()],
            redist_patterns: Vec::new(),
        };

        let libraries = super::steam_library_paths(&rules, &[]);
        assert_eq!(libraries.len(), 2);
        let exclusions = vec![secondary.join("steamapps").to_string_lossy().into_owned()];
        let excluded_libraries = super::steam_library_paths(&rules, &exclusions);
        assert_eq!(excluded_libraries.len(), 1);
        assert!(excluded_libraries[0].ends_with("primary"));
    }

    #[test]
    fn parses_bounded_steam_game_manifest_names() {
        let temp = TestDirectory::new();
        let steamapps = temp.0.join("steamapps");
        fs::create_dir_all(&steamapps).unwrap();
        fs::write(
            steamapps.join("appmanifest_440.acf"),
            "\"AppState\" { \"appid\" \"440\" \"name\" \"Team Fortress 2\" }",
        )
        .unwrap();
        fs::write(
            steamapps.join("appmanifest_441.acf"),
            "\"AppState\" { \"appid\" \"999\" \"name\" \"Wrong ID\" }",
        )
        .unwrap();

        let names = super::steam_app_names(
            &steamapps,
            &[],
            &CancellationToken::default(),
            &mut ScanContext::default(),
        )
        .unwrap();

        assert_eq!(
            names.get("440").map(String::as_str),
            Some("Team Fortress 2")
        );
        assert!(!names.contains_key("441"));
    }

    #[test]
    fn steam_redist_patterns_reject_absolute_and_parent_paths() {
        assert!(super::safe_steam_redist_pattern(
            "WindowsNoEditor/Engine/Extras/Redist"
        ));
        assert!(!super::safe_steam_redist_pattern("../Windows/Temp"));
        assert!(!super::safe_steam_redist_pattern(r"C:\\Windows"));
        assert!(!super::safe_steam_redist_pattern(r"C:Windows"));
    }

    #[test]
    fn steam_metadata_read_is_bounded() {
        let temp = TestDirectory::new();
        let metadata = temp.0.join("large.acf");
        fs::write(&metadata, vec![b'a'; MAX_STEAM_METADATA_BYTES as usize + 1]).unwrap();

        assert!(super::read_steam_metadata(&metadata).is_err());
    }

    #[test]
    fn parses_steam_libraries_and_known_redist_patterns() {
        let rules: SteamRules = serde_json::from_str(STEAM_RULES).unwrap();
        assert!(rules.libraries.len() >= 5);
        assert!(rules
            .redist_patterns
            .iter()
            .any(|pattern| pattern == "WindowsNoEditor/Engine/Extras/Redist"));
        assert!(rules
            .redist_patterns
            .iter()
            .all(|pattern| super::safe_steam_redist_pattern(pattern)));
    }

    #[test]
    fn steam_shader_cache_candidates_are_opt_in_but_redist_candidates_are_selected() {
        let candidate = Candidate {
            path: PathBuf::from(r"C:\Steam\steamapps\shadercache\440"),
            size_bytes: 2048,
            modified_unix_ms: 1,
        };
        let mut context = ScanContext::default();
        let shader = super::target_from_candidates(
            "Team Fortress 2 — Steam Shader Cache".to_owned(),
            true,
            vec![candidate.clone()],
            &mut context,
        )
        .unwrap()
        .unwrap();
        let redist = super::target_from_candidates(
            "Team Fortress 2 — Steam Redistributables".to_owned(),
            false,
            vec![candidate],
            &mut context,
        )
        .unwrap()
        .unwrap();

        assert!(shader.optional_cache_reset);
        assert!(!shader.items[0].selected);
        assert!(!redist.optional_cache_reset);
        assert!(redist.items[0].selected);
    }

    #[test]
    fn system_path_expansion_rejects_unresolved_variables_and_relative_paths() {
        assert!(resolve_system_path("${UNKNOWN}\\Temp").is_err());
        assert!(resolve_system_path("relative\\Temp").is_err());
    }

    #[test]
    fn recency_cutoff_round_trips_without_weakening_minimum_age() {
        let strict = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let later_execution_cutoff = strict + Duration::from_secs(60);
        let stored = system_time_from_unix_ms(system_time_unix_ms(&strict));
        assert_eq!(stored, strict);
        assert_eq!(stored.min(later_execution_cutoff), strict);
    }

    #[test]
    fn recycle_validation_keeps_the_rule_specific_minimum_age() {
        let temp = TestDirectory::new();
        let path = temp.0.join("launcher-cache.tmp");
        fs::write(&path, b"cache").unwrap();
        let modified = SystemTime::now() - Duration::from_secs(2 * 86_400);
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let metadata = fs::symlink_metadata(&path).unwrap();

        let result = validate_recycle_candidate(
            &path,
            metadata.len(),
            modified_unix_ms(&metadata),
            &[],
            SystemTime::now() - Duration::from_secs(7 * 86_400),
        );

        assert!(result.is_err());
    }

    #[test]
    fn scan_keeps_recent_children_out_of_candidates_and_does_not_collapse_parent() {
        let temp = TestDirectory::new();
        let old_path = temp.0.join("old.tmp");
        let recent_path = temp.0.join("recent.tmp");
        fs::write(&old_path, b"old").unwrap();
        fs::write(&recent_path, b"new").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&old_path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(180))
            .unwrap();
        let cutoff = SystemTime::now() - Duration::from_secs(60);
        let mut context = ScanContext {
            cutoff,
            ..ScanContext::default()
        };

        let candidates = collect_root(&temp.0, &[], &mut context).unwrap();

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].path, old_path);
        assert_eq!(candidates[0].size_bytes, 3);
    }

    #[test]
    fn scan_collapses_a_complete_old_directory_into_one_candidate() {
        let temp = TestDirectory::new();
        let nested = temp.0.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("a.tmp"), b"1234").unwrap();
        fs::write(nested.join("b.tmp"), b"567").unwrap();
        let old = SystemTime::now() - Duration::from_secs(180);
        for path in [nested.join("a.tmp"), nested.join("b.tmp")] {
            fs::OpenOptions::new()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let cutoff = SystemTime::now() - Duration::from_secs(60);
        let mut context = ScanContext {
            cutoff,
            ..ScanContext::default()
        };

        let candidates = collect_root(&nested, &[], &mut context).unwrap();

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].path, nested);
        assert_eq!(candidates[0].size_bytes, 7);
    }

    #[test]
    fn recycle_revalidation_rejects_recent_files_and_excluded_paths() {
        let temp = TestDirectory::new();
        let path = temp.0.join("recent.tmp");
        fs::write(&path, b"new").unwrap();
        let metadata = fs::symlink_metadata(&path).unwrap();
        let cutoff = SystemTime::now() - Duration::from_secs(60);
        assert!(validate_recycle_candidate(
            &path,
            metadata.len(),
            modified_unix_ms(&metadata),
            &[],
            cutoff
        )
        .is_err());
        let cutoff = SystemTime::now() + Duration::from_secs(60);
        assert!(validate_recycle_candidate(
            &path,
            metadata.len(),
            modified_unix_ms(&metadata),
            &[path.to_string_lossy().into_owned()],
            cutoff
        )
        .is_err());
    }
}
