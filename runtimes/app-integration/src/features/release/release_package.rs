use app_core::android_app_update::ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION;
use app_core::android_recipe::ANDROID_RECIPE_CATALOG_SCHEMA_VERSION;
use app_core::error::AppError;
use app_core::win11_debloat::{
    parse_win11_debloat_app_catalog, parse_win11_debloat_catalog,
    parse_win11_debloat_default_settings,
};
use app_core::win11_debloat_regfile::{
    parse_win11_debloat_regfile, MAX_WIN11_DEBLOAT_REGFILE_BYTES,
};
use app_platform_windows::sha256_file;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

const ANDROID_SOURCE_REVISION: &str = "ed1cef11e955262caef20a4a90a7c7fe933f816c";
const ANDROID_LICENSE_SHA256: &str =
    "5ca2920d4f56954100c8f365461aba7b6c6154da49734f7b2703d9275ad49d11";
// Git stores the reviewed CRLF license as LF in the index.
fn matches_android_license(hash: &str) -> bool {
    const LF_SHA256: &str = "1126322e2cc8d165adc4c792eeb195717de2bcc7b39be1ce77959d78e87ef685";
    hash.eq_ignore_ascii_case(ANDROID_LICENSE_SHA256) || hash.eq_ignore_ascii_case(LF_SHA256)
}

const ANDROID_PLATFORM_TOOLS_SHA256: &str =
    "45f4d63113e895ebde0c90f194099a4676b6ac653bd28d54314a9e022bbc1a99";
const ANDROID_PLATFORM_TOOLS_FILE_SHA256: [(&str, &str); 3] = [
    (
        "platform-tools/adb.exe",
        "b4a6b455702684652cccf7b46258b29e653538904359a58fd4931cf3ef286b3f",
    ),
    (
        "platform-tools/AdbWinApi.dll",
        "c1d653030b4bde65d3e07e4d0b0979e17be56df1436cdd15528630f27808050d",
    ),
    (
        "platform-tools/AdbWinUsbApi.dll",
        "0710e894d9b40f71a670c13c694079d564c92c1279da382cfe4850983aaebe1b",
    ),
];
const SHA_MANIFEST_NAME: &str = "Sha256Sums.txt";
const MAX_RELEASE_FILES: usize = 100_000;
const MAX_JSON_BYTES: u64 = 32 * 1024 * 1024;
const RELEASE_CONFIG_PATHS: [&str; 18] = [
    "configs/CleanupPolicy.json",
    "configs/MapleMono.json",
    "configs/MigrationAllowlist.json",
    "configs/MigrationAllowlistExample.json",
    "configs/ReleaseNotes.json",
    "configs/SoftInfo.json",
    "configs/Win11UpgradeCompatibility.json",
    "configs/android/platform-tools.json",
    "configs/android/usb-driver-sources.json",
    "configs/android-cleanad/package-policy.json",
    "configs/android-cleanad/recipe-catalog.json",
    "configs/android-cleanad/help.md",
    "configs/android-cleanad/help.en.md",
    "configs/android-cleanad/help.zh-TW.md",
    "configs/android-cleanad/prompts/android-settings-guide.en.md",
    "configs/android-cleanad/prompts/android-settings-guide.zh-TW.md",
    "configs/android-cleanad/prompts/android-settings-guide.zh-CN.md",
    "configs/android-cleanad/UPSTREAM.md",
];

/// Paths to freshly built GUI and CLI executables. Both must be inside the repository's Cargo
/// output tree and have the expected Cargo binary names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseExecutables {
    pub gui: PathBuf,
    pub cli: PathBuf,
}

/// Summary of the allowlisted staging tree and its verified SHA-256 manifest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseStageSummary {
    pub version: String,
    pub file_count: usize,
    pub sha256_covered: usize,
    pub clamav_signatures: usize,
    pub yara_rules_version: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReleasePackageService;

impl ReleasePackageService {
    /// Validates the Android source inputs and pinned metadata consumed by a main build before
    /// any executable deployment or root hash-manifest update can occur.
    pub fn validate_build_inputs(project_root: &Path) -> Result<(), AppError> {
        let root = canonical_project_root(project_root)?;
        validate_android_build_inputs(&root)
    }

    /// Copies only the release allowlist into an existing, empty staging directory, writes the
    /// SHA-256 manifest, and validates the resulting package tree. This function never removes
    /// the staging directory or any input. Its caller owns and cleans up its unique temporary
    /// stage after success or failure.
    pub fn stage_and_validate(
        project_root: &Path,
        stage_root: &Path,
        executables: Option<&ReleaseExecutables>,
    ) -> Result<ReleaseStageSummary, AppError> {
        let root = canonical_project_root(project_root)?;
        let stage = validate_stage_location(&root, stage_root)?;
        if fs::read_dir(&stage)
            .map_err(|error| io_error("读取发行暂存目录失败", error))?
            .next()
            .is_some()
        {
            return Err(AppError::new("发行暂存目录必须为空；未覆盖其中的文件。"));
        }

        let source_version = read_release_version(&root.join("configs/SoftInfo.json"))?;
        copy_release_payload(&root, &stage, executables)?;
        write_upstream_metadata(&stage)?;
        validate_prepared_assets(&stage)?;
        write_sha_manifest(&stage)?;
        let summary = Self::validate_stage(&root, &stage)?;
        if summary.version != source_version {
            return Err(AppError::new(
                "项目 SoftInfo.json 版本在暂存期间发生变化；暂存校验失败。",
            ));
        }
        Ok(summary)
    }

    /// Validates a stage tree without modifying it. The directory must be the direct child of
    /// `outputs` named `release-staging-*`, and all staged files must match the release allowlist.
    pub fn validate_stage(
        project_root: &Path,
        stage_root: &Path,
    ) -> Result<ReleaseStageSummary, AppError> {
        let root = canonical_project_root(project_root)?;
        let stage = validate_stage_location(&root, stage_root)?;
        reject_reparse_tree(&stage)?;
        validate_release_paths(&stage)?;
        let version = read_release_version(&stage.join("configs/SoftInfo.json"))?;
        let source_version = read_release_version(&root.join("configs/SoftInfo.json"))?;
        if version != source_version {
            return Err(AppError::new("暂存 SoftInfo.json 与项目发行版本不一致。"));
        }
        validate_required_payload(&stage)?;
        let signatures = clamav_signature_paths(&stage.join("databases/clamAv/current"))?;
        let yara_rules_version = validate_yara_payload(&stage)?;
        validate_android_payload(&stage)?;
        let file_hashes = release_file_hashes(&stage)?;
        validate_sha_manifest(&stage, &file_hashes)?;
        let file_count = walk_regular_files(&stage)?.len();
        Ok(ReleaseStageSummary {
            version,
            file_count,
            sha256_covered: file_hashes.len(),
            clamav_signatures: signatures.len(),
            yara_rules_version,
        })
    }
}

fn canonical_project_root(project_root: &Path) -> Result<PathBuf, AppError> {
    if !project_root.is_absolute() {
        return Err(AppError::new("发行项目根目录必须是绝对路径。"));
    }
    reject_reparse_ancestors(project_root)?;
    let root = project_root
        .canonicalize()
        .map_err(|error| io_error("解析发行项目根目录失败", error))?;
    if !root.is_dir() {
        return Err(AppError::new("发行项目根路径不是目录。"));
    }
    Ok(root)
}

fn validate_stage_location(root: &Path, stage_root: &Path) -> Result<PathBuf, AppError> {
    if !stage_root.is_absolute() {
        return Err(AppError::new("发行暂存目录必须是绝对路径。"));
    }
    reject_reparse_ancestors(stage_root)?;
    let stage = stage_root
        .canonicalize()
        .map_err(|error| io_error("解析发行暂存目录失败", error))?;
    let output_root = root.join("outputs");
    reject_reparse_ancestors(&output_root)?;
    let output_root = output_root
        .canonicalize()
        .map_err(|error| io_error("解析 outputs 目录失败", error))?;
    if stage.parent() != Some(output_root.as_path())
        || !stage
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("release-staging-"))
        || !stage.is_dir()
    {
        return Err(AppError::new(
            "发行暂存目录必须是 outputs 下的 release-staging-* 子目录。",
        ));
    }
    Ok(stage)
}

fn copy_release_payload(
    root: &Path,
    stage: &Path,
    executables: Option<&ReleaseExecutables>,
) -> Result<(), AppError> {
    copy_regular_file(root, &root.join("README.md"), &stage.join("README.md"))?;

    let (gui, cli) = resolve_executables(root, executables)?;
    copy_regular_file(root, &gui, &stage.join("AntiDefender.exe"))?;
    copy_regular_file(root, &cli, &stage.join("antidefender-cli.exe"))?;

    copy_tree(root, &root.join("assets"), &stage.join("assets"), |_| true)?;
    validate_release_config_tree(root)?;
    copy_tree(
        root,
        &root.join("configs"),
        &stage.join("configs"),
        is_release_config_source_copy_path,
    )?;
    copy_selected_scripts(root, stage)?;
    copy_runtime_modules(root, stage)?;
    copy_license_payload(root, stage)?;
    copy_database_payload(root, stage)?;
    copy_clamav_source_archive(root, stage)?;
    Ok(())
}

fn resolve_executables(
    root: &Path,
    executables: Option<&ReleaseExecutables>,
) -> Result<(PathBuf, PathBuf), AppError> {
    let (gui, cli) = match executables {
        Some(executables) => (executables.gui.clone(), executables.cli.clone()),
        None => (
            root.join("AntiDefender.exe"),
            root.join("antidefender-cli.exe"),
        ),
    };
    let mut resolved = Vec::with_capacity(2);
    for (path, expected_name) in [(&gui, "antidefender.exe"), (&cli, "antidefender-cli.exe")] {
        if !path.is_absolute() {
            return Err(AppError::new("Cargo 发行产物路径必须是绝对路径。"));
        }
        reject_reparse_ancestors(path)?;
        let canonical = path
            .canonicalize()
            .map_err(|error| io_error("解析 Cargo 发行产物失败", error))?;
        if !canonical.is_file()
            || canonical
                .file_name()
                .and_then(|name| name.to_str())
                .is_none_or(|name| !name.eq_ignore_ascii_case(expected_name))
            || fs::metadata(&canonical)
                .map_err(|error| io_error("读取 Cargo 发行产物失败", error))?
                .len()
                == 0
        {
            return Err(AppError::new("Cargo 发行产物缺失、为空或名称不匹配。"));
        }
        if executables.is_some() {
            let cargo_root = root.join("outputs/cargo-target");
            let cargo_root = cargo_root
                .canonicalize()
                .map_err(|error| io_error("解析 Cargo 输出目录失败", error))?;
            if !canonical.starts_with(&cargo_root) {
                return Err(AppError::new(
                    "Cargo 发行产物必须位于仓库 outputs/cargo-target 下。",
                ));
            }
            let relative = canonical
                .strip_prefix(&cargo_root)
                .map_err(|_| AppError::new("Cargo 发行产物路径无效。"))?;
            let components = relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>();
            if components.len() != 3
                || components[0] != "x86_64-pc-windows-gnu"
                || components[1] != "release"
            {
                return Err(AppError::new(
                    "Cargo 发行产物必须来自 x86_64-pc-windows-gnu/release。",
                ));
            }
        } else if !canonical.starts_with(root) {
            return Err(AppError::new("根目录发行产物不在项目目录内。"));
        }
        resolved.push(canonical);
    }
    let mut resolved = resolved.into_iter();
    let gui = resolved
        .next()
        .ok_or_else(|| AppError::new("GUI 发行产物缺失。"))?;
    let cli = resolved
        .next()
        .ok_or_else(|| AppError::new("CLI 发行产物缺失。"))?;
    Ok((gui, cli))
}

fn copy_selected_scripts(root: &Path, stage: &Path) -> Result<(), AppError> {
    let win11_source = root.join("scripts/thirdParty/win11Debloat/Config");
    for name in ["Apps.json", "DefaultSettings.json", "Features.json"] {
        copy_regular_file(
            root,
            &win11_source.join(name),
            &stage
                .join("scripts/thirdParty/win11Debloat/Config")
                .join(name),
        )?;
    }
    copy_win11_debloat_registry_resources(root, stage)?;

    let cleaner_source = root.join("scripts/cCleanerPlus/upstream/config");
    let mut cleaner_files = list_regular_files(&cleaner_source)?;
    cleaner_files.sort();
    if cleaner_files.len() != 10
        || cleaner_files
            .iter()
            .any(|path| path.extension().and_then(|ext| ext.to_str()) != Some("json"))
    {
        return Err(AppError::new(
            "C Cleaner Plus Rust 规则包必须恰好包含 10 个 JSON 文件。",
        ));
    }
    for source in cleaner_files {
        let name = source
            .file_name()
            .ok_or_else(|| AppError::new("C Cleaner Plus 规则文件名无效。"))?;
        copy_regular_file(
            root,
            &source,
            &stage
                .join("scripts/cCleanerPlus/upstream/config")
                .join(name),
        )?;
    }
    Ok(())
}

fn copy_win11_debloat_registry_resources(root: &Path, stage: &Path) -> Result<(), AppError> {
    let config_directory = root.join("scripts/thirdParty/win11Debloat/Config");
    let features_json = fs::read_to_string(config_directory.join("Features.json"))
        .map_err(|error| io_error("读取 Win11Debloat 功能目录失败", error))?;
    let catalog = parse_win11_debloat_catalog(&features_json)?;
    let source_directory = root.join("scripts/thirdParty/win11Debloat/Regfiles");
    let destination_directory = stage.join("scripts/thirdParty/win11Debloat/Regfiles");
    let mut copied = HashSet::new();

    for feature in &catalog.features {
        if let Some(filename) = &feature.registry_key {
            copy_win11_debloat_registry_reference(
                root,
                &source_directory,
                &destination_directory,
                filename,
                false,
                &mut copied,
            )?;
        }
        if let Some(filename) = &feature.registry_undo_key {
            copy_win11_debloat_registry_reference(
                root,
                &source_directory,
                &destination_directory,
                filename,
                true,
                &mut copied,
            )?;
        }
    }
    Ok(())
}

fn copy_win11_debloat_registry_reference(
    project_root: &Path,
    source_directory: &Path,
    destination_directory: &Path,
    filename: &str,
    undo: bool,
    copied: &mut HashSet<String>,
) -> Result<(), AppError> {
    let filename_path = Path::new(filename);
    if filename_path.components().count() != 1
        || filename_path.file_name().and_then(|name| name.to_str()) != Some(filename)
        || !filename.to_ascii_lowercase().ends_with(".reg")
    {
        return Err(AppError::new(
            "Win11Debloat 注册表资源必须是单层 .reg 文件名。",
        ));
    }

    let undo_source = source_directory.join("Undo").join(filename);
    let (source, relative_destination) = if undo {
        match fs::symlink_metadata(&undo_source) {
            Ok(_) => (undo_source, PathBuf::from("Undo").join(filename)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (source_directory.join(filename), PathBuf::from(filename))
            }
            Err(error) => return Err(io_error("读取 Win11Debloat 撤销资源失败", error)),
        }
    } else {
        (source_directory.join(filename), PathBuf::from(filename))
    };
    let relative_key = relative_destination.to_string_lossy().to_ascii_lowercase();
    if !copied.insert(relative_key) {
        return Ok(());
    }
    copy_regular_file(
        project_root,
        &source,
        &destination_directory.join(relative_destination),
    )
}

fn copy_runtime_modules(root: &Path, stage: &Path) -> Result<(), AppError> {
    let runtime_root = root.join("runtimes");
    for name in ["clamAv", "winget", "myFonts"] {
        let source = runtime_root.join(name);
        if !source.exists() {
            if name == "myFonts" {
                continue;
            }
            return Err(AppError::new("必要的发行运行时目录缺失。"));
        }
        copy_tree(root, &source, &stage.join("runtimes").join(name), |_| true)?;
    }
    let yara_source = runtime_root.join("yaraX");
    for name in ["LICENSE", "ThirdPartyNotices.txt"] {
        copy_regular_file(
            root,
            &yara_source.join(name),
            &stage.join("runtimes/yaraX").join(name),
        )?;
    }
    Ok(())
}

fn copy_license_payload(root: &Path, stage: &Path) -> Result<(), AppError> {
    let license_root = root.join("licenses");
    copy_regular_file(
        root,
        &license_root.join("ThirdPartyNotices.md"),
        &stage.join("licenses/ThirdPartyNotices.md"),
    )?;
    for name in [
        "AndroidAdCleaner-MIT.txt",
        "C-Cleaner-Plus-Apache-2.0.txt",
        "Kudu-MIT.txt",
        "WindowsClear-MIT.txt",
        "Win11Debloat-MIT.txt",
    ] {
        copy_regular_file(
            root,
            &license_root.join("third-party").join(name),
            &stage.join("licenses/third-party").join(name),
        )?;
    }
    for name in ["clamAv", "winget"] {
        let source = license_root.join("third-party/runtime").join(name);
        copy_tree(
            root,
            &source,
            &stage.join("licenses/third-party/runtime").join(name),
            |_| true,
        )?;
    }
    Ok(())
}

fn copy_database_payload(root: &Path, stage: &Path) -> Result<(), AppError> {
    let source_clam = root.join("databases/clamAv/current");
    let target_clam = stage.join("databases/clamAv/current");
    ensure_destination_directory(&target_clam, "创建 ClamAV 发行数据库目录失败")?;
    for base in ["main", "daily", "bytecode"] {
        let matches = list_regular_files(&source_clam)?
            .into_iter()
            .filter(|path| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(base))
                    && path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| {
                            extension.eq_ignore_ascii_case("cvd")
                                || extension.eq_ignore_ascii_case("cld")
                        })
            })
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(AppError::new(
                "ClamAV 数据库必须为 main、daily、bytecode 各提供一个 CVD/CLD 文件。",
            ));
        }
        let file_name = matches[0]
            .file_name()
            .ok_or_else(|| AppError::new("ClamAV 数据库文件名无效。"))?;
        copy_regular_file(root, &matches[0], &target_clam.join(file_name))?;
    }

    let database_root = root.join("databases/yaraX");
    let active_path = database_root.join("ActiveVersion.txt");
    let active = read_trimmed(&active_path, "YARA-X 活动规则指针无效。")?;
    validate_yara_active_id(&active)?;
    let target_root = stage.join("databases/yaraX");
    let target_version = target_root.join("versions").join(&active);
    ensure_destination_directory(&target_version, "创建 YARA-X 规则暂存目录失败")?;
    copy_regular_file(root, &active_path, &target_root.join("ActiveVersion.txt"))?;
    for file in ["yara-rules.yarc", "RuleDatabaseManifest.json", "LICENSE"] {
        copy_regular_file(
            root,
            &database_root.join("versions").join(&active).join(file),
            &target_version.join(file),
        )?;
    }
    Ok(())
}

fn copy_clamav_source_archive(root: &Path, stage: &Path) -> Result<(), AppError> {
    let version = read_trimmed(
        &root.join("runtimes/clamAv/ActiveVersion.txt"),
        "ClamAV 运行时活动版本无效。",
    )?;
    strict_version_parts(&version).ok_or_else(|| AppError::new("ClamAV 活动版本格式无效。"))?;
    let digits = version
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<String>();
    let name = format!("ClamAv{digits}Source.tar.gz");
    let source = root.join("downloads").join(&name);
    let target = stage.join("downloads").join(&name);
    copy_regular_file(root, &source, &target)?;
    Ok(())
}

fn write_upstream_metadata(stage: &Path) -> Result<(), AppError> {
    let tools = read_json(&stage.join("configs/android/platform-tools.json"))?;
    let version = string_field(&tools, "version")?;
    let url = string_field(&tools, "officialUrl")?;
    let hash = string_field(&tools, "sha256")?;
    let license = string_field(&tools, "license")?;
    let license_url = string_field(&tools, "licenseUrl")?;
    let text = format!(
        "# AndroidAdCleaner migration source\n\n- Repository: https://github.com/rddmwmddr/android-ad-cleaner\n- Upstream version marker: {ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION}\n- Reviewed revision: {ANDROID_SOURCE_REVISION}\n- License: MIT; full license is included at `licenses/third-party/AndroidAdCleaner-MIT.txt`.\n- Google Android Platform-Tools: version {version}\n- Archive: {url}\n- Archive SHA-256: {hash}\n- License: {license} ({license_url})\n"
    );
    write_new_file(
        &stage.join("configs/android-cleanad/UPSTREAM.md"),
        text.as_bytes(),
    )
}

fn validate_prepared_assets(stage: &Path) -> Result<(), AppError> {
    read_release_version(&stage.join("configs/SoftInfo.json"))?;
    validate_required_payload(stage)?;
    clamav_signature_paths(&stage.join("databases/clamAv/current"))?;
    validate_yara_payload(stage)?;
    validate_android_payload(stage)
}

fn validate_required_payload(stage: &Path) -> Result<(), AppError> {
    let required = [
        "AntiDefender.exe",
        "antidefender-cli.exe",
        "README.md",
        "assets/AntiDefenderIcon.ico",
        "assets/icon_antivirus.webp",
        "configs/SoftInfo.json",
        "configs/ReleaseNotes.json",
        "configs/CleanupPolicy.json",
        "configs/MapleMono.json",
        "configs/MigrationAllowlist.json",
        "configs/Win11UpgradeCompatibility.json",
        "runtimes/clamAv/clamscan.exe",
        "runtimes/clamAv/freshclam.exe",
        "runtimes/clamAv/ActiveVersion.txt",
        "runtimes/clamAv/COPYING.txt",
        "runtimes/clamAv/ThirdPartyNotices.txt",
        "runtimes/winget/Microsoft.DesktopAppInstaller_8wekyb3d8bbwe.msixbundle",
        "runtimes/winget/e53e159d00e04f729cc2180cffd1c02e_License1.xml",
        "runtimes/winget/ThirdPartyNotices.txt",
        "runtimes/winget/dependencies/x64/Microsoft.VCLibs.140.00_14.0.33519.0_x64.appx",
        "runtimes/winget/dependencies/x64/Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_x64.appx",
        "runtimes/winget/dependencies/x64/Microsoft.WindowsAppRuntime.1.8_8000.616.304.0_x64.appx",
        "runtimes/winget/dependencies/arm64/Microsoft.VCLibs.140.00_14.0.33519.0_arm64.appx",
        "runtimes/winget/dependencies/arm64/Microsoft.VCLibs.140.00.UWPDesktop_14.0.33728.0_arm64.appx",
        "runtimes/winget/dependencies/arm64/Microsoft.WindowsAppRuntime.1.8_8000.616.304.0_arm64.appx",
        "runtimes/yaraX/LICENSE",
        "runtimes/yaraX/ThirdPartyNotices.txt",
        "scripts/thirdParty/win11Debloat/Config/Apps.json",
        "scripts/thirdParty/win11Debloat/Config/DefaultSettings.json",
        "scripts/thirdParty/win11Debloat/Config/Features.json",
        "licenses/ThirdPartyNotices.md",
        "licenses/third-party/AndroidAdCleaner-MIT.txt",
        "licenses/third-party/C-Cleaner-Plus-Apache-2.0.txt",
        "licenses/third-party/Kudu-MIT.txt",
        "licenses/third-party/WindowsClear-MIT.txt",
        "licenses/third-party/Win11Debloat-MIT.txt",
        "licenses/third-party/runtime/clamAv/COPYING.txt",
        "licenses/third-party/runtime/clamAv/ThirdPartyNotices.txt",
        "licenses/third-party/runtime/winget/e53e159d00e04f729cc2180cffd1c02e_License1.xml",
        "licenses/third-party/runtime/winget/ThirdPartyNotices.txt",
        "configs/android/platform-tools.json",
        "configs/android/usb-driver-sources.json",
        "configs/android-cleanad/package-policy.json",
        "configs/android-cleanad/recipe-catalog.json",
        "configs/android-cleanad/help.md",
        "configs/android-cleanad/prompts/android-settings-guide.zh-CN.md",
        "configs/android-cleanad/UPSTREAM.md",
    ];
    for relative in required {
        let path = stage.join(relative);
        ensure_regular_nonempty(&path, "发行包必需文件缺失或为空。")?;
    }
    validate_win11_debloat_release_payload(stage)?;

    let clam_version = read_trimmed(
        &stage.join("runtimes/clamAv/ActiveVersion.txt"),
        "ClamAV 运行时活动版本无效。",
    )?;
    let clam_parts = strict_version_parts(&clam_version)
        .ok_or_else(|| AppError::new("ClamAV 运行时活动版本格式无效。"))?;
    let source_name = format!(
        "ClamAv{}Source.tar.gz",
        clam_version
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
    );
    ensure_regular_nonempty(
        &stage.join("downloads").join(source_name),
        "与 ClamAV 运行时版本相符的源代码归档缺失。",
    )?;
    if version_parts_at_least(clam_parts, [1, 5, 0]) {
        ensure_regular_nonempty(
            &stage.join("runtimes/clamAv/certs/clamav.crt"),
            "ClamAV 运行时证书缺失。",
        )?;
    }

    let cleaner_packs = list_regular_files(&stage.join("scripts/cCleanerPlus/upstream/config"))?;
    if cleaner_packs.len() != 10
        || cleaner_packs
            .iter()
            .any(|path| path.extension().and_then(|ext| ext.to_str()) != Some("json"))
    {
        return Err(AppError::new(
            "发行包必须包含恰好 10 个 C Cleaner Plus Rust 规则 JSON。",
        ));
    }
    Ok(())
}

fn validate_win11_debloat_release_payload(stage: &Path) -> Result<(), AppError> {
    let config_directory = stage.join("scripts/thirdParty/win11Debloat/Config");
    let features_json = fs::read_to_string(config_directory.join("Features.json"))
        .map_err(|error| io_error("读取发行包 Win11Debloat 功能目录失败", error))?;
    let apps_json = fs::read_to_string(config_directory.join("Apps.json"))
        .map_err(|error| io_error("读取发行包 Win11Debloat 应用目录失败", error))?;
    let defaults_json = fs::read_to_string(config_directory.join("DefaultSettings.json"))
        .map_err(|error| io_error("读取发行包 Win11Debloat 默认设置失败", error))?;
    let catalog = parse_win11_debloat_catalog(&features_json)?;
    parse_win11_debloat_app_catalog(&apps_json)?;
    parse_win11_debloat_default_settings(&defaults_json)?;

    let registry_directory = stage.join("scripts/thirdParty/win11Debloat/Regfiles");
    let mut referenced = HashSet::new();
    for feature in &catalog.features {
        for (filename, undo) in [
            (feature.registry_key.as_deref(), false),
            (feature.registry_undo_key.as_deref(), true),
        ] {
            let Some(filename) = filename else {
                continue;
            };
            let path = resolve_win11_debloat_registry_file(&registry_directory, filename, undo)?;
            referenced.insert(relative_path(&registry_directory, &path)?.to_ascii_lowercase());
            validate_win11_debloat_registry_file(&path)?;
        }
    }
    for path in walk_regular_files(&registry_directory)? {
        let relative = relative_path(&registry_directory, &path)?.to_ascii_lowercase();
        if !referenced.contains(&relative) {
            return Err(AppError::new(
                "发行包含有未被 Win11Debloat 功能目录引用的注册表资源。",
            ));
        }
    }
    Ok(())
}

fn resolve_win11_debloat_registry_file(
    registry_directory: &Path,
    filename: &str,
    undo: bool,
) -> Result<PathBuf, AppError> {
    let filename_path = Path::new(filename);
    if filename_path.components().count() != 1
        || filename_path.file_name().and_then(|name| name.to_str()) != Some(filename)
        || !filename.to_ascii_lowercase().ends_with(".reg")
    {
        return Err(AppError::new("发行包 Win11Debloat 注册表资源路径无效。"));
    }
    let undo_path = registry_directory.join("Undo").join(filename);
    let path = if undo {
        match fs::symlink_metadata(&undo_path) {
            Ok(_) => undo_path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                registry_directory.join(filename)
            }
            Err(error) => return Err(io_error("读取发行包撤销注册表文件失败", error)),
        }
    } else {
        registry_directory.join(filename)
    };
    ensure_regular_nonempty(&path, "发行包缺少 Win11Debloat 注册表资源。")?;
    Ok(path)
}

fn validate_win11_debloat_registry_file(path: &Path) -> Result<(), AppError> {
    reject_reparse_ancestors(path)?;
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| io_error("读取发行包 Win11Debloat 注册表文件属性失败", error))?;
    if is_reparse(&metadata)
        || !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MAX_WIN11_DEBLOAT_REGFILE_BYTES as u64
    {
        return Err(AppError::new(
            "发行包 Win11Debloat 注册表文件为空、超限或不是普通文件。",
        ));
    }
    let bytes = fs::read(path).map_err(|error| io_error("读取发行包注册表文件失败", error))?;
    let contents = if bytes.starts_with(&[0xff, 0xfe]) {
        if bytes.len() % 2 != 0 {
            return Err(AppError::new("发行包注册表 UTF-16 文件长度无效。"));
        }
        let words = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        String::from_utf16(&words)
            .map_err(|_| AppError::new("发行包注册表 UTF-16 文件编码无效。"))?
    } else {
        let utf8 = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
        String::from_utf8(utf8.to_vec())
            .map_err(|_| AppError::new("发行包注册表 UTF-8 文件编码无效。"))?
    };
    if parse_win11_debloat_regfile(&contents)?.is_empty() {
        return Err(AppError::new("发行包 Win11Debloat 注册表文件没有操作。"));
    }
    Ok(())
}

fn validate_android_payload(stage: &Path) -> Result<(), AppError> {
    validate_android_configuration(stage)?;

    let android_license = stage.join("licenses/third-party/AndroidAdCleaner-MIT.txt");
    if !matches_android_license(&sha256_file(&android_license)?) {
        return Err(AppError::new(
            "AndroidAdCleaner MIT 许可证与固定上游版本不匹配。",
        ));
    }
    ensure_mit_license(
        &stage.join("licenses/third-party/Win11Debloat-MIT.txt"),
        "Win11Debloat MIT 许可证无效。",
    )?;
    Ok(())
}

fn validate_android_build_inputs(root: &Path) -> Result<(), AppError> {
    const REQUIRED_FILES: [&str; 8] = [
        "configs/android-cleanad/package-policy.json",
        "configs/android-cleanad/recipe-catalog.json",
        "configs/android-cleanad/help.md",
        "configs/android-cleanad/prompts/android-settings-guide.zh-CN.md",
        "configs/android-cleanad/UPSTREAM.md",
        "configs/android/platform-tools.json",
        "configs/android/usb-driver-sources.json",
        "licenses/third-party/AndroidAdCleaner-MIT.txt",
    ];
    const MAX_UPSTREAM_METADATA_BYTES: u64 = 64 * 1024;

    for relative in REQUIRED_FILES {
        let path = root.join(relative);
        reject_reparse_ancestors(&path)?;
        ensure_regular_nonempty(
            &path,
            "Rust 主程序构建缺少 Android 必需文件，或文件不是非空普通文件。",
        )?;
    }

    let upstream_path = root.join("configs/android-cleanad/UPSTREAM.md");
    let upstream_metadata = fs::symlink_metadata(&upstream_path)
        .map_err(|error| io_error("读取 Android 上游说明属性失败", error))?;
    if upstream_metadata.len() > MAX_UPSTREAM_METADATA_BYTES {
        return Err(AppError::new("Android 上游说明文件超出大小限制。"));
    }
    let upstream_text = fs::read_to_string(&upstream_path)
        .map_err(|error| io_error("读取 Android 上游说明失败", error))?;
    let license_path = root.join("licenses/third-party/AndroidAdCleaner-MIT.txt");
    let license_hash = sha256_file(&license_path)?;
    validate_android_source_attribution(&upstream_text, &license_hash)?;
    validate_android_configuration(root)
}

fn validate_android_source_attribution(
    upstream_text: &str,
    license_hash: &str,
) -> Result<(), AppError> {
    if !upstream_text.contains("https://github.com/rddmwmddr/android-ad-cleaner")
        || !upstream_text.contains(ANDROID_SOURCE_REVISION)
        || !upstream_text.contains("licenses/third-party/AndroidAdCleaner-MIT.txt")
    {
        return Err(AppError::new("Android 上游来源说明与固定迁移版本不匹配。"));
    }
    if !matches_android_license(license_hash) {
        return Err(AppError::new(
            "AndroidAdCleaner MIT 许可证与固定上游版本不匹配。",
        ));
    }
    Ok(())
}

fn validate_android_configuration(root: &Path) -> Result<(), AppError> {
    let policy = read_json(&root.join("configs/android-cleanad/package-policy.json"))?;
    let catalog = read_json(&root.join("configs/android-cleanad/recipe-catalog.json"))?;
    let tools = read_json(&root.join("configs/android/platform-tools.json"))?;
    let usb = read_json(&root.join("configs/android/usb-driver-sources.json"))?;

    validate_android_configuration_values(&policy, &catalog, &tools, &usb)
}

fn validate_android_configuration_values(
    policy: &Value,
    catalog: &Value,
    tools: &Value,
    usb: &Value,
) -> Result<(), AppError> {
    if number_field(policy, "schemaVersion")? != 1
        || string_field(policy, "sourceRevision")? != ANDROID_SOURCE_REVISION
        || number_field(catalog, "schemaVersion")?
            != u64::from(ANDROID_RECIPE_CATALOG_SCHEMA_VERSION)
        || string_field(catalog, "sourceRevision")? != ANDROID_SOURCE_REVISION
        || number_field(usb, "schemaVersion")? != 1
    {
        return Err(AppError::new("Android 发布配置版本或固定上游修订不匹配。"));
    }

    let recipes = catalog
        .get("recipes")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("Android 机型配方目录结构无效。"))?;
    let mut ids = HashSet::new();
    if recipes.len() != 38 {
        return Err(AppError::new("Android 机型配方必须恰好包含 38 条。"));
    }
    for recipe in recipes {
        let id = string_field(recipe, "id")?;
        if id.trim().is_empty()
            || !ids.insert(id.to_ascii_lowercase())
            || string_field(recipe, "sourceRevision")? != ANDROID_SOURCE_REVISION
        {
            return Err(AppError::new("Android 机型配方 ID 重复或来源修订不匹配。"));
        }
    }

    let vendors = usb
        .get("vendors")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("Android USB 来源目录结构无效。"))?;
    if vendors.is_empty() || vendors.len() > 64 {
        return Err(AppError::new("Android USB 来源条目数无效。"));
    }
    let mut vendor_ids = HashSet::new();
    for vendor in vendors {
        let id = string_field(vendor, "vendorId")?;
        let accepted_signers = vendor
            .get("acceptedSignerNames")
            .and_then(Value::as_array)
            .ok_or_else(|| AppError::new("Android USB 厂商签名者目录无效。"))?;
        if id.len() != 4
            || !id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !vendor_ids.insert(id.to_ascii_lowercase())
            || string_field(vendor, "displayName")?.trim().is_empty()
            || !string_field(vendor, "officialSourceUrl")?.starts_with("https://")
            || !string_field(vendor, "driverPageUrl")?.starts_with("https://")
            || accepted_signers.len() > 8
            || accepted_signers
                .iter()
                .any(|name| name.as_str().is_none_or(|name| name.trim().is_empty()))
        {
            return Err(AppError::new("Android USB 来源包含无效或重复厂商记录。"));
        }
    }

    let required_files = tools
        .get("requiredFiles")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::new("Google Platform-Tools 所需文件清单无效。"))?
        .iter()
        .map(|value| value.as_str().unwrap_or_default())
        .collect::<Vec<_>>();
    let required_file_hashes_match = tools
        .get("requiredFilesSha256")
        .and_then(Value::as_array)
        .is_some_and(|hashes| {
            hashes.len() == ANDROID_PLATFORM_TOOLS_FILE_SHA256.len()
                && hashes.iter().zip(ANDROID_PLATFORM_TOOLS_FILE_SHA256).all(
                    |(item, (expected_path, expected_hash))| {
                        item.get("path").and_then(Value::as_str) == Some(expected_path)
                            && item
                                .get("sha256")
                                .and_then(Value::as_str)
                                .is_some_and(|hash| hash.eq_ignore_ascii_case(expected_hash))
                    },
                )
        });
    if string_field(tools, "version")? != "37.0.1"
        || string_field(tools, "archiveFileName")? != "platform-tools_r37.0.1-win.zip"
        || string_field(tools, "officialUrl")?
            != "https://dl.google.com/android/repository/platform-tools_r37.0.1-win.zip"
        || !string_field(tools, "sha256")?.eq_ignore_ascii_case(ANDROID_PLATFORM_TOOLS_SHA256)
        || string_field(tools, "adbRelativePath")? != "platform-tools/adb.exe"
        || string_field(tools, "minimumAdbVersion")? != "1.0.41"
        || string_field(tools, "license")? != "Google Android SDK License"
        || !string_field(tools, "licenseUrl")?.starts_with("https://developer.android.com/")
        || required_files.as_slice()
            != [
                "platform-tools/adb.exe",
                "platform-tools/AdbWinApi.dll",
                "platform-tools/AdbWinUsbApi.dll",
            ]
            .as_slice()
        || !required_file_hashes_match
    {
        return Err(AppError::new(
            "Google Android Platform-Tools 版本、来源、哈希或许可元数据无效。",
        ));
    }

    Ok(())
}

fn validate_yara_payload(stage: &Path) -> Result<String, AppError> {
    let runtime_version = yara_x::VERSION;
    if strict_version_parts(runtime_version).is_none() {
        return Err(AppError::new("YARA-X 运行时活动版本格式无效。"));
    }
    let rules_id = read_trimmed(
        &stage.join("databases/yaraX/ActiveVersion.txt"),
        "YARA-X 规则活动版本无效。",
    )?;
    let (commit, rules_version) = validate_yara_active_id(&rules_id)?;
    if rules_version != runtime_version {
        return Err(AppError::new("YARA-X 规则版本与随包运行时版本不一致。"));
    }
    let version_root = stage.join("databases/yaraX/versions").join(&rules_id);
    let manifest = read_json(&version_root.join("RuleDatabaseManifest.json"))?;
    let manifest_commit = string_field(&manifest, "Commit")?;
    let manifest_version = string_field(&manifest, "YaraXVersion")?;
    let rule_count = number_field(&manifest, "RuleCount")?;
    let compiled_hash = string_field(&manifest, "CompiledRulesSha256")?;
    let archive_hash = string_field(&manifest, "ArchiveSha256")?;
    if !manifest_commit.eq_ignore_ascii_case(commit)
        || manifest_version != rules_version
        || rule_count == 0
        || string_field(&manifest, "License")? != "MIT"
        || string_field(&manifest, "LicensePath")? != "LICENSE"
        || !valid_sha256(compiled_hash)
        || !valid_sha256(archive_hash)
    {
        return Err(AppError::new("YARA-X 活动规则清单无效。"));
    }
    let license_path = version_root.join("LICENSE");
    ensure_regular_nonempty(&license_path, "YARA-X 规则许可证缺失。")?;
    let license = fs::read_to_string(&license_path)
        .map_err(|error| io_error("读取发行包 YARA-X 规则许可证失败", error))?;
    if !crate::yara_license::matches_upstream(&license) {
        return Err(AppError::new(
            "发行包 YARA-X 规则许可证与已复核的 ReversingLabs 原文不符。",
        ));
    }
    if !sha256_file(&version_root.join("yara-rules.yarc"))?.eq_ignore_ascii_case(compiled_hash) {
        return Err(AppError::new("YARA-X 编译规则库 SHA-256 校验失败。"));
    }
    Ok(rules_version.to_owned())
}

fn validate_yara_active_id(value: &str) -> Result<(&str, &str), AppError> {
    let (commit, version) = value
        .split_once('-')
        .ok_or_else(|| AppError::new("YARA-X 活动规则版本格式无效。"))?;
    if commit.len() != 40
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || strict_version_parts(version).is_none()
    {
        return Err(AppError::new("YARA-X 活动规则版本格式无效。"));
    }
    Ok((commit, version))
}

fn validate_release_paths(stage: &Path) -> Result<(), AppError> {
    let active_yara = read_trimmed(
        &stage.join("databases/yaraX/ActiveVersion.txt"),
        "YARA-X 规则活动版本无效。",
    )?;
    validate_yara_active_id(&active_yara)?;
    let clam_version = read_trimmed(
        &stage.join("runtimes/clamAv/ActiveVersion.txt"),
        "ClamAV 运行时活动版本无效。",
    )?;
    let clam_digits = clam_version
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<String>();
    let mut names = HashSet::new();
    for file in walk_regular_files(stage)? {
        let relative = relative_path(stage, &file)?;
        let key = relative.to_ascii_lowercase();
        if !names.insert(key) || !is_allowlisted_path(&relative, &active_yara, &clam_digits) {
            return Err(AppError::new("发行暂存目录含重复或未允许的文件路径。"));
        }
        const LFS_HEADER: &[u8] = b"version https://git-lfs.github.com/spec/";
        let mut header = Vec::with_capacity(LFS_HEADER.len());
        File::open(&file)
            .and_then(|f| f.take(LFS_HEADER.len() as u64).read_to_end(&mut header))
            .map_err(|error| io_error("读取发行文件头失败", error))?;
        if header == LFS_HEADER {
            return Err(AppError::new(format!(
                "发行暂存文件仍为 Git LFS 指针：{relative}"
            )));
        }
    }
    Ok(())
}

fn is_allowlisted_path(relative: &str, active_yara: &str, clam_digits: &str) -> bool {
    if matches!(
        relative,
        "AntiDefender.exe" | "antidefender-cli.exe" | "README.md" | "Sha256Sums.txt"
    ) {
        return true;
    }
    if relative.starts_with("assets/") {
        return true;
    }
    if is_release_config_path(relative) {
        return true;
    }
    if matches!(
        relative,
        "scripts/thirdParty/win11Debloat/Config/Apps.json"
            | "scripts/thirdParty/win11Debloat/Config/DefaultSettings.json"
            | "scripts/thirdParty/win11Debloat/Config/Features.json"
    ) || is_win11_debloat_registry_resource(relative)
        || (relative.starts_with("scripts/cCleanerPlus/upstream/config/")
            && relative.ends_with(".json")
            && !relative["scripts/cCleanerPlus/upstream/config/".len()..].contains('/'))
    {
        return true;
    }
    if ["clamAv", "winget", "myFonts"]
        .iter()
        .any(|name| relative.starts_with(&format!("runtimes/{name}/")))
    {
        return true;
    }
    if matches!(
        relative,
        "runtimes/yaraX/LICENSE" | "runtimes/yaraX/ThirdPartyNotices.txt"
    ) {
        return true;
    }
    if relative == "licenses/ThirdPartyNotices.md"
        || [
            "AndroidAdCleaner-MIT.txt",
            "C-Cleaner-Plus-Apache-2.0.txt",
            "Kudu-MIT.txt",
            "WindowsClear-MIT.txt",
            "Win11Debloat-MIT.txt",
        ]
        .iter()
        .any(|name| relative == format!("licenses/third-party/{name}"))
        || ["clamAv", "winget"]
            .iter()
            .any(|name| relative.starts_with(&format!("licenses/third-party/runtime/{name}/")))
    {
        return true;
    }
    if relative.starts_with("databases/clamAv/current/") {
        let leaf = relative["databases/clamAv/current/".len()..].to_ascii_lowercase();
        return ["main", "daily", "bytecode"]
            .iter()
            .any(|base| leaf == format!("{base}.cvd") || leaf == format!("{base}.cld"));
    }
    if relative == "databases/yaraX/ActiveVersion.txt"
        || relative == format!("databases/yaraX/versions/{active_yara}/yara-rules.yarc")
        || relative == format!("databases/yaraX/versions/{active_yara}/RuleDatabaseManifest.json")
        || relative == format!("databases/yaraX/versions/{active_yara}/LICENSE")
    {
        return true;
    }
    relative == format!("downloads/ClamAv{clam_digits}Source.tar.gz")
}

fn is_release_config_path(relative: &str) -> bool {
    RELEASE_CONFIG_PATHS.contains(&relative)
}

fn is_release_config_copy_path(relative: &Path) -> bool {
    let Some(relative) = relative.to_str() else {
        return false;
    };
    let full_path = format!("configs/{}", relative.replace('\\', "/"));
    let descendant_prefix = format!("{full_path}/");
    RELEASE_CONFIG_PATHS.iter().any(|allowed| {
        *allowed == full_path.as_str() || allowed.starts_with(descendant_prefix.as_str())
    })
}

fn is_release_config_source_copy_path(relative: &Path) -> bool {
    is_release_config_copy_path(relative) && relative != Path::new("android-cleanad/UPSTREAM.md")
}

fn validate_release_config_tree(root: &Path) -> Result<(), AppError> {
    let configs = root.join("configs");
    validate_source_path(root, &configs)?;
    for file in walk_regular_files(&configs)? {
        let relative = relative_path(&configs, &file)?;
        if relative == ".cargo"
            || relative.starts_with(".cargo/")
            || matches!(
                relative.as_str(),
                "AntiDefender.gitignore.source" | "AntiDefender.gitkeep.source"
            )
        {
            continue;
        }
        if !is_release_config_path(&format!("configs/{relative}")) {
            return Err(AppError::new("发行配置目录包含未列入发行清单的文件。"));
        }
    }
    Ok(())
}

fn is_win11_debloat_registry_resource(relative: &str) -> bool {
    let Some(resource) = relative.strip_prefix("scripts/thirdParty/win11Debloat/Regfiles/") else {
        return false;
    };
    let filename = resource.strip_prefix("Undo/").unwrap_or(resource);
    !filename.contains('/')
        && filename.to_ascii_lowercase().ends_with(".reg")
        && filename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn write_sha_manifest(stage: &Path) -> Result<(), AppError> {
    let hashes = release_file_hashes(stage)?;
    let mut text = String::new();
    for (path, hash) in hashes {
        text.push_str(&hash.to_ascii_uppercase());
        text.push_str(" *");
        text.push_str(&path.replace('/', "\\"));
        text.push('\n');
    }
    write_new_file(&stage.join(SHA_MANIFEST_NAME), text.as_bytes())
}

fn release_file_hashes(stage: &Path) -> Result<BTreeMap<String, String>, AppError> {
    let mut hashes = BTreeMap::new();
    for file in walk_regular_files(stage)? {
        let relative = relative_path(stage, &file)?;
        if relative == SHA_MANIFEST_NAME {
            continue;
        }
        if hashes.insert(relative, sha256_file(&file)?).is_some() {
            return Err(AppError::new("发行暂存目录中存在重复路径。"));
        }
    }
    if hashes.is_empty() || hashes.len() > MAX_RELEASE_FILES {
        return Err(AppError::new("发行包文件数无效。"));
    }
    Ok(hashes)
}

fn validate_sha_manifest(
    stage: &Path,
    expected: &BTreeMap<String, String>,
) -> Result<(), AppError> {
    let manifest_path = stage.join(SHA_MANIFEST_NAME);
    ensure_regular_nonempty(&manifest_path, "SHA-256 清单缺失或为空。")?;
    let text = fs::read_to_string(&manifest_path)
        .map_err(|error| io_error("读取 SHA-256 清单失败", error))?;
    let mut actual = BTreeMap::new();
    let mut folded = HashSet::new();
    for line in text.lines() {
        let (hash, path) = line
            .split_once(" *")
            .ok_or_else(|| AppError::new("SHA-256 清单行格式无效。"))?;
        let path = normalize_manifest_path(path)?;
        if !valid_sha256(hash) || !folded.insert(path.to_ascii_lowercase()) {
            return Err(AppError::new("SHA-256 清单包含无效哈希或重复路径。"));
        }
        actual.insert(path, hash.to_ascii_lowercase());
    }
    if actual.len() != expected.len()
        || expected.iter().any(|(path, hash)| {
            actual
                .get(path)
                .is_none_or(|actual_hash| !actual_hash.eq_ignore_ascii_case(hash))
        })
    {
        return Err(AppError::new("SHA-256 清单与发行文件内容不一致。"));
    }
    Ok(())
}

fn normalize_manifest_path(value: &str) -> Result<String, AppError> {
    if value.is_empty() || value.contains(':') || value.chars().any(char::is_control) {
        return Err(AppError::new("SHA-256 清单包含不安全路径。"));
    }
    let normalized = value.replace('\\', "/");
    let path = Path::new(&normalized);
    if normalized
        .split('/')
        .any(|component| component.is_empty() || component == "." || component == "..")
        || path.is_absolute()
        || path.components().any(|component| {
            !matches!(component, Component::Normal(_)) || component.as_os_str().is_empty()
        })
    {
        return Err(AppError::new("SHA-256 清单包含不安全路径。"));
    }
    Ok(normalized)
}

fn copy_tree(
    root: &Path,
    source: &Path,
    destination: &Path,
    include: impl Fn(&Path) -> bool + Copy,
) -> Result<(), AppError> {
    let mut entries_seen = 0usize;
    copy_tree_inner(
        root,
        source,
        destination,
        include,
        Path::new(""),
        0,
        &mut entries_seen,
    )
}

fn copy_tree_inner(
    root: &Path,
    source: &Path,
    destination: &Path,
    include: impl Fn(&Path) -> bool + Copy,
    relative_prefix: &Path,
    depth: usize,
    entries_seen: &mut usize,
) -> Result<(), AppError> {
    if depth > 64 {
        return Err(AppError::new("发行源目录层级超过上限。"));
    }
    validate_source_path(root, source)?;
    if !source.is_dir() {
        return Err(AppError::new("发行包所需目录缺失。"));
    }
    ensure_destination_directory(destination, "创建发行暂存子目录失败")?;
    let mut entries = fs::read_dir(source)
        .map_err(|error| io_error("读取发行源目录失败", error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| io_error("读取发行源目录失败", error))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        *entries_seen = (*entries_seen).saturating_add(1);
        if *entries_seen > MAX_RELEASE_FILES {
            return Err(AppError::new("发行源目录条目数超过上限。"));
        }
        let source_path = entry.path();
        let metadata = fs::symlink_metadata(&source_path)
            .map_err(|error| io_error("读取发行源文件属性失败", error))?;
        if is_reparse(&metadata) {
            return Err(AppError::new("发行源目录包含符号链接或重解析点。"));
        }
        let relative = source_path
            .strip_prefix(source)
            .map_err(|_| AppError::new("发行源相对路径越界。"))?;
        let filter_relative = relative_prefix.join(relative);
        if !include(&filter_relative) {
            continue;
        }
        let target = destination.join(relative);
        if metadata.is_dir() {
            copy_tree_inner(
                root,
                &source_path,
                &target,
                include,
                &filter_relative,
                depth + 1,
                entries_seen,
            )?;
        } else if metadata.is_file() {
            copy_regular_file(root, &source_path, &target)?;
        } else {
            return Err(AppError::new("发行源目录包含非普通文件项。"));
        }
    }
    Ok(())
}

fn copy_regular_file(root: &Path, source: &Path, destination: &Path) -> Result<(), AppError> {
    validate_source_path(root, source)?;
    let source_metadata =
        fs::symlink_metadata(source).map_err(|error| io_error("读取发行源文件失败", error))?;
    if is_reparse(&source_metadata) || !source_metadata.is_file() || source_metadata.len() == 0 {
        return Err(AppError::new("发行源文件缺失、为空或不是普通文件。"));
    }
    if let Some(parent) = destination.parent() {
        ensure_destination_directory(parent, "创建发行暂存目录失败")?;
    }
    let source_hash = sha256_file(source)?;
    let mut input = File::open(source).map_err(|error| io_error("打开发行源文件失败", error))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|error| io_error("创建发行暂存文件失败", error))?;
    std::io::copy(&mut input, &mut output)
        .map_err(|error| io_error("复制发行暂存文件失败", error))?;
    output
        .flush()
        .map_err(|error| io_error("刷新发行暂存文件失败", error))?;
    drop(output);
    if !sha256_file(destination)?.eq_ignore_ascii_case(&source_hash) {
        return Err(AppError::new(
            "发行源文件在复制过程中发生变化；暂存校验失败。",
        ));
    }
    Ok(())
}

fn validate_source_path(root: &Path, source: &Path) -> Result<(), AppError> {
    if !source.is_absolute() || !source.starts_with(root) {
        return Err(AppError::new("发行源路径必须位于项目根目录内。"));
    }
    reject_reparse_ancestors(source)?;
    Ok(())
}

fn reject_reparse_tree(root: &Path) -> Result<(), AppError> {
    let metadata =
        fs::symlink_metadata(root).map_err(|error| io_error("读取发行暂存目录属性失败", error))?;
    if is_reparse(&metadata) || !metadata.is_dir() {
        return Err(AppError::new("发行暂存目录不能是符号链接或重解析点。"));
    }
    for entry in fs::read_dir(root).map_err(|error| io_error("读取发行暂存目录失败", error))?
    {
        let entry = entry.map_err(|error| io_error("读取发行暂存项失败", error))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| io_error("读取发行暂存项属性失败", error))?;
        if is_reparse(&metadata) {
            return Err(AppError::new("发行暂存目录包含符号链接或重解析点。"));
        }
        if metadata.is_dir() {
            reject_reparse_tree(&entry.path())?;
        } else if !metadata.is_file() {
            return Err(AppError::new("发行暂存目录包含非普通文件项。"));
        }
    }
    Ok(())
}

fn reject_reparse_ancestors(path: &Path) -> Result<(), AppError> {
    for ancestor in path.ancestors() {
        if let Ok(metadata) = fs::symlink_metadata(ancestor) {
            if is_reparse(&metadata) {
                return Err(AppError::new("发行路径包含符号链接或重解析点。"));
            }
        }
    }
    Ok(())
}

fn walk_regular_files(root: &Path) -> Result<Vec<PathBuf>, AppError> {
    let mut files = Vec::new();
    walk_regular_files_inner(root, root, &mut files)?;
    if files.len() > MAX_RELEASE_FILES {
        return Err(AppError::new("发行暂存文件数超过上限。"));
    }
    files.sort();
    Ok(files)
}

fn walk_regular_files_inner(
    root: &Path,
    current: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), AppError> {
    for entry in fs::read_dir(current).map_err(|error| io_error("遍历发行暂存目录失败", error))?
    {
        let entry = entry.map_err(|error| io_error("遍历发行暂存目录失败", error))?;
        let path = entry.path();
        let metadata =
            fs::symlink_metadata(&path).map_err(|error| io_error("读取发行文件属性失败", error))?;
        if is_reparse(&metadata) {
            return Err(AppError::new("发行暂存目录包含符号链接或重解析点。"));
        }
        if metadata.is_dir() {
            walk_regular_files_inner(root, &path, files)?;
        } else if metadata.is_file() {
            if !path.starts_with(root) {
                return Err(AppError::new("发行暂存文件路径越界。"));
            }
            files.push(path);
            if files.len() > MAX_RELEASE_FILES {
                return Err(AppError::new("发行暂存文件数超过上限。"));
            }
        } else {
            return Err(AppError::new("发行暂存目录包含非普通文件项。"));
        }
    }
    Ok(())
}

fn list_regular_files(directory: &Path) -> Result<Vec<PathBuf>, AppError> {
    reject_reparse_ancestors(directory)?;
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).map_err(|error| io_error("读取规则目录失败", error))?
    {
        let entry = entry.map_err(|error| io_error("读取规则目录失败", error))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|error| io_error("读取规则文件属性失败", error))?;
        if is_reparse(&metadata) || !metadata.is_file() {
            return Err(AppError::new("规则目录包含非普通文件项。"));
        }
        files.push(entry.path());
        if files.len() > MAX_RELEASE_FILES {
            return Err(AppError::new("发行源目录条目数超过上限。"));
        }
    }
    Ok(files)
}

fn relative_path(root: &Path, path: &Path) -> Result<String, AppError> {
    path.strip_prefix(root)
        .map_err(|_| AppError::new("发行文件路径超出暂存目录。"))
        .map(|relative| {
            relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        })
}

fn read_release_version(path: &Path) -> Result<String, AppError> {
    let value = read_json(path)?;
    let version = string_field(&value, "softVersion")?;
    if !valid_release_version(version) {
        return Err(AppError::new("SoftInfo.json 中的发行版本格式无效。"));
    }
    Ok(version.to_owned())
}

fn valid_release_version(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut index = 0;
    let mut components = 0;
    loop {
        let start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if start == index {
            return false;
        }
        components += 1;
        if bytes.get(index) != Some(&b'.') {
            break;
        }
        if components == 4 {
            return false;
        }
        index += 1;
    }
    let suffix = &bytes[index..];
    if suffix.is_empty() {
        return true;
    }
    let suffix_body = if matches!(suffix[0], b'-' | b'+') {
        &suffix[1..]
    } else if suffix[0].is_ascii_alphabetic() {
        suffix
    } else {
        return false;
    };
    !suffix_body.is_empty()
        && suffix_body
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(byte))
}

fn strict_version_parts(value: &str) -> Option<[u32; 3]> {
    let mut parts = value.split('.');
    let result = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    if parts.next().is_some() {
        None
    } else {
        Some(result)
    }
}

fn version_parts_at_least(version: [u32; 3], minimum: [u32; 3]) -> bool {
    version >= minimum
}

fn clamav_signature_paths(directory: &Path) -> Result<Vec<PathBuf>, AppError> {
    let files = list_regular_files(directory)?;
    let mut found = Vec::new();
    for base in ["main", "daily", "bytecode"] {
        let matches = files
            .iter()
            .filter(|path| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(base))
                    && path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| {
                            extension.eq_ignore_ascii_case("cvd")
                                || extension.eq_ignore_ascii_case("cld")
                        })
                    && fs::metadata(path).is_ok_and(|metadata| metadata.len() > 0)
            })
            .cloned()
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(AppError::new(
                "发行包必须恰好包含 main、daily、bytecode 三个非空 ClamAV 签名库。",
            ));
        }
        found.push(matches[0].clone());
    }
    Ok(found)
}

fn read_json(path: &Path) -> Result<Value, AppError> {
    reject_reparse_ancestors(path)?;
    let metadata =
        fs::symlink_metadata(path).map_err(|error| io_error("读取发行 JSON 文件失败", error))?;
    if is_reparse(&metadata) || !metadata.is_file() {
        return Err(AppError::new("发行 JSON 路径不是普通文件。"));
    }
    if metadata.len() == 0 || metadata.len() > MAX_JSON_BYTES {
        return Err(AppError::new("发行 JSON 文件大小无效。"));
    }
    let text =
        fs::read_to_string(path).map_err(|error| io_error("读取发行 JSON 文件失败", error))?;
    serde_json::from_str(&text).map_err(|_| AppError::new("发行 JSON 文件格式无效。"))
}

fn string_field<'a>(value: &'a Value, name: &str) -> Result<&'a str, AppError> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::new("发行配置字段缺失或类型无效。"))
}

fn number_field(value: &Value, name: &str) -> Result<u64, AppError> {
    value
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| AppError::new("发行配置字段缺失或类型无效。"))
}

fn read_trimmed(path: &Path, error: &str) -> Result<String, AppError> {
    reject_reparse_ancestors(path)?;
    let metadata = fs::symlink_metadata(path).map_err(|_| AppError::new(error))?;
    if is_reparse(&metadata) || !metadata.is_file() {
        return Err(AppError::new(error));
    }
    let value = fs::read_to_string(path).map_err(|_| AppError::new(error))?;
    let value = value.trim();
    if value.is_empty() || value.len() > 256 || value.chars().any(char::is_control) {
        return Err(AppError::new(error));
    }
    Ok(value.to_owned())
}

fn ensure_regular_nonempty(path: &Path, error: &str) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| AppError::new(error))?;
    if is_reparse(&metadata) || !metadata.is_file() || metadata.len() == 0 {
        return Err(AppError::new(error));
    }
    Ok(())
}

fn ensure_mit_license(path: &Path, error: &str) -> Result<(), AppError> {
    ensure_regular_nonempty(path, error)?;
    let license = fs::read_to_string(path).map_err(|_| AppError::new(error))?;
    if !license.contains("MIT License")
        || !license.contains("Permission is hereby granted, free of charge")
        || !license.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
    {
        return Err(AppError::new(error));
    }
    Ok(())
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn path_starts_with_name(path: &Path, name: &str) -> bool {
    path.components().next().is_some_and(|component| {
        component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
    })
}

fn write_new_file(path: &Path, contents: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        ensure_destination_directory(parent, "创建发行配置目录失败")?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| io_error("创建发行暂存文件失败", error))?;
    file.write_all(contents)
        .map_err(|error| io_error("写入发行暂存文件失败", error))?;
    file.flush()
        .map_err(|error| io_error("刷新发行暂存文件失败", error))
}

fn ensure_destination_directory(path: &Path, message: &str) -> Result<(), AppError> {
    reject_reparse_ancestors(path)?;
    fs::create_dir_all(path).map_err(|error| io_error(message, error))?;
    reject_reparse_ancestors(path)
}

fn io_error(context: &str, error: std::io::Error) -> AppError {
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
    use super::{
        copy_tree, is_allowlisted_path, is_release_config_copy_path, is_release_config_path,
        is_release_config_source_copy_path, normalize_manifest_path, release_file_hashes,
        strict_version_parts, valid_release_version, validate_android_build_inputs,
        validate_android_configuration_values, validate_android_source_attribution,
        validate_release_config_tree, validate_sha_manifest, write_sha_manifest,
        ANDROID_LICENSE_SHA256, RELEASE_CONFIG_PATHS,
    };
    use serde_json::Value;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn create() -> Self {
            let path = std::env::temp_dir().join(format!(
                "AntiDefender-release-package-test-{}-{}",
                std::process::id(),
                TEST_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).expect("create isolated release package test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn android_build_values() -> (Value, Value, Value, Value) {
        (
            serde_json::from_str(include_str!(
                "../../../../../configs/android-cleanad/package-policy.json"
            ))
            .expect("checked-in package policy JSON"),
            serde_json::from_str(include_str!(
                "../../../../../configs/android-cleanad/recipe-catalog.json"
            ))
            .expect("checked-in Android recipe catalog JSON"),
            serde_json::from_str(include_str!(
                "../../../../../configs/android/platform-tools.json"
            ))
            .expect("checked-in Platform-Tools JSON"),
            serde_json::from_str(include_str!(
                "../../../../../configs/android/usb-driver-sources.json"
            ))
            .expect("checked-in USB driver sources JSON"),
        )
    }

    #[test]
    fn release_version_accepts_beta_and_rejects_invalid_tokens() {
        assert!(valid_release_version("1.0.6beta"));
        assert!(valid_release_version("1.2.3.4-rc.1"));
        assert!(!valid_release_version(""));
        assert!(!valid_release_version("1..3"));
        assert!(!valid_release_version("1.2.3/../../escape"));
    }

    #[test]
    fn strict_runtime_version_requires_three_numeric_components() {
        assert_eq!(strict_version_parts("1.22.1"), Some([1, 22, 1]));
        assert_eq!(strict_version_parts("1.22"), None);
        assert_eq!(strict_version_parts("1.22.1beta"), None);
    }

    #[test]
    fn sha_manifest_paths_reject_traversal_and_drive_prefixes() {
        assert_eq!(
            normalize_manifest_path(r"assets\icon.ico").unwrap(),
            "assets/icon.ico"
        );
        assert!(normalize_manifest_path("../outside.exe").is_err());
        assert!(normalize_manifest_path("C:/outside.exe").is_err());
        assert!(normalize_manifest_path("/outside.exe").is_err());
    }

    #[test]
    fn release_excludes_local_backups_reports_and_user_snapshots() {
        for relative in [
            "runtimes/backups/hosts/Hosts-example.bak",
            "runtimes/backups/legacy/restore.json",
            "runtimes/quarantine/item",
            "reports/scan.json",
            "Users/example/AppData/Local/settings.json",
            "home/example/.config/preferences.json",
        ] {
            assert!(!is_allowlisted_path(relative, "test", "123"), "{relative}");
        }
    }

    #[test]
    fn release_config_copy_and_stage_filters_share_the_exact_allowlist() {
        for allowed_path in RELEASE_CONFIG_PATHS {
            let relative = Path::new(allowed_path)
                .strip_prefix("configs")
                .expect("allowlisted release config is under configs");
            assert!(is_release_config_path(allowed_path), "{allowed_path}");
            assert!(is_release_config_copy_path(relative), "{allowed_path}");
            assert!(is_allowlisted_path(allowed_path, "", ""), "{allowed_path}");
            if allowed_path == "configs/android-cleanad/UPSTREAM.md" {
                assert!(!is_release_config_source_copy_path(relative));
            } else {
                assert!(
                    is_release_config_source_copy_path(relative),
                    "{allowed_path}"
                );
            }
        }

        for unlisted_path in [
            "configs/local-secret.json",
            "configs/android/local-secret.json",
            "configs/.cargo/config.toml",
        ] {
            assert!(!is_release_config_path(unlisted_path));
            assert!(!is_allowlisted_path(unlisted_path, "", ""));
        }
        assert!(!is_release_config_copy_path(Path::new(".cargo")));
        assert!(!is_release_config_copy_path(Path::new(
            "android/local-secret.json"
        )));
    }

    #[test]
    fn release_config_tree_rejects_unlisted_files_and_skips_cargo_settings() {
        let project_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        validate_release_config_tree(&project_root)
            .expect("checked-in release config tree matches its allowlist");

        let directory = TestDirectory::create();
        let configs = directory.0.join("configs");
        fs::create_dir_all(configs.join(".cargo")).expect("create configs fixture");
        fs::write(configs.join("SoftInfo.json"), b"{}\n").expect("write allowed fixture");
        fs::write(configs.join(".cargo/config.toml"), b"[build]\n")
            .expect("write local cargo config");
        validate_release_config_tree(&directory.0)
            .expect("local Cargo settings are excluded from release config inputs");

        fs::write(configs.join("local-secret.json"), b"{}\n")
            .expect("write unlisted config fixture");
        assert!(validate_release_config_tree(&directory.0).is_err());
    }

    #[test]
    fn config_copy_filter_uses_paths_relative_to_the_configs_root() {
        let directory = TestDirectory::create();
        let source = directory.0.join("configs");
        let destination = directory.0.join("stage/configs");
        for relative in [
            "SoftInfo.json",
            "android/platform-tools.json",
            "android-cleanad/help.md",
            "android-cleanad/prompts/android-settings-guide.zh-CN.md",
            "android-cleanad/UPSTREAM.md",
            ".cargo/config.toml",
            "local-secret.json",
        ] {
            let path = source.join(relative);
            fs::create_dir_all(path.parent().expect("fixture file parent"))
                .expect("create fixture config parent");
            fs::write(&path, b"fixture config\n").expect("write fixture config");
        }

        copy_tree(
            &directory.0,
            &source,
            &destination,
            is_release_config_source_copy_path,
        )
        .expect("copy allowlisted config files through nested directories");

        for relative in [
            "SoftInfo.json",
            "android/platform-tools.json",
            "android-cleanad/help.md",
            "android-cleanad/prompts/android-settings-guide.zh-CN.md",
        ] {
            assert!(destination.join(relative).is_file(), "{relative}");
        }
        for relative in [
            "android-cleanad/UPSTREAM.md",
            ".cargo/config.toml",
            "local-secret.json",
        ] {
            assert!(!destination.join(relative).exists(), "{relative}");
        }
    }

    #[test]
    fn android_build_inputs_accept_current_pins_and_reject_changed_metadata() {
        let (policy, catalog, tools, usb) = android_build_values();
        assert!(validate_android_configuration_values(&policy, &catalog, &tools, &usb).is_ok());

        let mut wrong_revision = policy.clone();
        wrong_revision["sourceRevision"] = Value::String("0".repeat(40));
        assert!(
            validate_android_configuration_values(&wrong_revision, &catalog, &tools, &usb).is_err()
        );

        let mut incomplete_catalog = catalog.clone();
        incomplete_catalog["recipes"].as_array_mut().unwrap().pop();
        assert!(
            validate_android_configuration_values(&policy, &incomplete_catalog, &tools, &usb)
                .is_err()
        );

        let mut duplicate_recipe_id = catalog.clone();
        let first_recipe_id = duplicate_recipe_id["recipes"][0]["id"].clone();
        duplicate_recipe_id["recipes"][1]["id"] = first_recipe_id;
        assert!(
            validate_android_configuration_values(&policy, &duplicate_recipe_id, &tools, &usb)
                .is_err()
        );

        let mut changed_platform_tools = tools.clone();
        changed_platform_tools["sha256"] = Value::String("0".repeat(64));
        assert!(validate_android_configuration_values(
            &policy,
            &catalog,
            &changed_platform_tools,
            &usb
        )
        .is_err());

        let mut invalid_usb = usb.clone();
        invalid_usb["vendors"][0]["vendorId"] = Value::String("ZZZZ".to_owned());
        assert!(
            validate_android_configuration_values(&policy, &catalog, &tools, &invalid_usb).is_err()
        );
    }

    #[test]
    fn android_source_attribution_and_license_hash_must_match_the_pin() {
        let upstream = include_str!("../../../../../configs/android-cleanad/UPSTREAM.md");
        assert!(validate_android_source_attribution(upstream, ANDROID_LICENSE_SHA256).is_ok());
        assert!(validate_android_source_attribution(upstream, &"0".repeat(64)).is_err());
        assert!(
            validate_android_source_attribution("unrelated source", ANDROID_LICENSE_SHA256)
                .is_err()
        );
    }

    #[test]
    fn checked_in_android_build_inputs_match_pinned_source_and_license() {
        let project_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert!(validate_android_build_inputs(&project_root).is_ok());
    }

    #[test]
    fn android_build_inputs_reject_a_missing_required_file() {
        let directory = TestDirectory::create();
        assert!(validate_android_build_inputs(&directory.0).is_err());
    }

    #[test]
    fn release_sha_manifest_covers_every_file_and_rejects_tampering() {
        let directory = TestDirectory::create();
        let stage = directory.0.join("stage");
        fs::create_dir_all(stage.join("configs")).expect("create fixture config directory");
        fs::write(
            stage.join("configs/SoftInfo.json"),
            b"{\"version\":\"1.2.3\"}\n",
        )
        .expect("write fixture config");
        fs::write(stage.join("README.md"), b"release fixture\n").expect("write fixture README");

        write_sha_manifest(&stage).expect("write Rust release SHA manifest");
        let hashes = release_file_hashes(&stage).expect("hash staged release files");
        assert_eq!(hashes.len(), 2);
        validate_sha_manifest(&stage, &hashes).expect("validate untampered release manifest");

        fs::write(stage.join("README.md"), b"tampered release fixture\n")
            .expect("tamper fixture README");
        let tampered_hashes = release_file_hashes(&stage).expect("rehash tampered stage");
        assert!(validate_sha_manifest(&stage, &tampered_hashes).is_err());
    }
}
