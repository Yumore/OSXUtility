use app_core::ccleaner_rules::{parse_rule_pack, CcleanerRule, CleanupRuleKind};
use app_core::cleanup_audit::{CleanupAudit, CleanupAuditProvider, CleanupCandidate};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCleanupAudit;

impl CleanupAuditProvider for WindowsCleanupAudit {
    fn collect(&self, system_drive_root: &str) -> CleanupAudit {
        self.collect_with_enabled_categories(system_drive_root, &[])
    }

    fn collect_with_config_directory(
        &self,
        system_drive_root: &str,
        config_directory: Option<&std::path::Path>,
    ) -> CleanupAudit {
        self.collect_with_enabled_categories_and_config_directory(
            system_drive_root,
            &[],
            config_directory,
        )
    }

    fn collect_with_enabled_categories(
        &self,
        system_drive_root: &str,
        additional_categories: &[String],
    ) -> CleanupAudit {
        self.collect_with_enabled_categories_and_config_directory(
            system_drive_root,
            additional_categories,
            None,
        )
    }

    fn collect_with_enabled_categories_and_config_directory(
        &self,
        system_drive_root: &str,
        additional_categories: &[String],
        config_directory: Option<&std::path::Path>,
    ) -> CleanupAudit {
        #[cfg(windows)]
        {
            collect_windows_cleanup_candidates(
                system_drive_root,
                additional_categories,
                config_directory,
            )
        }
        #[cfg(not(windows))]
        {
            let _ = (system_drive_root, additional_categories, config_directory);
            CleanupAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                configuration_error: None,
            }
        }
    }
}

#[cfg(windows)]
fn collect_windows_cleanup_candidates(
    system_drive_root: &str,
    additional_categories: &[String],
    config_directory: Option<&std::path::Path>,
) -> CleanupAudit {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    let (minimum_age_days, mut enabled_categories, mut configuration_error) =
        load_cleanup_policy(config_directory);
    for category in additional_categories {
        if !enabled_categories
            .iter()
            .any(|enabled| enabled.eq_ignore_ascii_case(category))
        {
            enabled_categories.push(category.clone());
        }
    }
    let now = SystemTime::now();
    let cutoff = now
        .checked_sub(Duration::from_secs(
            u64::from(minimum_age_days).saturating_mul(86_400),
        ))
        .unwrap_or(UNIX_EPOCH);
    let roots = [
        ("UserTemp", std::env::var("TEMP").ok()),
        (
            "WindowsTemp",
            std::env::var("windir")
                .ok()
                .map(|path| format!("{path}\\Temp")),
        ),
        (
            "WindowsErrorReporting",
            std::env::var("ProgramData")
                .ok()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportArchive")),
        ),
        (
            "WindowsErrorReporting",
            std::env::var("ProgramData")
                .ok()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportQueue")),
        ),
        (
            "WindowsErrorReporting",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportArchive")),
        ),
        (
            "WindowsErrorReporting",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER\\ReportQueue")),
        ),
        (
            "CCleanerPrefetch",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\Prefetch")),
        ),
        (
            "CCleanerCbsLogs",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\Logs\\CBS")),
        ),
        (
            "CCleanerDismLogs",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\Logs\\DISM")),
        ),
        (
            "CCleanerLiveKernelReports",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\LiveKernelReports")),
        ),
        (
            "CCleanerUserWer",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Microsoft\\Windows\\WER")),
        ),
        (
            "CCleanerSystemWer",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\System32\\config\\systemprofile\\AppData\\Local\\Microsoft\\Windows\\WER")),
        ),
        (
            "CCleanerMinidump",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\Minidump")),
        ),
        (
            "CCleanerMemoryDump",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\MEMORY.DMP")),
        ),
        (
            "CCleanerSteamDownloading",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Steam\\steamapps\\downloading")),
        ),
        (
            "CCleanerPipCache",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\pip\\Cache")),
        ),
        (
            "CCleanerNugetCache",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\NuGet\\v3-cache")),
        ),
        (
            "CCleanerNpmCache",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\npm-cache")),
        ),
        (
            "CCleanerYarnCache",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Yarn\\Cache")),
        ),
        (
            "CCleanerPnpmStore",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\pnpm\\store")),
        ),
        (
            "CCleanerGoBuildCache",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\go-build")),
        ),
        (
            "CCleanerCargoCache",
            std::env::var("USERPROFILE")
                .ok()
                .map(|path| format!("{path}\\.cargo\\registry\\cache")),
        ),
        (
            "CCleanerGradleCache",
            std::env::var("USERPROFILE")
                .ok()
                .map(|path| format!("{path}\\.gradle\\caches")),
        ),
        (
            "CCleanerMavenRepository",
            std::env::var("USERPROFILE")
                .ok()
                .map(|path| format!("{path}\\.m2\\repository")),
        ),
        (
            "CCleanerComposerCache",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Composer")),
        ),
        (
            "CCleanerWindowsUpdateDownload",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\SoftwareDistribution\\Download")),
        ),
        (
            "CCleanerDeliveryOptimization",
            std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .map(|path| format!("{path}\\SoftwareDistribution\\DeliveryOptimization")),
        ),
        (
            "CCleanerGpuD3D",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\D3DSCache")),
        ),
        (
            "CCleanerGpuNvidiaDx",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\NVIDIA\\DXCache")),
        ),
        (
            "CCleanerGpuNvidiaGl",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\NVIDIA\\GLCache")),
        ),
        (
            "CCleanerGpuNvidiaCompute",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\NVIDIA\\ComputeCache")),
        ),
        (
            "CCleanerGpuNvidiaProgramData",
            std::env::var("ProgramData")
                .ok()
                .map(|path| format!("{path}\\NVIDIA Corporation\\NV_Cache")),
        ),
        (
            "CCleanerGpuAmdDx",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\AMD\\DxCache")),
        ),
        (
            "CCleanerGpuAmdGl",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\AMD\\GLCache")),
        ),
        (
            "CCleanerThumbnailCache",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Microsoft\\Windows\\Explorer")),
        ),
        (
            "CCleanerGameSteamShader",
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|path| format!("{path}\\Steam\\steamapps\\shadercache")),
        ),
    ];
    let mut candidates = Vec::new();
    let mut scan_errors = Vec::new();
    for (category, root) in roots {
        if !enabled_categories
            .iter()
            .any(|enabled| enabled.eq_ignore_ascii_case(category))
        {
            continue;
        }
        let Some(root) = root.and_then(|path| normalize_path(&path)) else {
            continue;
        };
        if category == "CCleanerMemoryDump" {
            if let Some(system_root) = std::env::var("windir")
                .or_else(|_| std::env::var("SystemRoot"))
                .ok()
                .and_then(|path| normalize_path(&path))
            {
                if path_within_root(&system_root, system_drive_root) {
                    append_cleanup_file_candidate(
                        &root,
                        &system_root,
                        category,
                        cutoff,
                        &mut candidates,
                        &mut scan_errors,
                    );
                }
            }
            continue;
        }
        if !std::path::Path::new(&root).is_dir() || !path_within_root(&root, system_drive_root) {
            continue;
        }
        if category == "CCleanerThumbnailCache" {
            append_cleanup_candidates_matching(
                &root,
                category,
                cutoff,
                is_thumbnail_cache_database,
                &mut candidates,
                &mut scan_errors,
            );
        } else {
            append_cleanup_candidates(&root, category, cutoff, &mut candidates, &mut scan_errors);
        }
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let browser_roots = [
            (
                "CCleanerBrowserEdgeCache",
                format!("{local_app_data}\\Microsoft\\Edge\\User Data"),
                "Cache",
            ),
            (
                "CCleanerBrowserEdgeCodeCache",
                format!("{local_app_data}\\Microsoft\\Edge\\User Data"),
                "Code Cache",
            ),
            (
                "CCleanerBrowserChromeCache",
                format!("{local_app_data}\\Google\\Chrome\\User Data"),
                "Cache",
            ),
            (
                "CCleanerBrowserChromeCodeCache",
                format!("{local_app_data}\\Google\\Chrome\\User Data"),
                "Code Cache",
            ),
        ];
        for (category, user_data_root, cache_directory) in browser_roots {
            if enabled_categories
                .iter()
                .any(|enabled| enabled.eq_ignore_ascii_case(category))
            {
                append_browser_profile_cache_candidates(
                    &user_data_root,
                    cache_directory,
                    category,
                    system_drive_root,
                    cutoff,
                    &mut candidates,
                    &mut scan_errors,
                );
            }
        }
    }
    match crate::ccleaner_builtin_rules::load_default_ccleaner_rules_with_state() {
        Ok(rules) => {
            for (index, rule) in rules.iter().enumerate().filter(|(_, rule)| rule.enabled) {
                let category = format!("CCleanerBuiltinRule{index:05}");
                if let Err(error) = append_custom_rule_candidates(
                    rule,
                    &category,
                    &mut candidates,
                    &mut scan_errors,
                ) {
                    scan_errors.push(format!("内置规则“{}”跳过：{error}", rule.name));
                }
            }
        }
        Err(error) => {
            configuration_error = Some(match configuration_error {
                Some(existing) => format!("{existing}；内置规则状态：{error}"),
                None => format!("C Cleaner Plus 内置规则状态错误：{error}"),
            });
        }
    }
    let custom_rules = match load_custom_cleanup_rules() {
        Ok(mut rules) => {
            for rule in &mut rules {
                rule.is_custom = true;
            }
            rules
        }
        Err(error) => {
            return CleanupAudit {
                candidates,
                scan_errors,
                configuration_error: Some(error),
            };
        }
    };
    for (index, rule) in custom_rules
        .iter()
        .enumerate()
        .filter(|(_, rule)| rule.enabled)
    {
        let category = format!("CCleanerCustomRule{index:05}");
        if let Err(error) =
            append_custom_rule_candidates(rule, &category, &mut candidates, &mut scan_errors)
        {
            scan_errors.push(format!("自定义规则“{}”跳过：{error}", rule.name));
        }
    }
    let mut seen_candidate_paths = std::collections::BTreeSet::new();
    candidates.retain(|candidate| seen_candidate_paths.insert(candidate.path.to_lowercase()));
    CleanupAudit {
        candidates,
        scan_errors,
        configuration_error,
    }
}

#[cfg(windows)]
fn load_custom_cleanup_rules() -> Result<Vec<CcleanerRule>, String> {
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") else {
        return Ok(Vec::new());
    };
    let path = std::path::PathBuf::from(local_app_data)
        .join("AntiDefender")
        .join("ccleaner-custom-rules.json");
    match std::fs::symlink_metadata(&path) {
        Ok(metadata)
            if metadata.file_type().is_symlink()
                || !metadata.is_file()
                || metadata.len() > app_core::ccleaner_rules::MAX_RULE_PACK_BYTES as u64 =>
        {
            return Err("C Cleaner Plus 自定义规则文件类型或大小无效。".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!(
                "读取 C Cleaner Plus 自定义规则文件状态失败：{error}"
            ));
        }
    };
    if has_reparse_ancestor(&path)? {
        return Err("C Cleaner Plus 自定义规则路径包含重解析点。".to_owned());
    }
    match std::fs::read_to_string(&path) {
        Ok(json) => parse_rule_pack(&json).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!(
            "读取 C Cleaner Plus 自定义规则 {} 失败：{error}",
            path.display()
        )),
    }
}

#[cfg(windows)]
fn append_custom_rule_candidates(
    rule: &CcleanerRule,
    category: &str,
    candidates: &mut Vec<CleanupCandidate>,
    scan_errors: &mut Vec<String>,
) -> Result<(), String> {
    let expanded = expand_windows_environment(&rule.path);
    let normalized = normalize_path(&expanded).ok_or_else(|| "规则路径无法解析。".to_owned())?;
    if !is_supported_local_volume_path(&normalized) {
        return Err("只支持固定或可移动本地磁盘路径。".to_owned());
    }
    let target = std::path::PathBuf::from(&normalized);
    let (root, file_target) = match rule.kind {
        CleanupRuleKind::File => {
            if std::fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.is_dir()) {
                return Err("文件规则目标是目录；未扫描。".to_owned());
            }
            let parent = target
                .parent()
                .ok_or_else(|| "文件规则路径缺少父目录。".to_owned())?;
            (parent.to_path_buf(), Some(target))
        }
        CleanupRuleKind::Directory | CleanupRuleKind::Glob => (target, None),
    };
    if !root.is_dir() {
        return Ok(());
    }
    if root.file_name().is_none() {
        return Err("不允许将整个磁盘根目录作为清理规则。".to_owned());
    }
    if rule.is_custom && is_protected_custom_cleanup_root(&root) {
        return Err("目标位于系统保护目录中。".to_owned());
    }
    if has_reparse_ancestor(&root)? {
        return Err("目标路径包含重解析点。".to_owned());
    }
    let root_text = root.to_string_lossy().into_owned();
    let now = std::time::SystemTime::now();
    if let Some(file) = file_target {
        append_cleanup_file_candidate(
            &file.to_string_lossy(),
            &root_text,
            category,
            now,
            candidates,
            scan_errors,
        );
        return Ok(());
    }
    match rule.kind {
        CleanupRuleKind::Directory => {
            append_cleanup_candidates(&root_text, category, now, candidates, scan_errors);
        }
        CleanupRuleKind::Glob => {
            let entries = std::fs::read_dir(&root)
                .map_err(|error| format!("读取规则目录 {} 失败：{error}", root.display()))?;
            for entry in entries {
                let entry = entry.map_err(|error| format!("读取规则目录项失败：{error}"))?;
                if !wildcard_matches(&rule.pattern, &entry.file_name().to_string_lossy()) {
                    continue;
                }
                let path = entry.path();
                if has_reparse_ancestor(&path)? {
                    continue;
                }
                let metadata = std::fs::symlink_metadata(&path)
                    .map_err(|error| format!("读取规则目标属性失败 {}：{error}", path.display()))?;
                if metadata.is_dir() {
                    append_cleanup_candidates(
                        &path.to_string_lossy(),
                        category,
                        now,
                        candidates,
                        scan_errors,
                    );
                }
                if metadata.is_file() {
                    append_cleanup_file_candidate(
                        &path.to_string_lossy(),
                        &root_text,
                        category,
                        now,
                        candidates,
                        scan_errors,
                    );
                }
            }
        }
        CleanupRuleKind::File => unreachable!(),
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn expand_windows_environment(value: &str) -> String {
    let mut expanded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        expanded.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('%') else {
            expanded.push_str(&rest[start..]);
            return expanded;
        };
        let variable = &after_start[..end];
        if variable.is_empty() {
            expanded.push('%');
        } else if let Some(value) = std::env::var_os(variable) {
            expanded.push_str(&value.to_string_lossy());
        } else {
            expanded.push_str(&rest[start..=start + end + 1]);
        }
        rest = &after_start[end + 1..];
    }
    expanded.push_str(rest);
    expanded
}

#[cfg(windows)]
pub(super) fn wildcard_matches(pattern: &str, value: &str) -> bool {
    #[derive(Clone)]
    enum Token {
        Many,
        One,
        Literal(char),
        Class(bool, Vec<(char, char)>),
    }
    let pattern = pattern.to_lowercase().chars().collect::<Vec<_>>();
    let value = value.to_lowercase().chars().collect::<Vec<_>>();
    let mut tokens = Vec::new();
    let mut cursor = 0usize;
    while cursor < pattern.len() {
        match pattern[cursor] {
            '*' => tokens.push(Token::Many),
            '?' => tokens.push(Token::One),
            '[' => {
                let body_start = cursor + 1;
                let body_end = pattern[body_start..]
                    .iter()
                    .position(|character| *character == ']')
                    .map(|offset| body_start + offset);
                if let Some(body_end) = body_end {
                    let mut body = &pattern[body_start..body_end];
                    let inverted = body
                        .first()
                        .is_some_and(|character| matches!(character, '!' | '^'));
                    if inverted {
                        body = &body[1..];
                    }
                    let mut ranges = Vec::new();
                    let mut index = 0usize;
                    while index < body.len() {
                        if index + 2 < body.len() && body[index + 1] == '-' {
                            ranges.push((body[index], body[index + 2]));
                            index += 3;
                        } else {
                            ranges.push((body[index], body[index]));
                            index += 1;
                        }
                    }
                    if ranges.is_empty() {
                        tokens.push(Token::Literal('['));
                    } else {
                        tokens.push(Token::Class(inverted, ranges));
                        cursor = body_end;
                    }
                } else {
                    tokens.push(Token::Literal('['));
                }
            }
            literal => tokens.push(Token::Literal(literal)),
        }
        cursor += 1;
    }
    let mut previous = vec![false; value.len() + 1];
    previous[0] = true;
    for token in tokens {
        let mut current = vec![false; value.len() + 1];
        match token {
            Token::Many => {
                current[0] = previous[0];
                for index in 1..=value.len() {
                    current[index] = previous[index] || current[index - 1];
                }
            }
            Token::One => {
                current[1..].copy_from_slice(&previous[..value.len()]);
            }
            Token::Literal(literal) => {
                for index in 1..=value.len() {
                    current[index] = previous[index - 1] && literal == value[index - 1];
                }
            }
            Token::Class(inverted, ranges) => {
                for index in 1..=value.len() {
                    let matched = ranges
                        .iter()
                        .any(|(start, end)| *start <= value[index - 1] && value[index - 1] <= *end);
                    current[index] = previous[index - 1] && (matched != inverted);
                }
            }
        }
        previous = current;
    }
    previous[value.len()]
}

#[cfg(windows)]
fn is_protected_custom_cleanup_root(root: &std::path::Path) -> bool {
    let root = root.to_string_lossy();
    let mut protected = Vec::new();
    for name in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(path) = std::env::var_os(name) {
            protected.push((path.to_string_lossy().into_owned(), true));
        }
    }
    if let Some(windows) = std::env::var_os("windir").or_else(|| std::env::var_os("SystemRoot")) {
        let windows = std::path::PathBuf::from(windows);
        protected.push((windows.to_string_lossy().into_owned(), false));
        for subpath in ["WinSxS", "Installer", "System32", "SysWOW64"] {
            protected.push((windows.join(subpath).to_string_lossy().into_owned(), true));
        }
    }
    let normalized = root.trim_end_matches(['\\', '/']).to_lowercase();
    protected.into_iter().any(|(path, include_descendants)| {
        let protected = path.trim_end_matches(['\\', '/']).to_lowercase();
        normalized == protected
            || (include_descendants && normalized.starts_with(&(protected + "\\")))
    })
}

#[cfg(windows)]
pub(super) fn has_reparse_ancestor(path: &std::path::Path) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    for ancestor in path.ancestors() {
        let wide = ancestor
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
        if attributes == u32::MAX {
            return Err(format!("读取清理路径属性失败：{}", ancestor.display()));
        }
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
pub(super) fn is_supported_local_volume_path(value: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
    let mut characters = value.chars();
    let Some(letter) = characters.next() else {
        return false;
    };
    if !letter.is_ascii_alphabetic() || characters.next() != Some(':') {
        return false;
    }
    let root = format!("{}:\\\0", letter.to_ascii_uppercase());
    let wide = root.encode_utf16().collect::<Vec<_>>();
    matches!(
        unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) },
        DRIVE_FIXED | DRIVE_REMOVABLE
    )
}

#[cfg(windows)]
fn append_browser_profile_cache_candidates(
    user_data_root: &str,
    cache_directory: &str,
    category: &str,
    system_drive_root: &str,
    cutoff: std::time::SystemTime,
    candidates: &mut Vec<CleanupCandidate>,
    scan_errors: &mut Vec<String>,
) {
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

    let Some(user_data_root) = normalize_path(user_data_root) else {
        return;
    };
    if !path_within_root(&user_data_root, system_drive_root) {
        return;
    }
    let root_wide = user_data_root
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let root_attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(root_wide.as_ptr())) };
    if root_attributes == u32::MAX {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::NotFound {
            return;
        }
        scan_errors.push(format!("读取浏览器配置目录失败 {user_data_root}：{error}"));
        return;
    }
    if root_attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        scan_errors.push(format!(
            "浏览器配置根目录为重解析点，已跳过：{user_data_root}"
        ));
        return;
    }
    let entries = match std::fs::read_dir(&user_data_root) {
        Ok(entries) => entries,
        Err(error) => {
            scan_errors.push(format!("读取浏览器配置目录失败 {user_data_root}：{error}"));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                scan_errors.push(format!(
                    "读取浏览器配置目录项失败 {user_data_root}：{error}"
                ));
                continue;
            }
        };
        let profile_root = entry.path();
        let _metadata = match std::fs::symlink_metadata(&profile_root) {
            Ok(metadata) if metadata.is_dir() => metadata,
            Ok(_) => continue,
            Err(error) => {
                scan_errors.push(format!(
                    "读取浏览器配置属性失败 {}：{error}",
                    profile_root.display()
                ));
                continue;
            }
        };
        let profile_wide = profile_root
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let profile_attributes =
            unsafe { GetFileAttributesW(PCWSTR::from_raw(profile_wide.as_ptr())) };
        if profile_attributes == u32::MAX {
            scan_errors.push(format!(
                "读取浏览器配置属性失败：{}",
                profile_root.display()
            ));
            continue;
        }
        if profile_attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            continue;
        }
        let preferences_path = profile_root.join("Preferences");
        match std::fs::symlink_metadata(&preferences_path) {
            Ok(preferences) if preferences.is_file() => {}
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                scan_errors.push(format!(
                    "读取浏览器配置标记失败 {}：{error}",
                    preferences_path.display()
                ));
                continue;
            }
        }
        let cache_root = profile_root.join(cache_directory);
        match std::fs::symlink_metadata(&cache_root) {
            Ok(cache_metadata) if cache_metadata.is_dir() => {
                let cache_root = cache_root.to_string_lossy().into_owned();
                if path_within_root(&cache_root, system_drive_root) {
                    append_cleanup_candidates(
                        &cache_root,
                        category,
                        cutoff,
                        candidates,
                        scan_errors,
                    );
                }
            }
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => scan_errors.push(format!(
                "读取浏览器缓存目录失败 {}：{error}",
                Path::new(&cache_root).display()
            )),
        }
    }
}

#[cfg(windows)]
fn append_cleanup_file_candidate(
    path: &str,
    root: &str,
    category: &str,
    cutoff: std::time::SystemTime,
    candidates: &mut Vec<CleanupCandidate>,
    scan_errors: &mut Vec<String>,
) {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            scan_errors.push(format!("读取目标文件失败 {path}：{error}"));
            return;
        }
    };
    let wide = path.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        scan_errors.push(format!("读取目标文件属性失败：{path}"));
        return;
    }
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        scan_errors.push(format!("目标文件为重解析点，已跳过：{path}"));
        return;
    }
    let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
    if modified > cutoff {
        return;
    }
    let path = std::path::Path::new(path);
    let root_path = std::path::Path::new(root);
    if !path_within_root(&path.to_string_lossy(), &root_path.to_string_lossy()) {
        scan_errors.push("内存转储目标不在系统目录中，已跳过。".into());
        return;
    }
    candidates.push(CleanupCandidate {
        category: category.to_owned(),
        root_path: root.to_owned(),
        relative_path: path
            .strip_prefix(root_path)
            .unwrap_or(path)
            .to_string_lossy()
            .trim_start_matches(['\\', '/'])
            .to_owned(),
        path: path.to_string_lossy().into_owned(),
        byte_count: metadata.len(),
        last_modified_unix_seconds: modified
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    });
}

#[cfg(windows)]
fn load_cleanup_policy(
    config_directory: Option<&std::path::Path>,
) -> (u32, Vec<String>, Option<String>) {
    const EMBEDDED_POLICY: &str = include_str!("../../../../../configs/CleanupPolicy.json");

    if let Some(directory) = config_directory {
        let path = directory.join("CleanupPolicy.json");
        if !path.is_file() {
            return (
                7,
                Vec::new(),
                Some(format!(
                    "显式配置目录缺少 CleanupPolicy.json：{}",
                    directory.display()
                )),
            );
        }
        return match std::fs::read_to_string(&path)
            .map_err(|error| format!("读取 {} 失败：{error}", path.display()))
            .and_then(|json| parse_cleanup_policy(&json))
        {
            Ok((days, categories)) => (days, categories, None),
            Err(reason) => (7, Vec::new(), Some(reason)),
        };
    }

    let mut paths = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        for ancestor in executable
            .parent()
            .into_iter()
            .flat_map(std::path::Path::ancestors)
        {
            paths.push(ancestor.join("configs").join("CleanupPolicy.json"));
            paths.push(ancestor.join("config").join("CleanupPolicy.json"));
        }
    }
    if let Ok(current) = std::env::current_dir() {
        paths.push(current.join("configs").join("CleanupPolicy.json"));
        paths.push(current.join("config").join("CleanupPolicy.json"));
    }
    for path in paths {
        if path.is_file() {
            let result = std::fs::read_to_string(&path)
                .map_err(|error| format!("读取 {} 失败：{error}", path.display()))
                .and_then(|json| parse_cleanup_policy(&json));
            return match result {
                Ok((days, categories)) => (days, categories, None),
                Err(reason) => (7, Vec::new(), Some(reason)),
            };
        }
    }
    match parse_cleanup_policy(EMBEDDED_POLICY) {
        Ok((days, categories)) => (days, categories, None),
        Err(reason) => (
            7,
            Vec::new(),
            Some(format!("内置 CleanupPolicy.json 解析失败：{reason}")),
        ),
    }
}

#[cfg(windows)]
fn parse_cleanup_policy(json: &str) -> Result<(u32, Vec<String>), String> {
    let policy: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| format!("CleanupPolicy.json 格式错误：{error}"))?;
    let days = policy
        .get("minimumAgeDays")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(7)
        .min(u64::from(u32::MAX)) as u32;
    let categories = policy
        .get("enabledCategories")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect();
    Ok((days, categories))
}

#[cfg(windows)]
fn append_cleanup_candidates(
    root: &str,
    category: &str,
    cutoff: std::time::SystemTime,
    candidates: &mut Vec<CleanupCandidate>,
    scan_errors: &mut Vec<String>,
) {
    append_cleanup_candidates_matching(root, category, cutoff, |_| true, candidates, scan_errors);
}

#[cfg(windows)]
fn append_cleanup_candidates_matching(
    root: &str,
    category: &str,
    cutoff: std::time::SystemTime,
    matches_file: impl Fn(&std::path::Path) -> bool,
    candidates: &mut Vec<CleanupCandidate>,
    scan_errors: &mut Vec<String>,
) {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

    let root_path = std::path::PathBuf::from(root);
    let root_wide = root.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let root_attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(root_wide.as_ptr())) };
    if root_attributes == u32::MAX {
        scan_errors.push(format!("读取目录属性失败：{root}"));
        return;
    }
    if root_attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        scan_errors.push(format!("清理根目录为重解析点，已跳过扫描：{root}"));
        return;
    }
    let mut pending = vec![root_path];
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
            if attributes == u32::MAX {
                scan_errors.push(format!("读取文件属性失败：{}", path.display()));
                continue;
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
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
                pending.push(path);
                continue;
            }
            if !matches_file(&path) {
                continue;
            }
            let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
            if modified > cutoff {
                continue;
            }
            let path_text = path.to_string_lossy().into_owned();
            let relative_path = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .trim_start_matches(['\\', '/'])
                .to_owned();
            candidates.push(CleanupCandidate {
                category: category.to_owned(),
                root_path: root.to_owned(),
                path: path_text,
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
fn is_thumbnail_cache_database(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|name| {
            name.to_ascii_lowercase().starts_with("thumbcache")
                && path
                    .extension()
                    .and_then(std::ffi::OsStr::to_str)
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("db"))
        })
}

#[cfg(windows)]
pub(super) fn normalize_path(path: &str) -> Option<String> {
    use std::path::{Component, Path, PathBuf};
    let path = Path::new(path);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Some(normalized.to_string_lossy().into_owned())
}

#[cfg(windows)]
fn path_within_root(candidate: &str, root: &str) -> bool {
    let root = root.trim_end_matches(['\\', '/']).to_lowercase();
    let candidate = candidate.trim_end_matches(['\\', '/']).to_lowercase();
    candidate == root || candidate.starts_with(&(root + "\\"))
}

#[cfg(all(test, windows))]
mod tests {
    use super::parse_cleanup_policy;

    #[test]
    fn parses_cleanup_age_and_enabled_categories() {
        let (age, categories) = parse_cleanup_policy(
            r#"{"minimumAgeDays":14,"enabledCategories":["UserTemp","WindowsTemp"]}"#,
        )
        .expect("valid cleanup policy parses");
        assert_eq!(age, 14);
        assert_eq!(categories, ["UserTemp", "WindowsTemp"]);
    }

    #[test]
    fn ccleaner_gpu_cache_categories_are_available_for_opt_in_policy() {
        let policy = r#"{"minimumAgeDays":7,"enabledCategories":[
            "CCleanerGpuD3D",
            "CCleanerGpuNvidiaDx",
            "CCleanerGpuNvidiaGl",
            "CCleanerGpuNvidiaCompute",
            "CCleanerGpuNvidiaProgramData",
            "CCleanerGpuAmdDx",
            "CCleanerGpuAmdGl",
            "CCleanerThumbnailCache",
            "CCleanerBrowserEdgeCache",
            "CCleanerBrowserEdgeCodeCache",
            "CCleanerBrowserChromeCache",
            "CCleanerBrowserChromeCodeCache",
            "CCleanerGameSteamShader"
        ]}"#;
        let (_, categories) = parse_cleanup_policy(policy).expect("enabled categories parse");
        for category in [
            "CCleanerGpuD3D",
            "CCleanerGpuNvidiaDx",
            "CCleanerGpuNvidiaGl",
            "CCleanerGpuNvidiaCompute",
            "CCleanerGpuNvidiaProgramData",
            "CCleanerGpuAmdDx",
            "CCleanerGpuAmdGl",
            "CCleanerThumbnailCache",
            "CCleanerBrowserEdgeCache",
            "CCleanerBrowserEdgeCodeCache",
            "CCleanerBrowserChromeCache",
            "CCleanerBrowserChromeCodeCache",
            "CCleanerGameSteamShader",
        ] {
            assert!(categories.iter().any(|enabled| enabled == category));
        }
    }

    #[test]
    fn thumbnail_cache_filter_accepts_only_thumbcache_database_names() {
        use super::is_thumbnail_cache_database;
        use std::path::Path;

        assert!(is_thumbnail_cache_database(Path::new("thumbcache_32.db")));
        assert!(is_thumbnail_cache_database(Path::new("ThumbCache_idx.db")));
        assert!(!is_thumbnail_cache_database(Path::new("iconcache.db")));
        assert!(!is_thumbnail_cache_database(Path::new("thumbcache_32.bin")));
    }

    #[test]
    fn malformed_cleanup_policy_is_reported() {
        let error = parse_cleanup_policy("{").expect_err("invalid JSON is rejected");
        assert!(error.contains("CleanupPolicy.json 格式错误"));
    }

    #[test]
    fn custom_rule_glob_supports_legacy_wildcards_and_character_classes() {
        use super::wildcard_matches;

        assert!(wildcard_matches("cache-*.tmp", "Cache-a.tmp"));
        assert!(wildcard_matches("thumbcache_[0-9].db", "ThumbCache_3.db"));
        assert!(wildcard_matches("file-?.log", "file-a.log"));
        assert!(!wildcard_matches("[!a].tmp", "a.tmp"));
        assert!(!wildcard_matches("cache-*.tmp", "cache-a.bin"));
    }

    #[test]
    fn custom_rule_protection_blocks_system_roots_but_allows_explicit_temp_subroots() {
        use super::is_protected_custom_cleanup_root;
        use std::path::PathBuf;

        let windows = std::env::var_os("windir")
            .or_else(|| std::env::var_os("SystemRoot"))
            .expect("Windows root is set");
        let windows = PathBuf::from(windows);
        assert!(is_protected_custom_cleanup_root(&windows));
        assert!(is_protected_custom_cleanup_root(&windows.join("System32")));
        assert!(!is_protected_custom_cleanup_root(&windows.join("Temp")));
        assert!(!is_protected_custom_cleanup_root(
            &windows.join("Logs").join("CBS")
        ));
    }

    #[test]
    fn custom_directory_and_glob_rules_collect_only_allowed_file_candidates() {
        use super::append_custom_rule_candidates;
        use app_core::ccleaner_rules::{CcleanerRule, CleanupRuleKind};
        use std::time::{SystemTime, UNIX_EPOCH};

        let root = std::env::temp_dir().join(format!(
            "antidefender-ccleaner-rules-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock is after epoch")
                .as_nanos()
        ));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("create custom rule fixture");
        std::fs::write(root.join("match-1.tmp"), b"one").expect("create glob match");
        std::fs::write(root.join("skip.bin"), b"two").expect("create glob non-match");
        std::fs::write(nested.join("nested.tmp"), b"three").expect("create nested file");

        let mut candidates = Vec::new();
        let mut scan_errors = Vec::new();
        let glob = CcleanerRule {
            name: "only tmp".into(),
            path: root.to_string_lossy().into_owned(),
            kind: CleanupRuleKind::Glob,
            enabled: true,
            is_custom: true,
            note: String::new(),
            pattern: "*.tmp".into(),
        };
        append_custom_rule_candidates(
            &glob,
            "CCleanerCustomRule00000",
            &mut candidates,
            &mut scan_errors,
        )
        .expect("scan glob rule");
        let paths = candidates
            .iter()
            .map(|candidate| candidate.path.as_str())
            .collect::<Vec<_>>();
        assert!(paths.contains(&root.join("match-1.tmp").to_string_lossy().as_ref()));
        assert!(!paths.contains(&root.join("skip.bin").to_string_lossy().as_ref()));
        assert!(!paths.contains(&nested.join("nested.tmp").to_string_lossy().as_ref()));

        candidates.clear();
        let directory = CcleanerRule {
            kind: CleanupRuleKind::Directory,
            pattern: String::new(),
            ..glob
        };
        append_custom_rule_candidates(
            &directory,
            "CCleanerCustomRule00001",
            &mut candidates,
            &mut scan_errors,
        )
        .expect("scan directory rule");
        assert_eq!(candidates.len(), 3);
        assert!(
            scan_errors.is_empty(),
            "unexpected scan errors: {scan_errors:?}"
        );
        std::fs::remove_dir_all(root).expect("remove custom rule fixture");
    }

    #[test]
    fn browser_cache_scan_includes_only_profiles_with_preferences_markers() {
        use super::append_browser_profile_cache_candidates;
        use std::time::{Duration, SystemTime};

        let root = std::env::temp_dir().join(format!(
            "antidefender-browser-cache-profiles-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .expect("clock is after epoch")
                .as_nanos()
        ));
        let user_data = root.join("User Data");
        let default_cache = user_data.join("Default").join("Cache");
        let profile_cache = user_data.join("Profile 1").join("Cache");
        let incomplete_cache = user_data.join("Incomplete").join("Cache");
        for cache in [&default_cache, &profile_cache, &incomplete_cache] {
            std::fs::create_dir_all(cache).expect("create profile cache");
            std::fs::write(cache.join("entry.bin"), b"cache").expect("create cache candidate");
        }
        std::fs::write(user_data.join("Default").join("Preferences"), b"{}")
            .expect("create default profile marker");
        std::fs::write(user_data.join("Profile 1").join("Preferences"), b"{}")
            .expect("create secondary profile marker");

        let mut candidates = Vec::new();
        let mut scan_errors = Vec::new();
        append_browser_profile_cache_candidates(
            &user_data.to_string_lossy(),
            "Cache",
            "CCleanerBrowserChromeCache",
            &root.to_string_lossy(),
            SystemTime::now() + Duration::from_secs(60),
            &mut candidates,
            &mut scan_errors,
        );

        let paths = candidates
            .iter()
            .map(|candidate| candidate.path.as_str())
            .collect::<Vec<_>>();
        assert!(paths.contains(&default_cache.join("entry.bin").to_string_lossy().as_ref()));
        assert!(paths.contains(&profile_cache.join("entry.bin").to_string_lossy().as_ref()));
        assert!(!paths.contains(
            &incomplete_cache
                .join("entry.bin")
                .to_string_lossy()
                .as_ref()
        ));
        assert!(
            scan_errors.is_empty(),
            "unexpected scan errors: {scan_errors:?}"
        );

        std::fs::remove_dir_all(root).expect("remove browser cache fixture");
    }
}
