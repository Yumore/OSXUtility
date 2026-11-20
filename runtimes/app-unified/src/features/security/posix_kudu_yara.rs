use app_core::cancellation::CancellationToken;
use app_core::kudu_malware_rules::{
    compile_rule_sources_with_fallback, validate_rule_bundle, KuduMalwareRuleBundle,
    KuduMalwareRuleCompileSummary, KuduMalwareRuleFile, KuduMalwareRuleUpdatePhase,
    KuduMalwareRuleUpdateProgress, KuduMalwareRuleUpdateResult, MAX_RULE_BUNDLE_BYTES,
    MAX_RULE_COUNT, MAX_RULE_FILE_BYTES,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub(super) struct PosixKuduScanRoot {
    pub(super) path: PathBuf,
    pub(super) max_depth: usize,
    pub(super) max_files: usize,
}
use yara_x::{Compiler, Rules, Scanner};

const RULES_URL: &str = "https://cloud.usekudu.com/api/yara-rules";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_COMPILED_RULE_BYTES: u64 = 512 * 1024 * 1024;
pub(super) const MAX_SCAN_FILE_BYTES: u64 = 50 * 1024 * 1024;
pub(super) const MAX_SCAN_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
pub(super) const MAX_SCAN_FILES: usize = 20_000;
pub(super) const MAX_SCAN_DIRECTORIES: usize = 100_000;
pub(super) const MAX_FINDINGS: usize = 500;
pub(super) const MAX_SCAN_DURATION: Duration = Duration::from_secs(30 * 60);
const PER_FILE_TIMEOUT: Duration = Duration::from_secs(5);
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".svn",
    "__pycache__",
    ".vscode",
    "windows",
    "microsoft.net",
    "windowsapps",
    "package cache",
    "assembly",
    "installer",
];
static NEXT_STAGE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct KuduYaraFinding {
    pub path: String,
    pub file_size: u64,
    pub scan_sha256: String,
    pub detection_name: String,
    pub source: KuduYaraFindingSource,
    pub severity: app_core::malware_actions::MalwareSeverity,
    pub details: String,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduYaraFindingSource {
    Signature,
    Heuristic,
}

#[derive(Clone, Debug, Default)]
pub struct KuduYaraScanOutcome {
    pub findings: Vec<KuduYaraFinding>,
    pub discovered_paths: Vec<PathBuf>,
    pub rules_version: Option<String>,
    pub rules_error: Option<String>,
    pub rules_compile_summary: Option<KuduMalwareRuleCompileSummary>,
    pub rules_partial: bool,
    pub files_scanned: usize,
    pub discovery_incomplete: bool,
    pub incomplete: bool,
}

pub struct PosixKuduYara {
    user_data_directory: Result<PathBuf, String>,
}

impl PosixKuduYara {
    pub fn new(user_data_directory: Result<PathBuf, String>) -> Self {
        Self {
            user_data_directory,
        }
    }

    pub fn update_rule_cache(
        &self,
        cancellation: &CancellationToken,
        report_progress: &mut dyn FnMut(KuduMalwareRuleUpdateProgress),
    ) -> Result<KuduMalwareRuleUpdateResult, String> {
        self.update_rule_cache_inner(cancellation, report_progress)
            .map_err(|error| {
                if error.starts_with("posix_kudu_yara_") {
                    error
                } else {
                    format!("posix_kudu_yara_update_failed:{error}")
                }
            })
    }

    fn update_rule_cache_inner(
        &self,
        cancellation: &CancellationToken,
        report_progress: &mut dyn FnMut(KuduMalwareRuleUpdateProgress),
    ) -> Result<KuduMalwareRuleUpdateResult, String> {
        let user_data_directory = self.user_data_directory()?;
        let current = self
            .load_active_cache(&user_data_directory)
            .ok()
            .map(|cache| cache.manifest);
        report_rule_progress(
            report_progress,
            KuduMalwareRuleUpdatePhase::Downloading,
            0,
            1,
            "posix_kudu_yara_update_downloading",
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("创建 Kudu YARA 下载运行时失败：{error}"))?;
        let response = runtime.block_on(download_bundle(
            current.as_ref().map(|metadata| metadata.version.as_str()),
            cancellation,
        ))?;
        check_cancelled(cancellation)?;
        let bundle = match response {
            DownloadedBundle::NotModified => {
                let cache = current.ok_or_else(|| {
                    "Kudu 服务器返回 304，但本机没有可用的已验证规则缓存。".to_owned()
                })?;
                report_rule_progress(
                    report_progress,
                    KuduMalwareRuleUpdatePhase::Validating,
                    1,
                    1,
                    "posix_kudu_yara_update_current",
                );
                return Ok(KuduMalwareRuleUpdateResult {
                    version: cache.version.clone(),
                    updated_at: cache.updated_at.clone(),
                    rules_count: cache.rules_count,
                    sha256: cache.sha256.clone(),
                    changed: false,
                    previous_version: Some(cache.version),
                    compilation: cache.compilation,
                });
            }
            DownloadedBundle::Body(body) => {
                let value: Value = serde_json::from_slice(&body)
                    .map_err(|_| "Kudu YARA bundle JSON 无法解析。".to_owned())?;
                validate_rule_bundle(&value)?
            }
        };
        check_cancelled(cancellation)?;
        report_rule_progress(
            report_progress,
            KuduMalwareRuleUpdatePhase::Validating,
            1,
            1,
            "posix_kudu_yara_update_validated",
        );

        let (compiled, compiled_rule_count, compilation) =
            compile_platform_rules(&bundle, cancellation)?;
        check_cancelled(cancellation)?;
        report_rule_progress(
            report_progress,
            KuduMalwareRuleUpdatePhase::Compiling,
            1,
            1,
            "posix_kudu_yara_update_compiled",
        );

        let mut stage = CacheStage::create(&user_data_directory)?;
        write_cache_stage(
            stage.path(),
            &bundle,
            &compiled,
            compiled_rule_count,
            compilation.clone(),
        )?;
        check_cancelled(cancellation)?;
        report_rule_progress(
            report_progress,
            KuduMalwareRuleUpdatePhase::Activating,
            0,
            1,
            "posix_kudu_yara_update_activating",
        );
        let _lock = CacheLock::acquire(&user_data_directory, true)?;
        recover_cache_locked(&user_data_directory)?;
        let latest = self
            .load_active_cache_unlocked(&user_data_directory)
            .ok()
            .map(|cache| cache.manifest);
        if latest.as_ref().is_some_and(|cache| {
            cache.sha256.eq_ignore_ascii_case(&bundle.sha256)
                && cache.version == bundle.version
                && cache.updated_at == bundle.updated_at
                && cache.compilation.as_ref() == Some(&compilation)
        }) {
            return Ok(KuduMalwareRuleUpdateResult {
                version: bundle.version,
                updated_at: bundle.updated_at,
                rules_count: bundle.rules.len(),
                sha256: bundle.sha256,
                changed: false,
                previous_version: latest.map(|cache| cache.version),
                compilation: Some(compilation),
            });
        }
        check_cancelled(cancellation)?;
        activate_stage(&mut stage, &user_data_directory, latest.is_some())?;
        sync_directory(&user_data_directory)?;
        report_rule_progress(
            report_progress,
            KuduMalwareRuleUpdatePhase::Activating,
            1,
            1,
            "posix_kudu_yara_update_activated",
        );
        let changed = current
            .as_ref()
            .is_none_or(|metadata| !metadata.sha256.eq_ignore_ascii_case(&bundle.sha256));
        let previous_version = current.map(|metadata| metadata.version);
        Ok(KuduMalwareRuleUpdateResult {
            version: bundle.version,
            updated_at: bundle.updated_at,
            rules_count: bundle.rules.len(),
            sha256: bundle.sha256,
            changed,
            previous_version,
            compilation: Some(compilation),
        })
    }

    pub fn scan(
        &self,
        roots: &[PosixKuduScanRoot],
        exclusions: &[String],
        trusted_roots: &[app_core::malware_scan_core::TrustedRoot],
        cancellation: &CancellationToken,
        mut report_progress: impl FnMut(&str, usize, usize),
    ) -> Result<KuduYaraScanOutcome, String> {
        let user_data_directory = self.user_data_directory()?;
        let files = discover_files(roots, &user_data_directory, exclusions, cancellation)?;
        let cache = self.load_active_cache(&user_data_directory);
        let mut outcome = KuduYaraScanOutcome {
            rules_version: cache
                .as_ref()
                .ok()
                .map(|cache| cache.manifest.version.clone()),
            rules_error: cache.as_ref().err().cloned(),
            rules_compile_summary: cache
                .as_ref()
                .ok()
                .and_then(|cache| cache.manifest.compilation.clone()),
            rules_partial: cache
                .as_ref()
                .ok()
                .and_then(|cache| cache.manifest.compilation.as_ref())
                .is_some_and(KuduMalwareRuleCompileSummary::is_partial),
            incomplete: files.incomplete,
            discovery_incomplete: files.incomplete,
            ..KuduYaraScanOutcome::default()
        };
        outcome.incomplete |= outcome.rules_partial;
        let started = Instant::now();
        let mut total_bytes = 0_u64;
        let mut scanner = cache.as_ref().ok().map(|cache| {
            let mut scanner = Scanner::new(&cache.rules);
            scanner.set_timeout(PER_FILE_TIMEOUT);
            scanner
        });
        for (index, path) in files.paths.iter().enumerate() {
            if cancellation.is_cancelled() {
                return Err("Kudu YARA scan cancelled.".to_owned());
            }
            if started.elapsed() >= MAX_SCAN_DURATION || outcome.findings.len() >= MAX_FINDINGS {
                outcome.incomplete = true;
                break;
            }
            let double_extension = path
                .file_name()
                .is_some_and(|name| has_double_extension(&name.to_string_lossy()));
            let trusted_install_path = app_core::malware_scan_core::publisher_trust(
                &path.to_string_lossy(),
                trusted_roots,
            ) == app_core::malware_scan_core::PublisherTrust::Full;
            outcome.files_scanned = outcome.files_scanned.saturating_add(1);
            report_progress(&path.display().to_string(), index + 1, files.paths.len());
            if (scanner.is_none() || trusted_install_path) && !double_extension {
                continue;
            }
            let bytes = match read_scan_file(path) {
                Ok(bytes)
                    if total_bytes.saturating_add(bytes.len() as u64) <= MAX_SCAN_TOTAL_BYTES =>
                {
                    bytes
                }
                Ok(_) => {
                    outcome.incomplete = true;
                    continue;
                }
                Err(_) => {
                    outcome.incomplete = true;
                    continue;
                }
            };
            total_bytes = total_bytes.saturating_add(bytes.len() as u64);
            let mut signature_matched = false;
            if let Some(scanner) = scanner.as_mut().filter(|_| !trusted_install_path) {
                match scanner.scan(&bytes) {
                    Ok(results) => {
                        for rule in results.matching_rules() {
                            let fields = rule_fields(&rule);
                            if fields
                                .rule_name
                                .eq_ignore_ascii_case("susp_xored_url_in_exe")
                                || fields.filename_only
                            {
                                continue;
                            }
                            let advisory = fields.detection_name.to_ascii_lowercase();
                            let digest = Sha256::digest(&bytes);
                            outcome.findings.push(KuduYaraFinding {
                                path: path.display().to_string(),
                                file_size: bytes.len() as u64,
                                scan_sha256: hex_digest(&digest),
                                detection_name: fields.detection_name,
                                source: KuduYaraFindingSource::Signature,
                                severity: fields.severity,
                                details: fields.details,
                                selected: !(advisory.starts_with("susp.")
                                    || advisory.starts_with("susp_")
                                    || advisory.contains("vulndriver")),
                            });
                            signature_matched = true;
                            break;
                        }
                    }
                    Err(yara_x::ScanError::Timeout) => outcome.incomplete = true,
                    Err(_) => outcome.incomplete = true,
                }
            }
            if !signature_matched && double_extension {
                let digest = Sha256::digest(&bytes);
                let file_name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                outcome.findings.push(KuduYaraFinding {
                    path: path.display().to_string(),
                    file_size: bytes.len() as u64,
                    scan_sha256: hex_digest(&digest),
                    detection_name: "Suspicious.DoubleExtension".to_owned(),
                    source: KuduYaraFindingSource::Heuristic,
                    severity: app_core::malware_actions::MalwareSeverity::High,
                    details: format!(
                        "File uses double extension \"{file_name}\" to disguise its true executable nature"
                    ),
                    selected: true,
                });
            }
            if started.elapsed() >= MAX_SCAN_DURATION {
                outcome.incomplete = true;
                break;
            }
        }
        outcome.discovered_paths = files.paths;
        Ok(outcome)
    }

    fn user_data_directory(&self) -> Result<&Path, String> {
        self.user_data_directory.as_deref().map_err(Clone::clone)
    }

    fn load_active_cache(&self, user_data_directory: &Path) -> Result<ActiveCache, String> {
        let _lock = CacheLock::acquire(user_data_directory, true)?;
        recover_cache_locked(user_data_directory)?;
        match self.load_active_cache_unlocked(user_data_directory) {
            Ok(cache) => Ok(cache),
            Err(active_error) => {
                let previous = user_data_directory.join("yara-rules.previous");
                let Ok(cache) = self.load_cache_directory(&previous) else {
                    return Err(active_error);
                };
                let active = user_data_directory.join("yara-rules");
                let invalid = if path_exists(&active)? {
                    let invalid = user_data_directory.join(format!(
                        "yara-rules-invalid-{}-{}",
                        std::process::id(),
                        NEXT_STAGE_ID.fetch_add(1, Ordering::Relaxed)
                    ));
                    fs::rename(&active, &invalid)
                        .map_err(|error| format!("隔离损坏的 Kudu YARA 缓存失败：{error}"))?;
                    Some(invalid)
                } else {
                    None
                };
                fs::rename(&previous, &active)
                    .map_err(|error| format!("恢复先前有效的 Kudu YARA 缓存失败：{error}"))?;
                sync_directory(user_data_directory)?;
                if let Some(invalid) = invalid {
                    let _ = remove_cache_artifact(&invalid);
                    let _ = sync_directory(user_data_directory);
                }
                Ok(cache)
            }
        }
    }

    fn load_active_cache_unlocked(
        &self,
        user_data_directory: &Path,
    ) -> Result<ActiveCache, String> {
        let directory = user_data_directory.join("yara-rules");
        self.load_cache_directory(&directory)
    }

    fn load_cache_directory(&self, directory: &Path) -> Result<ActiveCache, String> {
        validate_directory(&directory)?;
        let manifest_path = directory.join("metadata.json");
        let manifest_bytes = read_bounded_regular_file(&manifest_path, MAX_MANIFEST_BYTES)?;
        let manifest: RuleCacheManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|_| "Kudu YARA 缓存元数据无法解析。".to_owned())?;
        if manifest
            .compilation
            .as_ref()
            .is_some_and(|summary| !summary.is_valid())
        {
            return Err("Kudu YARA 缓存编译摘要无效。".to_owned());
        }
        if manifest.engine_version != yara_x::VERSION || manifest.platform != platform_name() {
            return Err("Kudu YARA 缓存与当前 YARA-X 版本或平台不匹配。".to_owned());
        }
        if manifest.rules_count == 0 || manifest.rules_count > MAX_RULE_COUNT {
            return Err("Kudu YARA 缓存规则数量无效。".to_owned());
        }
        let mut rules = Vec::with_capacity(manifest.rules_count);
        let mut entries = Vec::new();
        for entry in
            fs::read_dir(&directory).map_err(|error| format!("读取 Kudu YARA 缓存失败：{error}"))?
        {
            if entries.len() >= MAX_RULE_COUNT + 8 {
                return Err("Kudu YARA 缓存目录条目数超过安全上限。".to_owned());
            }
            entries.push(entry.map_err(|error| format!("读取 Kudu YARA 缓存失败：{error}"))?);
        }
        entries.sort_by_key(|entry| entry.file_name());
        let mut total_source_bytes = 0usize;
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".yar") {
                continue;
            }
            if rules.len() >= MAX_RULE_COUNT {
                return Err("Kudu YARA 缓存规则数量超过上限。".to_owned());
            }
            let bytes = read_bounded_regular_file(&entry.path(), MAX_RULE_FILE_BYTES as u64)?;
            total_source_bytes = total_source_bytes
                .checked_add(bytes.len())
                .ok_or_else(|| "Kudu YARA 缓存大小溢出。".to_owned())?;
            if total_source_bytes > MAX_RULE_BUNDLE_BYTES {
                return Err("Kudu YARA 缓存超过 50 MiB 上限。".to_owned());
            }
            let content = String::from_utf8(bytes)
                .map_err(|_| "Kudu YARA 缓存包含非 UTF-8 规则文件。".to_owned())?;
            rules.push(KuduMalwareRuleFile {
                filename: name,
                content,
            });
        }
        let bundle_value = json!({
            "version": manifest.version,
            "updatedAt": manifest.updated_at,
            "sha256": manifest.sha256,
            "rules": rules,
        });
        let bundle = validate_rule_bundle(&bundle_value)?;
        if bundle.rules.len() != manifest.rules_count {
            return Err("Kudu YARA 缓存清单与规则文件数量不一致。".to_owned());
        }
        let applicable_source_count = bundle
            .rules
            .iter()
            .filter(|rule| !is_other_platform_rule(&rule.filename))
            .count();
        if manifest.compilation.as_ref().is_some_and(|summary| {
            summary.source_count != applicable_source_count || summary.compiled_source_count == 0
        }) {
            return Err("Kudu YARA 编译摘要与适用规则数量不匹配。".to_owned());
        }
        let compiled =
            read_bounded_regular_file(&directory.join("rules.yarc"), MAX_COMPILED_RULE_BYTES)?;
        let actual_compiled_hash = hex_digest(&Sha256::digest(&compiled));
        if !actual_compiled_hash.eq_ignore_ascii_case(&manifest.compiled_sha256) {
            return Err("Kudu YARA 编译缓存 SHA-256 校验失败。".to_owned());
        }
        let rules = Rules::deserialize(compiled)
            .map_err(|_| "Kudu YARA 编译缓存无法由当前引擎载入。".to_owned())?;
        if rules.iter().len() == 0 || rules.iter().len() != manifest.compiled_rule_count {
            return Err("Kudu YARA 编译规则数量与缓存清单不一致。".to_owned());
        }
        Ok(ActiveCache { manifest, rules })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RuleCacheManifest {
    version: String,
    updated_at: String,
    rules_count: usize,
    sha256: String,
    engine_version: String,
    platform: String,
    compiled_rule_count: usize,
    compiled_sha256: String,
    #[serde(default)]
    compilation: Option<KuduMalwareRuleCompileSummary>,
}

struct ActiveCache {
    manifest: RuleCacheManifest,
    rules: Rules,
}

enum DownloadedBundle {
    NotModified,
    Body(Vec<u8>),
}

struct RuleFields {
    rule_name: String,
    detection_name: String,
    severity: app_core::malware_actions::MalwareSeverity,
    details: String,
    filename_only: bool,
}

pub(super) struct Discovery {
    pub(super) paths: Vec<PathBuf>,
    pub(super) incomplete: bool,
}

struct CacheStage {
    path: PathBuf,
    active: bool,
}

impl CacheStage {
    fn create(user_data_directory: &Path) -> Result<Self, String> {
        for _ in 0..32 {
            let id = NEXT_STAGE_ID.fetch_add(1, Ordering::Relaxed);
            let path =
                user_data_directory.join(format!("yara-rules-stage-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    if let Err(error) =
                        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
                    {
                        let _ = fs::remove_dir(&path);
                        return Err(format!("设置 Kudu YARA 暂存目录权限失败：{error}"));
                    }
                    return Ok(Self { path, active: true });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("创建 Kudu YARA 暂存目录失败：{error}")),
            }
        }
        Err("无法分配唯一的 Kudu YARA 暂存目录。".to_owned())
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for CacheStage {
    fn drop(&mut self) {
        if self.active {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

struct CacheLock(File);

impl CacheLock {
    fn acquire(user_data_directory: &Path, exclusive: bool) -> Result<Self, String> {
        let path = user_data_directory.join("yara-rules.lock");
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
        let file = options
            .open(&path)
            .map_err(|error| format!("打开 Kudu YARA 缓存锁失败：{error}"))?;
        let metadata = file
            .metadata()
            .map_err(|error| format!("检查 Kudu YARA 缓存锁失败：{error}"))?;
        let uid = unsafe { libc::geteuid() };
        if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
            return Err("Kudu YARA 缓存锁权限或所有者无效。".to_owned());
        }
        let operation = if exclusive {
            libc::LOCK_EX
        } else {
            libc::LOCK_SH
        };
        if unsafe { libc::flock(file.as_raw_fd(), operation) } != 0 {
            return Err(format!(
                "锁定 Kudu YARA 缓存失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self(file))
    }
}

impl Drop for CacheLock {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.0.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

async fn download_bundle(
    current_version: Option<&str>,
    cancellation: &CancellationToken,
) -> Result<DownloadedBundle, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(DOWNLOAD_TIMEOUT)
        .build()
        .map_err(|error| format!("创建 Kudu YARA HTTPS 客户端失败：{error}"))?;
    let mut request = client
        .get(RULES_URL)
        .header(reqwest::header::ACCEPT, "application/json");
    if let Some(version) = current_version {
        request = request.header("X-Kudu-Rules-Version", version);
    }
    let mut response = tokio::select! {
        response = request.send() => response.map_err(|error| format!("下载 Kudu YARA bundle 失败：{error}"))?,
        _ = wait_cancelled(cancellation) => return Err("posix_kudu_yara_update_cancelled".to_owned()),
    };
    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(DownloadedBundle::NotModified);
    }
    if !response.status().is_success() {
        return Err(format!(
            "Kudu YARA bundle 下载返回 HTTP {}。",
            response.status()
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RULE_BUNDLE_BYTES as u64)
    {
        return Err("Kudu YARA bundle 超过 50 MiB 上限。".to_owned());
    }
    let mut body = Vec::new();
    loop {
        let chunk = tokio::select! {
            chunk = response.chunk() => chunk.map_err(|error| format!("读取 Kudu YARA bundle 失败：{error}"))?,
            _ = wait_cancelled(cancellation) => return Err("posix_kudu_yara_update_cancelled".to_owned()),
        };
        let Some(chunk) = chunk else { break };
        if body.len().saturating_add(chunk.len()) > MAX_RULE_BUNDLE_BYTES {
            return Err("Kudu YARA bundle 超过 50 MiB 上限。".to_owned());
        }
        body.extend_from_slice(&chunk);
    }
    if body.is_empty() {
        return Err("Kudu YARA bundle 为空。".to_owned());
    }
    Ok(DownloadedBundle::Body(body))
}

async fn wait_cancelled(cancellation: &CancellationToken) {
    while !cancellation.is_cancelled() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn compile_platform_rules(
    bundle: &KuduMalwareRuleBundle,
    cancellation: &CancellationToken,
) -> Result<(Vec<u8>, usize, KuduMalwareRuleCompileSummary), String> {
    let applicable = bundle
        .rules
        .iter()
        .filter(|rule| !is_other_platform_rule(&rule.filename))
        .collect::<Vec<_>>();
    if applicable.is_empty() {
        return Err("Kudu YARA bundle 不包含适用于当前 POSIX 平台的规则。".to_owned());
    }
    let (_, (compiled, rule_count), summary) = compile_rule_sources_with_fallback(
        &applicable,
        || check_cancelled(cancellation),
        compile_yara_x_sources,
    )?;
    Ok((compiled, rule_count, summary))
}

fn compile_yara_x_sources(sources: &[&KuduMalwareRuleFile]) -> Result<(Vec<u8>, usize), String> {
    let total_bytes = sources
        .iter()
        .try_fold(0usize, |total, source| {
            total.checked_add(source.content.len())
        })
        .ok_or_else(|| "Kudu YARA 规则内容大小溢出。".to_owned())?;
    let mut combined = String::new();
    combined
        .try_reserve(total_bytes.saturating_add(sources.len()))
        .map_err(|_| "为 Kudu YARA 规则分配内存失败。".to_owned())?;
    for source in sources {
        combined.push_str(&source.content);
        combined.push('\n');
    }
    let mut compiler = Compiler::new();
    compiler.enable_includes(false);
    compiler
        .add_source(combined.as_str())
        .map_err(|error| bounded_text(&error.to_string(), 800))?;
    let rules = compiler.build();
    let rule_count = rules.iter().len();
    if rule_count == 0 {
        return Err("Kudu YARA bundle 没有可编译的当前平台规则。".to_owned());
    }
    let compiled = rules
        .serialize()
        .map_err(|error| format!("序列化 Kudu YARA-X 规则失败：{error}"))?;
    if compiled.len() as u64 > MAX_COMPILED_RULE_BYTES {
        return Err("Kudu YARA-X 编译规则超过 512 MiB 上限。".to_owned());
    }
    Ok((compiled, rule_count))
}

fn write_cache_stage(
    stage: &Path,
    bundle: &KuduMalwareRuleBundle,
    compiled: &[u8],
    compiled_rule_count: usize,
    compilation: KuduMalwareRuleCompileSummary,
) -> Result<(), String> {
    for rule in &bundle.rules {
        write_private_file(&stage.join(&rule.filename), rule.content.as_bytes())?;
    }
    let compiled_sha256 = hex_digest(&Sha256::digest(compiled));
    write_private_file(&stage.join("rules.yarc"), compiled)?;
    let manifest = RuleCacheManifest {
        version: bundle.version.clone(),
        updated_at: bundle.updated_at.clone(),
        rules_count: bundle.rules.len(),
        sha256: bundle.sha256.clone(),
        engine_version: yara_x::VERSION.to_owned(),
        platform: platform_name().to_owned(),
        compiled_rule_count,
        compiled_sha256,
        compilation: Some(compilation),
    };
    let manifest = serde_json::to_vec(&manifest)
        .map_err(|error| format!("序列化 Kudu YARA 缓存清单失败：{error}"))?;
    write_private_file(&stage.join("metadata.json"), &manifest)?;
    sync_directory(stage)
}

fn activate_stage(
    stage: &mut CacheStage,
    user_data_directory: &Path,
    previous_cache_valid: bool,
) -> Result<(), String> {
    let active = user_data_directory.join("yara-rules");
    let previous = user_data_directory.join("yara-rules.previous");
    let mut moved_previous_cache = false;
    let mut invalid_cache = None;
    if path_exists(&active)? {
        validate_directory(&active)?;
        if previous_cache_valid {
            if path_exists(&previous)? {
                validate_directory(&previous)?;
                fs::remove_dir_all(&previous)
                    .map_err(|error| format!("清理旧 Kudu YARA 回退缓存失败：{error}"))?;
            }
            fs::rename(&active, &previous)
                .map_err(|error| format!("保留原 Kudu YARA 缓存失败：{error}"))?;
            moved_previous_cache = true;
        } else {
            let invalid = user_data_directory.join(format!(
                "yara-rules-invalid-{}-{}",
                std::process::id(),
                NEXT_STAGE_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::rename(&active, &invalid)
                .map_err(|error| format!("移出无效 Kudu YARA 缓存失败：{error}"))?;
            invalid_cache = Some(invalid);
        }
    }
    if let Err(error) = fs::rename(stage.path(), &active) {
        if moved_previous_cache {
            if let Err(restore_error) = fs::rename(&previous, &active) {
                return Err(format!(
                    "激活 Kudu YARA 缓存失败：{error}；恢复先前缓存也失败：{restore_error}"
                ));
            }
            sync_directory(user_data_directory)?;
        }
        return Err(format!("激活 Kudu YARA 缓存失败：{error}"));
    }
    stage.active = false;
    if let Some(invalid) = invalid_cache {
        let _ = remove_cache_artifact(&invalid);
    }
    Ok(())
}

fn recover_cache_locked(user_data_directory: &Path) -> Result<(), String> {
    let active = user_data_directory.join("yara-rules");
    let previous = user_data_directory.join("yara-rules.previous");
    if !path_exists(&active)? && path_exists(&previous)? {
        validate_directory(&previous)?;
        fs::rename(previous, active)
            .map_err(|error| format!("恢复先前有效的 Kudu YARA 缓存失败：{error}"))?;
        sync_directory(user_data_directory)?;
    }
    Ok(())
}

fn path_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("检查 Kudu YARA 缓存路径失败：{error}")),
    }
}

fn remove_cache_artifact(path: &Path) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("检查 Kudu YARA 缓存清理目标失败：{error}")),
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
    .map_err(|error| format!("清理 Kudu YARA 缓存失败：{error}"))
}

pub(super) fn discover_files(
    roots: &[PosixKuduScanRoot],
    user_data_directory: &Path,
    exclusions: &[String],
    cancellation: &CancellationToken,
) -> Result<Discovery, String> {
    let mut output = Discovery {
        paths: Vec::new(),
        incomplete: false,
    };
    let extensions = scannable_extensions();
    let exclusion_matcher = PosixKuduExclusions::new(exclusions);
    let app_directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.canonicalize().ok())
        .and_then(|path| {
            path.ancestors()
                .find(|ancestor| {
                    ancestor
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().ends_with(".app"))
                })
                .or_else(|| path.parent())
                .map(Path::to_path_buf)
        });
    let mut directories = 0usize;
    let mut visited = std::collections::HashMap::new();
    let mut seen_files = std::collections::HashSet::new();
    for root in roots {
        let configured_root = &root.path;
        if !configured_root.is_absolute()
            || configured_root.to_str().is_none()
            || root.max_depth == 0
            || root.max_files == 0
        {
            output.incomplete = true;
            continue;
        }
        let root_metadata = match fs::symlink_metadata(configured_root) {
            Ok(metadata) => metadata,
            Err(_) => {
                output.incomplete = true;
                continue;
            }
        };
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            output.incomplete = true;
            continue;
        }
        let canonical_root = match configured_root.canonicalize() {
            Ok(path) => path,
            Err(_) => {
                output.incomplete = true;
                continue;
            }
        };
        if canonical_root == Path::new("/") {
            output.incomplete = true;
            continue;
        }
        if exclusion_matcher.matches_path(&canonical_root)
            || exclusion_matcher.matches_path(configured_root)
        {
            continue;
        }
        let max_depth = root.max_depth.min(16);
        let max_files = root.max_files.min(MAX_SCAN_FILES);
        let mut files_from_root = 0usize;
        let mut pending = vec![(
            canonical_root.clone(),
            configured_root.to_path_buf(),
            0usize,
        )];
        'root_scan: while let Some((directory, configured_directory, depth)) = pending.pop() {
            if cancellation.is_cancelled() {
                return Err("Kudu YARA scan cancelled.".to_owned());
            }
            if exclusion_matcher.matches_path(&directory)
                || exclusion_matcher.matches_path(&configured_directory)
            {
                continue;
            }
            let directory_metadata = match fs::symlink_metadata(&directory) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
                Ok(_) => {
                    output.incomplete = true;
                    continue;
                }
                Err(_) => {
                    output.incomplete = true;
                    continue;
                }
            };
            let identity = (directory_metadata.dev(), directory_metadata.ino());
            let remaining_depth = max_depth.saturating_sub(depth);
            if visited
                .get(&identity)
                .is_some_and(|visited_depth| *visited_depth >= remaining_depth)
            {
                continue;
            }
            if directories >= MAX_SCAN_DIRECTORIES {
                output.incomplete = true;
                return Ok(output);
            }
            visited.insert(identity, remaining_depth);
            directories = directories.saturating_add(1);
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => {
                    output.incomplete = true;
                    continue;
                }
            };
            for entry in entries {
                if cancellation.is_cancelled() {
                    return Err("Kudu YARA scan cancelled.".to_owned());
                }
                let Ok(entry) = entry else {
                    output.incomplete = true;
                    continue;
                };
                let path = entry.path();
                let configured_path = configured_directory.join(entry.file_name());
                let canonical_match = exclusion_matcher.matches_path_text(path.to_str());
                let configured_match =
                    exclusion_matcher.matches_path_text(configured_path.to_str());
                if canonical_match == Some(true) || configured_match == Some(true) {
                    continue;
                }
                if !exclusion_matcher.is_empty()
                    && (canonical_match.is_none() || configured_match.is_none())
                {
                    output.incomplete = true;
                    continue;
                }
                let Ok(metadata) = fs::symlink_metadata(&path) else {
                    output.incomplete = true;
                    continue;
                };
                if metadata.file_type().is_symlink() {
                    continue;
                }
                if metadata.is_dir() {
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if depth.saturating_add(1) < max_depth
                        && !SKIP_DIRS.contains(&name.as_str())
                        && !path.starts_with(user_data_directory)
                        && !app_directory
                            .as_ref()
                            .is_some_and(|app| path.starts_with(app))
                    {
                        pending.push((path, configured_path, depth + 1));
                    }
                    continue;
                }
                if !metadata.is_file() || metadata.len() > MAX_SCAN_FILE_BYTES {
                    if metadata.is_file() {
                        output.incomplete = true;
                    }
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                let extension = Path::new(&name)
                    .extension()
                    .map(|value| format!(".{}", value.to_string_lossy().to_ascii_lowercase()));
                if extension
                    .as_ref()
                    .is_some_and(|extension| extensions.contains(extension))
                    || has_double_extension(&name)
                {
                    if files_from_root >= max_files {
                        output.incomplete = true;
                        break 'root_scan;
                    }
                    files_from_root = files_from_root.saturating_add(1);
                    if path.to_str().is_none() {
                        output.incomplete = true;
                        continue;
                    }
                    if seen_files.contains(&path) {
                        continue;
                    }
                    if output.paths.len() >= MAX_SCAN_FILES {
                        output.incomplete = true;
                        return Ok(output);
                    }
                    seen_files.insert(path.clone());
                    output.paths.push(path);
                }
            }
        }
    }
    Ok(output)
}

struct PosixKuduExclusions {
    path_prefixes: HashSet<String>,
    extensions: HashSet<String>,
}

impl PosixKuduExclusions {
    fn new(exclusions: &[String]) -> Self {
        let mut matcher = Self {
            path_prefixes: HashSet::new(),
            extensions: HashSet::new(),
        };
        for exclusion in exclusions {
            let normalized = normalize_posix_exclusion(exclusion);
            if let Some(extension) = normalized.strip_prefix("*.") {
                matcher.extensions.insert(format!(".{extension}"));
            } else {
                matcher
                    .path_prefixes
                    .insert(normalized.trim_end_matches('/').to_owned());
            }
        }
        matcher
    }

    fn is_empty(&self) -> bool {
        self.path_prefixes.is_empty() && self.extensions.is_empty()
    }

    fn matches_path(&self, path: &Path) -> bool {
        self.matches_path_text(path.to_str()) == Some(true)
    }

    fn matches_path_text(&self, path: Option<&str>) -> Option<bool> {
        let path = path?;
        let candidate = normalize_posix_exclusion(path);
        if self.path_prefixes.contains(&candidate) {
            return Some(true);
        }
        if candidate
            .match_indices('/')
            .any(|(index, _)| self.path_prefixes.contains(&candidate[..index]))
        {
            return Some(true);
        }
        let filename = candidate.rsplit('/').next().unwrap_or(&candidate);
        if filename
            .rfind('.')
            .is_some_and(|dot| self.extensions.contains(&filename[dot..]))
        {
            return Some(true);
        }
        Some(false)
    }
}

fn normalize_posix_exclusion(value: &str) -> String {
    value.replace('\\', "/").to_lowercase()
}

pub(super) fn read_scan_file(path: &Path) -> Result<Vec<u8>, String> {
    let before = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if before.file_type().is_symlink() || !before.is_file() || before.len() > MAX_SCAN_FILE_BYTES {
        return Err("Kudu YARA target is not a bounded regular file.".to_owned());
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY);
    let file = options.open(path).map_err(|error| error.to_string())?;
    let opened = file.metadata().map_err(|error| error.to_string())?;
    if !opened.is_file()
        || opened.dev() != before.dev()
        || opened.ino() != before.ino()
        || opened.len() != before.len()
    {
        return Err("Kudu YARA target changed while opening.".to_owned());
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    file.take(MAX_SCAN_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_SCAN_FILE_BYTES {
        return Err("Kudu YARA target exceeded the file-size limit.".to_owned());
    }
    let after = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if after.file_type().is_symlink()
        || after.dev() != before.dev()
        || after.ino() != before.ino()
        || after.len() != bytes.len() as u64
    {
        return Err("Kudu YARA target changed while scanning.".to_owned());
    }
    Ok(bytes)
}

fn rule_fields(rule: &yara_x::Rule<'_, '_>) -> RuleFields {
    let rule_name = rule.identifier().to_owned();
    let metadata = rule.metadata().into_json();
    let mut raw_severity = None;
    let mut detection_name = None;
    let mut details = None;
    let mut filename_only = false;
    if let Some(entries) = metadata.as_array() {
        for entry in entries {
            let Some(pair) = entry.as_array() else {
                continue;
            };
            let (Some(key), Some(value)) = (pair.first().and_then(Value::as_str), pair.get(1))
            else {
                continue;
            };
            match key {
                "severity" => raw_severity = value.as_str().map(str::to_owned),
                "detectionName" => detection_name = value.as_str().map(str::to_owned),
                "details" => details = value.as_str().map(str::to_owned),
                "filenameOnly" => {
                    filename_only = value.as_bool() == Some(true)
                        || value
                            .as_str()
                            .is_some_and(|value| value.eq_ignore_ascii_case("true"));
                }
                _ => {}
            }
        }
    }
    let severity = match raw_severity
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "critical" => app_core::malware_actions::MalwareSeverity::Critical,
        "medium" => app_core::malware_actions::MalwareSeverity::Medium,
        "low" => app_core::malware_actions::MalwareSeverity::Low,
        "high" => app_core::malware_actions::MalwareSeverity::High,
        _ => app_core::malware_actions::MalwareSeverity::High,
    };
    RuleFields {
        detection_name: detection_name
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| rule_name.replace('_', ".")),
        details: details
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| format!("YARA rule match: {rule_name}")),
        rule_name,
        severity,
        filename_only,
    }
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
    let mut file = options
        .open(path)
        .map_err(|error| format!("创建 Kudu YARA 缓存文件失败：{error}"))?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("写入 Kudu YARA 缓存文件失败：{error}"))
}

fn read_bounded_regular_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let before =
        fs::symlink_metadata(path).map_err(|error| format!("读取 Kudu YARA 缓存失败：{error}"))?;
    if before.file_type().is_symlink() || !before.is_file() || before.len() > limit {
        return Err("Kudu YARA 缓存含有非普通文件或超限文件。".to_owned());
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY);
    let file = options
        .open(path)
        .map_err(|error| format!("打开 Kudu YARA 缓存失败：{error}"))?;
    let opened = file
        .metadata()
        .map_err(|error| format!("检查 Kudu YARA 缓存失败：{error}"))?;
    if !opened.is_file() || opened.dev() != before.dev() || opened.ino() != before.ino() {
        return Err("Kudu YARA 缓存在打开时发生变化。".to_owned());
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 Kudu YARA 缓存失败：{error}"))?;
    if bytes.len() as u64 > limit {
        return Err("Kudu YARA 缓存超过安全上限。".to_owned());
    }
    Ok(bytes)
}

fn validate_directory(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("检查 Kudu YARA 缓存目录失败：{error}"))?;
    let uid = unsafe { libc::geteuid() };
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || metadata.uid() != uid
        || metadata.mode() & 0o022 != 0
    {
        return Err("Kudu YARA 缓存目录类型、所有者或权限无效。".to_owned());
    }
    Ok(())
}

fn sync_directory(path: &Path) -> Result<(), String> {
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("同步 Kudu YARA 缓存目录失败：{error}"))
}

fn report_rule_progress(
    report: &mut dyn FnMut(KuduMalwareRuleUpdateProgress),
    phase: KuduMalwareRuleUpdatePhase,
    completed: usize,
    total: usize,
    message: &str,
) {
    report(KuduMalwareRuleUpdateProgress {
        phase,
        completed,
        total,
        message: message.to_owned(),
    });
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), String> {
    if cancellation.is_cancelled() {
        Err("posix_kudu_yara_update_cancelled".to_owned())
    } else {
        Ok(())
    }
}

fn is_other_platform_rule(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.contains("_windows_")
        || lower.contains("_win32_")
        || if cfg!(target_os = "macos") {
            lower.contains("_linux_")
        } else {
            lower.contains("_macos_") || lower.contains("_darwin_")
        }
}

fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "posix"
    }
}

pub(crate) fn scannable_extensions() -> std::collections::HashSet<String> {
    let values: &[&str] = if cfg!(target_os = "macos") {
        &[
            ".app",
            ".dmg",
            ".pkg",
            ".command",
            ".sh",
            ".py",
            ".rb",
            ".pl",
            ".dylib",
            ".so",
            ".bundle",
            ".kext",
            ".plist",
            ".scpt",
            ".applescript",
            ".workflow",
            ".jar",
            ".terminal",
            ".action",
            ".js",
        ]
    } else {
        &[
            ".sh",
            ".py",
            ".rb",
            ".pl",
            ".js",
            ".so",
            ".bin",
            ".ko",
            ".elf",
            ".run",
            ".appimage",
            ".deb",
            ".rpm",
            ".jar",
            ".desktop",
        ]
    };
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn has_double_extension(filename: &str) -> bool {
    let mut parts = filename.rsplit('.');
    let Some(last) = parts.next() else {
        return false;
    };
    let Some(second_last) = parts.next() else {
        return false;
    };
    let Some(_) = parts.next() else { return false };
    let executable = [
        "exe", "scr", "bat", "cmd", "com", "pif", "vbs", "wsh", "wsf", "ps1",
    ];
    let bait = [
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "odt", "ods",
        "jpg", "jpeg", "png", "gif", "bmp", "svg", "webp", "ico", "mp3", "mp4", "avi", "mov",
        "wav", "flac", "mkv", "zip", "rar", "7z", "tar", "gz", "html", "htm", "xml", "json",
    ];
    executable.contains(&last.to_ascii_lowercase().as_str())
        && bait.contains(&second_last.to_ascii_lowercase().as_str())
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(output, "{byte:02x}").expect("formatting into a String cannot fail");
    }
    output
}

fn bounded_text(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect()
}
