use app_core::cleanup_audit::{CleanupAudit, CleanupAuditProvider, CleanupCandidate};
use app_core::just_clean_c_drive::JustCleanCDriveAuditDomain;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsJustCleanStage1Audit;

impl CleanupAuditProvider for WindowsJustCleanStage1Audit {
    fn collect(&self, system_drive_root: &str) -> CleanupAudit {
        #[cfg(windows)]
        {
            collect_stage_one(system_drive_root)
        }
        #[cfg(not(windows))]
        {
            let _ = system_drive_root;
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsJustCleanStage3Audit;

impl CleanupAuditProvider for WindowsJustCleanStage3Audit {
    fn collect(&self, system_drive_root: &str) -> CleanupAudit {
        #[cfg(windows)]
        {
            collect_stage_three(system_drive_root)
        }
        #[cfg(not(windows))]
        {
            let _ = system_drive_root;
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsJustCleanStage1ExtrasAudit;

impl CleanupAuditProvider for WindowsJustCleanStage1ExtrasAudit {
    fn collect(&self, system_drive_root: &str) -> CleanupAudit {
        #[cfg(windows)]
        {
            collect_stage_one_extras(system_drive_root)
        }
        #[cfg(not(windows))]
        {
            let _ = system_drive_root;
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsJustCleanStage2UpdateCacheAudit;

impl CleanupAuditProvider for WindowsJustCleanStage2UpdateCacheAudit {
    fn collect(&self, system_drive_root: &str) -> CleanupAudit {
        #[cfg(windows)]
        {
            collect_stage_two_update_cache(system_drive_root)
        }
        #[cfg(not(windows))]
        {
            let _ = system_drive_root;
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsJustCleanStage4Audit;

impl WindowsJustCleanStage4Audit {
    /// Scans one developer domain so an interactive profile does not traverse
    /// Python and Node trees before the user accepts those specific prompts.
    pub fn collect_domain(
        &self,
        system_drive_root: &str,
        domain: JustCleanCDriveAuditDomain,
    ) -> CleanupAudit {
        #[cfg(windows)]
        {
            collect_stage_four_domain(system_drive_root, Some(domain))
        }
        #[cfg(not(windows))]
        {
            let _ = (system_drive_root, domain);
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }
}

impl CleanupAuditProvider for WindowsJustCleanStage4Audit {
    fn collect(&self, system_drive_root: &str) -> CleanupAudit {
        #[cfg(windows)]
        {
            collect_stage_four_domain(system_drive_root, None)
        }
        #[cfg(not(windows))]
        {
            let _ = system_drive_root;
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum FileFilter {
    All,
    ExactFileName(&'static str),
    Extension(&'static str),
    PrefixAndExtension(&'static str, &'static str),
}

#[cfg(windows)]
fn collect_stage_one_extras(system_drive_root: &str) -> CleanupAudit {
    let windows = std::path::Path::new(system_drive_root).join("Windows");
    let roots = vec![
        (
            "JustCleanStage1.CrashDumps.Minidump".to_owned(),
            windows.join("Minidump").to_string_lossy().into_owned(),
            FileFilter::All,
        ),
        (
            "JustCleanStage1.CrashDumps.MemoryDump".to_owned(),
            windows.to_string_lossy().into_owned(),
            FileFilter::ExactFileName("MEMORY.DMP"),
        ),
        (
            "JustCleanStage1.CrashDumps.LiveKernelReports".to_owned(),
            windows
                .join("LiveKernelReports")
                .to_string_lossy()
                .into_owned(),
            FileFilter::Extension("dmp"),
        ),
        (
            "JustCleanStage1.IisLogs".to_owned(),
            std::path::Path::new(system_drive_root)
                .join("inetpub")
                .join("logs")
                .join("LogFiles")
                .to_string_lossy()
                .into_owned(),
            FileFilter::All,
        ),
    ];
    scan_roots(system_drive_root, roots)
}

#[cfg(windows)]
fn collect_stage_two_update_cache(system_drive_root: &str) -> CleanupAudit {
    let mut audit = scan_roots(
        system_drive_root,
        stage_two_update_cache_roots(system_drive_root),
    );
    if !audit.scan_errors.is_empty() {
        audit.configuration_error = Some(
            "Windows Update 缓存扫描不完整，已阻止执行；请查看扫描错误并重新预览。".to_owned(),
        );
    }
    audit
}

#[cfg(windows)]
fn stage_two_update_cache_roots(system_drive_root: &str) -> Vec<(String, String, FileFilter)> {
    let software_distribution = std::path::Path::new(system_drive_root)
        .join("Windows")
        .join("SoftwareDistribution");
    vec![
        (
            "JustCleanStage2.WindowsUpdate.DownloadCache".to_owned(),
            software_distribution
                .join("Download")
                .to_string_lossy()
                .into_owned(),
            FileFilter::All,
        ),
        (
            "JustCleanStage2.WindowsUpdate.DataStoreLogs".to_owned(),
            software_distribution
                .join("DataStore")
                .join("Logs")
                .to_string_lossy()
                .into_owned(),
            FileFilter::All,
        ),
    ]
}

#[cfg(windows)]
fn collect_stage_one(system_drive_root: &str) -> CleanupAudit {
    let mut roots = Vec::<(String, String, FileFilter)>::new();
    let mut add = |category: &str, path: Option<String>, filter| {
        if let Some(path) = path.filter(|path| !path.trim().is_empty()) {
            roots.push((category.to_owned(), path, filter));
        }
    };

    let local = std::env::var("LOCALAPPDATA").ok();
    let roaming = std::env::var("APPDATA").ok();
    let windows = std::env::var("windir").ok();
    let program_data = std::env::var("ProgramData").ok();
    add(
        "JustCleanStage1.UserTemp",
        std::env::var("TEMP").ok(),
        FileFilter::All,
    );
    add(
        "JustCleanStage1.WindowsTemp",
        windows.as_deref().map(|path| format!("{path}\\Temp")),
        FileFilter::All,
    );

    for (browser, profile) in [
        (
            "Chrome",
            local
                .as_deref()
                .map(|path| format!("{path}\\Google\\Chrome\\User Data\\Default")),
        ),
        (
            "Edge",
            local
                .as_deref()
                .map(|path| format!("{path}\\Microsoft\\Edge\\User Data\\Default")),
        ),
    ] {
        if let Some(profile) = profile {
            for (cache, label) in [
                ("Cache", "Cache"),
                ("Code Cache", "CodeCache"),
                ("GPUCache", "GPUCache"),
            ] {
                add(
                    &format!("JustCleanStage1.{browser}.{label}"),
                    Some(format!("{profile}\\{cache}")),
                    FileFilter::All,
                );
            }
        }
    }
    for firefox_root in [
        local
            .as_deref()
            .map(|path| format!("{path}\\Mozilla\\Firefox\\Profiles")),
        roaming
            .as_deref()
            .map(|path| format!("{path}\\Mozilla\\Firefox\\Profiles")),
    ]
    .into_iter()
    .flatten()
    {
        for profile in child_directories(std::path::Path::new(&firefox_root)) {
            add(
                "JustCleanStage1.Firefox.Cache",
                Some(
                    profile
                        .join("cache2")
                        .join("entries")
                        .to_string_lossy()
                        .into_owned(),
                ),
                FileFilter::All,
            );
        }
    }
    for name in ["Opera Stable", "Opera GX Stable"] {
        add(
            "JustCleanStage1.Opera.Cache",
            roaming
                .as_deref()
                .map(|path| format!("{path}\\Opera Software\\{name}\\Cache")),
            FileFilter::All,
        );
    }
    add(
        "JustCleanStage1.ThumbnailCache",
        local
            .as_deref()
            .map(|path| format!("{path}\\Microsoft\\Windows\\Explorer")),
        FileFilter::PrefixAndExtension("thumbcache_", "db"),
    );
    add(
        "JustCleanStage1.FontCache",
        local
            .as_deref()
            .map(|path| format!("{path}\\Microsoft\\Windows\\FontCache")),
        FileFilter::All,
    );
    for (category, root) in [
        (
            "JustCleanStage1.WER.User",
            local
                .as_deref()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER")),
        ),
        (
            "JustCleanStage1.WER.Queue",
            program_data
                .as_deref()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportQueue")),
        ),
        (
            "JustCleanStage1.WER.Archive",
            program_data
                .as_deref()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportArchive")),
        ),
    ] {
        add(category, root, FileFilter::All);
    }
    if let Some(windows) = windows.as_deref() {
        add(
            "JustCleanStage1.Prefetch",
            Some(format!("{windows}\\Prefetch")),
            FileFilter::Extension("pf"),
        );
        add(
            "JustCleanStage1.DeliveryOptimization",
            Some(format!(
                "{windows}\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache"
            )),
            FileFilter::All,
        );
        add(
            "JustCleanStage1.WindowsLogs",
            Some(format!("{windows}\\Logs")),
            FileFilter::All,
        );
        add(
            "JustCleanStage1.WindowsInfLogs",
            Some(format!("{windows}\\inf")),
            FileFilter::Extension("log"),
        );
        for framework in ["Framework", "Framework64"] {
            let framework_root = std::path::Path::new(windows)
                .join("Microsoft.NET")
                .join(framework);
            for version in child_directories(&framework_root) {
                add(
                    "JustCleanStage1.DotNetTemporaryFiles",
                    Some(
                        version
                            .join("Temporary ASP.NET Files")
                            .to_string_lossy()
                            .into_owned(),
                    ),
                    FileFilter::All,
                );
            }
        }
    }

    scan_roots(system_drive_root, roots)
}

#[cfg(windows)]
fn collect_stage_three(system_drive_root: &str) -> CleanupAudit {
    use std::time::{Duration, SystemTime};

    let local = std::env::var("LOCALAPPDATA").ok();
    let roaming = std::env::var("APPDATA").ok();
    let profile = std::env::var("USERPROFILE").ok();
    let program_data = std::env::var("ProgramData").ok();
    let mut roots = Vec::<(String, String, FileFilter)>::new();
    let mut add = |category: &str, path: Option<String>| {
        if let Some(path) = path.filter(|path| !path.trim().is_empty()) {
            roots.push((category.to_owned(), path, FileFilter::All));
        }
    };

    if let Some(roaming) = roaming.as_deref() {
        let teams = std::path::Path::new(roaming)
            .join("Microsoft")
            .join("Teams");
        for cache in [
            "blob_storage",
            "Cache",
            "databases",
            "GPUCache",
            "IndexedDB",
            "Local Storage",
            "tmp",
        ] {
            add(
                "JustCleanStage3.Teams",
                Some(teams.join(cache).to_string_lossy().into_owned()),
            );
        }

        let code = std::path::Path::new(roaming).join("Code");
        for cache in [
            "logs",
            "CachedData",
            "Cache",
            "CachedExtensions",
            "CachedExtensionVSIXs",
        ] {
            add(
                "JustCleanStage3.VSCode",
                Some(code.join(cache).to_string_lossy().into_owned()),
            );
        }
        let workspaces = code.join("User").join("workspaceStorage");
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(90 * 86_400))
            .unwrap_or(std::time::UNIX_EPOCH);
        for workspace in child_directories(&workspaces) {
            if std::fs::metadata(&workspace)
                .and_then(|metadata| metadata.accessed())
                .is_ok_and(|accessed| accessed < cutoff)
            {
                add(
                    "JustCleanStage3.VSCode.WorkspaceStorageOver90Days",
                    Some(workspace.to_string_lossy().into_owned()),
                );
            }
        }

        let jetbrains = std::path::Path::new(roaming).join("JetBrains");
        for product in child_directories(&jetbrains) {
            add(
                "JustCleanStage3.JetBrains",
                Some(product.join("caches").to_string_lossy().into_owned()),
            );
        }

        let npm = std::path::Path::new(roaming).join("npm-cache");
        add(
            "JustCleanStage3.Npm",
            Some(npm.join("_npx").to_string_lossy().into_owned()),
        );

        let wechat = std::path::Path::new(roaming).join("Tencent").join("WeChat");
        for profile in child_directories(&wechat) {
            add(
                "JustCleanStage3.WeChat",
                Some(profile.join("Cache").to_string_lossy().into_owned()),
            );
        }
        add(
            "JustCleanStage3.QQ",
            Some(
                std::path::Path::new(roaming)
                    .join("Tencent")
                    .join("QQ")
                    .join("Misc")
                    .join("Cache")
                    .to_string_lossy()
                    .into_owned(),
            ),
        );

        let wps = std::path::Path::new(roaming)
            .join("kingsoft")
            .join("wps office");
        for product in child_directories(&wps) {
            add(
                "JustCleanStage3.Wps",
                Some(product.join("cache").to_string_lossy().into_owned()),
            );
        }
    }

    if let Some(local) = local.as_deref() {
        let jetbrains = std::path::Path::new(local).join("JetBrains");
        for product in child_directories(&jetbrains) {
            add(
                "JustCleanStage3.JetBrains",
                Some(product.join("caches").to_string_lossy().into_owned()),
            );
            add(
                "JustCleanStage3.JetBrains",
                Some(product.join("log").to_string_lossy().into_owned()),
            );
        }
        add(
            "JustCleanStage3.Npm",
            Some(
                std::path::Path::new(local)
                    .join("npm-cache")
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
        add(
            "JustCleanStage3.Pip",
            Some(
                std::path::Path::new(local)
                    .join("pip")
                    .join("cache")
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
        let wps = std::path::Path::new(local)
            .join("Kingsoft")
            .join("WPS Office");
        for product in child_directories(&wps) {
            add(
                "JustCleanStage3.Wps.Update",
                Some(product.join("update").to_string_lossy().into_owned()),
            );
        }
    }

    if let Some(profile) = profile.as_deref() {
        add(
            "JustCleanStage3.Scoop",
            Some(
                std::path::Path::new(profile)
                    .join("scoop")
                    .join("cache")
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
    }
    add(
        "JustCleanStage3.Chocolatey",
        program_data.as_deref().map(|path| {
            std::path::Path::new(path)
                .join("chocolatey")
                .join("lib-bad")
                .to_string_lossy()
                .into_owned()
        }),
    );

    scan_roots(system_drive_root, roots)
}

#[cfg(windows)]
fn collect_stage_four_domain(
    system_drive_root: &str,
    requested_domain: Option<JustCleanCDriveAuditDomain>,
) -> CleanupAudit {
    let mut roots = Vec::<(String, String, FileFilter)>::new();
    let mut scan_errors = Vec::new();
    let mut add = |category: &str, path: std::path::PathBuf| {
        roots.push((
            category.to_owned(),
            path.to_string_lossy().into_owned(),
            FileFilter::All,
        ));
    };
    let Some(profile) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) else {
        return CleanupAudit {
            candidates: Vec::new(),
            scan_errors: vec!["未设置 USERPROFILE，已跳过开发者专项扫描。".to_owned()],
            configuration_error: Some("开发者专项扫描不完整，已阻止执行。".to_owned()),
        };
    };
    if !path_within_root(&profile.to_string_lossy(), system_drive_root) {
        return CleanupAudit {
            candidates: Vec::new(),
            scan_errors: vec![format!(
                "用户配置目录不在系统盘，已跳过开发者专项扫描：{}",
                profile.display()
            )],
            configuration_error: Some("开发者专项扫描不完整，已阻止执行。".to_owned()),
        };
    }
    if let Err(error) = ensure_no_reparse_ancestors(&profile.to_string_lossy(), system_drive_root) {
        return CleanupAudit {
            candidates: Vec::new(),
            scan_errors: vec![error],
            configuration_error: Some("开发者专项扫描不完整，已阻止执行。".to_owned()),
        };
    }
    let wants_domain = |domain| requested_domain.is_none() || requested_domain == Some(domain);
    {
        let espressif = profile.join(".espressif");
        if wants_domain(JustCleanCDriveAuditDomain::EspIdfDownloads) {
            add(
                "JustCleanStage4.Espressif.Downloads",
                espressif.join("dist"),
            );
        }

        if wants_domain(JustCleanCDriveAuditDomain::EspIdfOldToolchains) {
            let tools = espressif.join("tools");
            for tool in child_directories_for_stage_four(&tools, &mut scan_errors) {
                let mut versions = child_directories_for_stage_four(&tool, &mut scan_errors);
                versions.sort_by(|left, right| {
                    left.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase()
                        .cmp(
                            &right
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_lowercase(),
                        )
                });
                if versions.len() > 1 {
                    let old_version_count = versions.len() - 1;
                    for old_version in versions.into_iter().take(old_version_count) {
                        add("JustCleanStage4.Espressif.OldToolchain", old_version);
                    }
                }
            }
        }

        if wants_domain(JustCleanCDriveAuditDomain::PythonBytecode) {
            let discovery_root = profile.to_path_buf();
            let discovered = discover_named_directories(
                &discovery_root,
                &mut scan_errors,
                |path| {
                    path.file_name().is_some_and(|name| {
                        name.to_string_lossy().eq_ignore_ascii_case("__pycache__")
                    })
                },
                |_| Ok(true),
            );
            for path in discovered {
                add("JustCleanStage4.Python.PyCache", path);
            }
        }

        if wants_domain(JustCleanCDriveAuditDomain::OrphanNodeModules) {
            let discovery_root = profile.to_path_buf();
            let discovered = discover_named_directories(
                &discovery_root,
                &mut scan_errors,
                |path| {
                    path.file_name().is_some_and(|name| {
                        name.to_string_lossy().eq_ignore_ascii_case("node_modules")
                    })
                },
                is_orphan_node_modules,
            );
            for path in discovered {
                add("JustCleanStage4.NodeModules.Orphan", path);
            }
        }

        if wants_domain(JustCleanCDriveAuditDomain::CargoRegistry) {
            add(
                "JustCleanStage4.Cargo.RegistryCache",
                profile.join(".cargo").join("registry").join("cache"),
            );
            add(
                "JustCleanStage4.Cargo.RegistrySources",
                profile.join(".cargo").join("registry").join("src"),
            );
        }
        if wants_domain(JustCleanCDriveAuditDomain::MavenRepository) {
            add(
                "JustCleanStage4.Maven.Repository",
                profile.join(".m2").join("repository"),
            );
        }
        if wants_domain(JustCleanCDriveAuditDomain::GradleCaches) {
            add(
                "JustCleanStage4.Gradle.Caches",
                profile.join(".gradle").join("caches"),
            );
            add(
                "JustCleanStage4.Gradle.WrapperDistributions",
                profile.join(".gradle").join("wrapper").join("dists"),
            );
        }
    }
    let mut audit = scan_roots(system_drive_root, roots);
    audit.scan_errors.splice(0..0, scan_errors);
    if !audit.scan_errors.is_empty() {
        audit.configuration_error =
            Some("开发者专项扫描不完整，已阻止执行；请查看扫描错误并重新预览。".to_owned());
    }
    audit
}

#[cfg(windows)]
fn is_orphan_node_modules(path: &std::path::Path) -> Result<bool, String> {
    let Some(parent) = path.parent() else {
        return Ok(false);
    };
    match std::fs::metadata(parent.join("package.json")) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(format!(
            "无法检查 node_modules 上级目录是否存在 package.json（{}）：{error}",
            parent.display()
        )),
    }
}

#[cfg(windows)]
fn discover_named_directories(
    root: &std::path::Path,
    scan_errors: &mut Vec<String>,
    is_match: impl Fn(&std::path::Path) -> bool,
    should_include: impl Fn(&std::path::Path) -> Result<bool, String>,
) -> Vec<std::path::PathBuf> {
    let mut matches = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                scan_errors.push(format!(
                    "开发者缓存扫描无法读取目录 {}：{error}",
                    directory.display()
                ));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    scan_errors.push(format!(
                        "开发者缓存扫描读取目录项失败（{}）：{error}",
                        directory.display()
                    ));
                    continue;
                }
            };
            let path = entry.path();
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    scan_errors.push(format!(
                        "开发者缓存扫描读取元数据失败（{}）：{error}",
                        path.display()
                    ));
                    continue;
                }
            };
            if !metadata.is_dir() || metadata.file_type().is_symlink() || is_reparse_point(&path) {
                continue;
            }
            if is_match(&path) {
                match should_include(&path) {
                    Ok(true) => matches.push(path),
                    Ok(false) => {}
                    Err(error) => scan_errors.push(error),
                }
                continue;
            }
            pending.push(path);
        }
    }
    matches
}

#[cfg(windows)]
fn child_directories_for_stage_four(
    root: &std::path::Path,
    scan_errors: &mut Vec<String>,
) -> Vec<std::path::PathBuf> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            scan_errors.push(format!(
                "无法枚举 ESP-IDF 工具版本目录 {}：{error}",
                root.display()
            ));
            return Vec::new();
        }
    };
    entries
        .filter_map(|entry| match entry {
            Ok(entry) => {
                let path = entry.path();
                match std::fs::symlink_metadata(&path) {
                    Ok(metadata) if !metadata.is_dir() => None,
                    Ok(metadata)
                        if metadata.file_type().is_symlink() || is_reparse_point(&path) =>
                    {
                        scan_errors.push(format!(
                            "ESP-IDF 工具版本目录是重解析点，无法安全判断最新版本：{}",
                            path.display()
                        ));
                        None
                    }
                    Ok(_) => Some(path),
                    Err(error) => {
                        scan_errors.push(format!(
                            "无法检查 ESP-IDF 工具版本目录 {}：{error}",
                            path.display()
                        ));
                        None
                    }
                }
            }
            Err(error) => {
                scan_errors.push(format!(
                    "无法读取 ESP-IDF 工具版本目录项（{}）：{error}",
                    root.display()
                ));
                None
            }
        })
        .collect()
}

#[cfg(windows)]
fn is_reparse_point(path: &std::path::Path) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

    let wide = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    attributes == u32::MAX || attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

#[cfg(windows)]
fn scan_roots(system_drive_root: &str, roots: Vec<(String, String, FileFilter)>) -> CleanupAudit {
    let mut audit = CleanupAudit {
        candidates: Vec::new(),
        scan_errors: Vec::new(),
        configuration_error: None,
    };
    for (category, root, filter) in roots {
        append_root_files(
            &root,
            &category,
            filter,
            system_drive_root,
            &mut audit.candidates,
            &mut audit.scan_errors,
        );
    }
    audit
}

#[cfg(windows)]
fn child_directories(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path).ok()?;
            (metadata.is_dir() && !metadata.file_type().is_symlink()).then_some(path)
        })
        .collect()
}

#[cfg(windows)]
fn append_root_files(
    root: &str,
    category: &str,
    filter: FileFilter,
    system_drive_root: &str,
    candidates: &mut Vec<CleanupCandidate>,
    scan_errors: &mut Vec<String>,
) {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

    let root_path = std::path::PathBuf::from(root);
    if !root_path.is_dir() {
        return;
    }
    if !path_within_root(root, system_drive_root) {
        scan_errors.push(format!("清理路径不在系统盘内，已跳过：{root}"));
        return;
    }
    if let Err(reason) = ensure_no_reparse_ancestors(root, system_drive_root) {
        scan_errors.push(reason);
        return;
    }
    let mut pending = vec![root_path.clone()];
    while let Some(directory) = pending.pop() {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                scan_errors.push(format!("读取目录 {} 失败：{error}", directory.display()));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    scan_errors.push(format!(
                        "读取目录项失败（{}）：{error}",
                        directory.display()
                    ));
                    continue;
                }
            };
            let path = entry.path();
            let wide = path
                .to_string_lossy()
                .encode_utf16()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX || attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                continue;
            }
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    scan_errors.push(format!("读取文件元数据失败（{}）：{error}", path.display()));
                    continue;
                }
            };
            if metadata.is_dir() {
                if matches!(filter, FileFilter::All) {
                    pending.push(path);
                }
                continue;
            }
            if !matches_filter(&path, filter) {
                continue;
            }
            let relative_path = match path.strip_prefix(&root_path) {
                Ok(relative) => relative
                    .to_string_lossy()
                    .trim_start_matches(['\\', '/'])
                    .to_owned(),
                Err(_) => {
                    scan_errors.push(format!("清理文件超出其扫描根目录：{}", path.display()));
                    continue;
                }
            };
            let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
            candidates.push(CleanupCandidate {
                category: category.to_owned(),
                root_path: root.to_owned(),
                path: path.to_string_lossy().into_owned(),
                relative_path,
                byte_count: metadata.len(),
                last_modified_unix_seconds: modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
            });
        }
    }
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(root: &str, system_drive_root: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

    let system_root = std::path::Path::new(system_drive_root);
    for ancestor in std::path::Path::new(root).ancestors() {
        if !path_within_root(&ancestor.to_string_lossy(), system_drive_root) {
            break;
        }
        let wide = ancestor
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
        if attributes == u32::MAX {
            return Err(format!(
                "读取清理路径祖先属性失败，已跳过：{}",
                ancestor.display()
            ));
        }
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(format!(
                "清理路径包含重解析点祖先，已跳过：{}",
                ancestor.display()
            ));
        }
        if ancestor == system_root {
            break;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn matches_filter(path: &std::path::Path, filter: FileFilter) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    match filter {
        FileFilter::All => true,
        FileFilter::ExactFileName(expected) => name.eq_ignore_ascii_case(expected),
        FileFilter::Extension(extension) => path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|actual| actual.eq_ignore_ascii_case(extension)),
        FileFilter::PrefixAndExtension(prefix, extension) => {
            name.to_ascii_lowercase().starts_with(prefix)
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|actual| actual.eq_ignore_ascii_case(extension))
        }
    }
}

#[cfg(windows)]
fn path_within_root(candidate: &str, root: &str) -> bool {
    let root = root.trim_end_matches(['\\', '/']).to_lowercase();
    let candidate = candidate.trim_end_matches(['\\', '/']).to_lowercase();
    candidate == root || candidate.starts_with(&(root + "\\"))
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn stage_one_filter_contract_targets_only_prefetch_and_log_extensions() {
        #[cfg(windows)]
        {
            assert!(super::matches_filter(
                std::path::Path::new("C:\\Windows\\Prefetch\\APP.PF"),
                super::FileFilter::Extension("pf")
            ));
            assert!(!super::matches_filter(
                std::path::Path::new("C:\\Windows\\Prefetch\\APP.EXE"),
                super::FileFilter::Extension("pf")
            ));
            assert!(super::matches_filter(
                std::path::Path::new("C:\\thumbcache_123.db"),
                super::FileFilter::PrefixAndExtension("thumbcache_", "db")
            ));
            assert!(!super::matches_filter(
                std::path::Path::new("C:\\thumbcache_123.txt"),
                super::FileFilter::PrefixAndExtension("thumbcache_", "db")
            ));
            assert!(super::matches_filter(
                std::path::Path::new("C:\\Windows\\MEMORY.DMP"),
                super::FileFilter::ExactFileName("MEMORY.DMP")
            ));
            assert!(!super::matches_filter(
                std::path::Path::new("C:\\Windows\\memory.dmp.old"),
                super::FileFilter::ExactFileName("MEMORY.DMP")
            ));
        }
    }

    #[cfg(windows)]
    #[test]
    fn stage_two_update_cache_targets_only_download_and_datastore_logs() {
        let roots = super::stage_two_update_cache_roots("C:\\");
        assert_eq!(roots.len(), 2);
        assert_eq!(
            roots[0].1.to_lowercase(),
            "c:\\windows\\softwaredistribution\\download"
        );
        assert_eq!(
            roots[1].1.to_lowercase(),
            "c:\\windows\\softwaredistribution\\datastore\\logs"
        );
        assert!(roots
            .iter()
            .all(|(_, _, filter)| matches!(filter, super::FileFilter::All)));
    }

    #[cfg(windows)]
    #[test]
    fn developer_scan_selects_pycache_and_only_orphan_node_modules() {
        use std::fs;
        use std::path::Path;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "AntiDefender-JustCleanStage4-{}-{unique}",
            std::process::id()
        ));
        let pycache = root.join("python").join("__pycache__");
        let orphan = root.join("orphan").join("node_modules");
        let project = root.join("project");
        let project_modules = project.join("node_modules");
        fs::create_dir_all(&pycache).expect("create pycache fixture");
        fs::create_dir_all(&orphan).expect("create orphan node_modules fixture");
        fs::create_dir_all(&project_modules).expect("create project node_modules fixture");
        fs::write(project.join("package.json"), "{}").expect("create package manifest fixture");
        fs::write(pycache.join("module.pyc"), "cache").expect("create pycache file");
        fs::write(orphan.join("package.bin"), "orphan").expect("create orphan file");
        fs::write(project_modules.join("package.bin"), "managed")
            .expect("create project dependency file");

        let mut scan_errors = Vec::new();
        let pycache_matches = super::discover_named_directories(
            &root,
            &mut scan_errors,
            |path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("__pycache__"))
            },
            |_| Ok(true),
        );
        let node_matches = super::discover_named_directories(
            &root,
            &mut scan_errors,
            |path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("node_modules"))
            },
            super::is_orphan_node_modules,
        );

        assert_eq!(pycache_matches, [pycache]);
        assert_eq!(node_matches, [orphan]);
        assert!(
            scan_errors.is_empty(),
            "unexpected scan errors: {scan_errors:?}"
        );
        fs::remove_dir_all(Path::new(&root)).expect("remove developer scan fixture");
    }
}
