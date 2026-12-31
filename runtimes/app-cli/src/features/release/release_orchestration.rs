use app_integration::{create_release_archive, ReleasePackageService};
use app_platform_windows::{sha256_bytes, sha256_file};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU64, Ordering};

const TARGET_TRIPLE: &str = "x86_64-pc-windows-gnu";
const RELEASE_BINARY_NAMES: [&str; 2] = ["osxutility-unified.exe", "antidefender-cli.exe"];
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let arguments = arguments.into_iter().collect::<Vec<_>>();
    let usage = "用法：antidefender-release build-main [--launcher-output <outputs 内路径>] | release | validate";
    match arguments.first().and_then(|argument| argument.to_str()) {
        Some("build-main") => {
            let launcher_output = parse_build_main_options(&arguments[1..])?;
            let summary =
                build_main(launcher_output.as_deref()).map_err(|error| error.to_string())?;
            println!(
                "Rust 主程序已部署。GUI SHA-256：{}；CLI SHA-256：{}；哈希清单条目：{}。",
                summary.gui_sha256, summary.cli_sha256, summary.manifest_entries
            );
            Ok(())
        }
        Some("release") => {
            if arguments.len() != 1 {
                return Err(usage.to_owned());
            }
            let summary = build_release().map_err(|error| error.to_string())?;
            println!(
                "Rust 发行包已创建。版本：{}；ZIP：{}；条目：{}；SHA-256：{}。",
                summary.version,
                summary.archive_path.display(),
                summary.entries,
                summary.sha256
            );
            Ok(())
        }
        Some("validate") => {
            if arguments.len() != 1 {
                return Err(usage.to_owned());
            }
            let summary = validate_release().map_err(|error| error.to_string())?;
            println!(
                "Rust 发行暂存校验通过。版本：{}；文件：{}；ClamAV 签名：{}；YARA-X 规则引擎：{}。",
                summary.version,
                summary.file_count,
                summary.clamav_signatures,
                summary.yara_rules_version
            );
            Ok(())
        }
        _ => Err(usage.to_owned()),
    }
}

fn parse_build_main_options(arguments: &[OsString]) -> Result<Option<PathBuf>, String> {
    match arguments {
        [] => Ok(None),
        [option, path] if option == OsStr::new("--launcher-output") && !path.is_empty() => {
            Ok(Some(PathBuf::from(path)))
        }
        _ => Err(
            "用法：antidefender-release build-main [--launcher-output <outputs 内路径>]".to_owned(),
        ),
    }
}

#[derive(Debug)]
struct BuildSummary {
    gui_sha256: String,
    cli_sha256: String,
    manifest_entries: usize,
}

fn build_main(launcher_output: Option<&Path>) -> Result<BuildSummary, String> {
    #[cfg(not(windows))]
    {
        let _ = launcher_output;
        return Err("Rust 主程序部署器仅支持 Windows。".to_owned());
    }
    #[cfg(windows)]
    {
        let root = find_project_root()?;
        let _build_mutex = BuildMutex::acquire()?;
        ensure_no_cargo_processes()?;
        let launcher_output = launcher_output
            .map(|path| validate_launcher_output_path(&root, path))
            .transpose()?;
        build_main_locked(&root, launcher_output.as_deref())
    }
}

#[cfg(windows)]
fn build_main_locked(root: &Path, launcher_output: Option<&Path>) -> Result<BuildSummary, String> {
    ensure_no_reparse_ancestors(root)?;
    ensure_no_cargo_processes()?;
    ReleasePackageService::validate_build_inputs(root).map_err(|error| error.to_string())?;
    if let Some(path) = launcher_output {
        validate_launcher_output_path(root, path)?;
    }
    let outputs = root.join("outputs");
    ensure_directory(&outputs)?;
    let mut transaction = TransactionDirectory::create(&outputs)?;
    compile_release_binaries(root)?;

    let release_directory = root
        .join("outputs")
        .join("cargo-target")
        .join(TARGET_TRIPLE)
        .join("release");
    ensure_directory_contained(root, &release_directory)?;
    let gui_source = release_directory.join(RELEASE_BINARY_NAMES[0]);
    let cli_source = release_directory.join(RELEASE_BINARY_NAMES[1]);
    ensure_regular_file(root, &gui_source)?;
    ensure_regular_file(root, &cli_source)?;

    let gui_staged = transaction.path().join("AntiDefender.exe.new");
    let cli_staged = transaction.path().join("antidefender-cli.exe.new");
    copy_verified(root, &gui_source, &gui_staged)?;
    copy_verified(root, &cli_source, &cli_staged)?;
    let gui_sha256 = sha256_file(&gui_staged).map_err(|error| error.to_string())?;
    let cli_sha256 = sha256_file(&cli_staged).map_err(|error| error.to_string())?;

    let manifest = build_updated_manifest(root, &gui_sha256, &cli_sha256)?;
    let manifest_staged = transaction.path().join("Sha256Sums.txt.new");
    write_new_file(&manifest_staged, manifest.bytes.as_bytes())?;

    let mut destinations = vec![
        DeploymentFile::new(
            DeploymentFileKind::MainGui,
            gui_staged,
            root.join("AntiDefender.exe"),
            transaction.path().join("AntiDefender.exe.backup"),
            gui_sha256.clone(),
        ),
        DeploymentFile::new(
            DeploymentFileKind::MainCli,
            cli_staged,
            root.join("antidefender-cli.exe"),
            transaction.path().join("antidefender-cli.exe.backup"),
            cli_sha256.clone(),
        ),
        DeploymentFile::new(
            DeploymentFileKind::HashManifest,
            manifest_staged,
            root.join("Sha256Sums.txt"),
            transaction.path().join("Sha256Sums.txt.backup"),
            sha256_file_bytes(manifest.bytes.as_bytes())?,
        ),
    ];
    let mut failure_injection = DeploymentFailureInjection::default();
    if let Some(path) = launcher_output {
        destinations.push(prepare_launcher_output(
            root,
            &gui_source,
            path,
            transaction.path(),
            &mut failure_injection,
        )?);
    }

    if let Err(error) = commit_deployment(root, &destinations, &mut failure_injection) {
        if error.contains("回滚不完整") {
            transaction.preserve_for_recovery();
        }
        return Err(error);
    }

    Ok(BuildSummary {
        gui_sha256,
        cli_sha256,
        manifest_entries: manifest.entries,
    })
}

#[derive(Debug)]
struct ReleaseSummary {
    version: String,
    archive_path: PathBuf,
    sha256: String,
    entries: usize,
}

fn build_release() -> Result<ReleaseSummary, String> {
    #[cfg(not(windows))]
    {
        return Err("Rust 发行流程仅支持 Windows。".to_owned());
    }
    #[cfg(windows)]
    {
        let root = find_project_root()?;
        let _build_mutex = BuildMutex::acquire()?;
        ensure_no_reparse_ancestors(&root)?;
        ensure_no_cargo_processes()?;
        let _built = build_main_locked(&root, None)?;
        prepare_release_assets(&root)?;
        let outputs = root.join("outputs");
        ensure_directory(&outputs)?;
        let stage = ReleaseStageDirectory::create(&outputs)?;
        let stage_summary = ReleasePackageService::stage_and_validate(&root, stage.path(), None)
            .map_err(|error| error.to_string())?;
        let archive =
            create_release_archive(&root, stage.path()).map_err(|error| error.to_string())?;
        Ok(ReleaseSummary {
            version: stage_summary.version,
            archive_path: archive.archive_path,
            sha256: archive.sha256,
            entries: archive.entries,
        })
    }
}

fn validate_release() -> Result<app_integration::ReleaseStageSummary, String> {
    #[cfg(not(windows))]
    {
        return Err("Rust 发行校验器仅支持 Windows。".to_owned());
    }
    #[cfg(windows)]
    {
        let root = find_project_root()?;
        let _build_mutex = BuildMutex::acquire()?;
        ensure_no_reparse_ancestors(&root)?;
        ensure_regular_file(&root, &root.join("AntiDefender.exe"))?;
        ensure_regular_file(&root, &root.join("antidefender-cli.exe"))?;
        let outputs = root.join("outputs");
        ensure_directory(&outputs)?;
        let stage = ReleaseStageDirectory::create(&outputs)?;
        ReleasePackageService::stage_and_validate(&root, stage.path(), None)
            .map_err(|error| error.to_string())
    }
}

#[cfg(windows)]
fn prepare_release_assets(root: &Path) -> Result<(), String> {
    let cli = root.join("antidefender-cli.exe");
    ensure_regular_file(root, &cli)?;
    println!("准备发行所需的运行时与定义资源。此步骤可能访问已配置的官方来源。\n");
    let status = Command::new(&cli)
        .arg("-Mode")
        .arg("PrepareReleaseAssets")
        .current_dir(root)
        .status()
        .map_err(|error| format!("启动 Rust 发行资源准备失败：{error}"))?;
    ensure_success(status, "Rust 发行资源准备")
}

#[derive(Debug)]
struct ManifestBuild {
    bytes: String,
    entries: usize,
}

fn build_updated_manifest(
    root: &Path,
    gui_sha256: &str,
    cli_sha256: &str,
) -> Result<ManifestBuild, String> {
    let manifest_path = root.join("Sha256Sums.txt");
    let mut entries = BTreeMap::<String, (String, String)>::new();
    if manifest_path.exists() {
        ensure_regular_file(root, &manifest_path)?;
        let manifest_text = fs::read_to_string(&manifest_path)
            .map_err(|error| format!("读取根目录 SHA-256 清单失败：{error}"))?;
        for line in manifest_text.lines() {
            let Some((expected_hash, relative_path)) = parse_manifest_entry(line) else {
                continue;
            };
            if is_excluded_manifest_path(&relative_path) {
                continue;
            }
            let key = manifest_key(&relative_path);
            if key == "antidefender.exe" {
                entries.insert(key, (gui_sha256.to_ascii_uppercase(), relative_path));
                continue;
            }
            if key == "antidefender-cli.exe" {
                entries.insert(key, (cli_sha256.to_ascii_uppercase(), relative_path));
                continue;
            }
            let path = validate_relative_path_for_root(root, &relative_path)?;
            if !path.exists() {
                continue;
            }
            if ensure_regular_file(root, &path).is_err() {
                continue;
            }
            let actual = sha256_file(&path).map_err(|error| error.to_string())?;
            let _previous_hash_is_advisory = expected_hash;
            entries
                .entry(key)
                .or_insert((actual.to_ascii_uppercase(), relative_path));
        }
    }

    let gui_path = "AntiDefender.exe".to_owned();
    entries.insert(
        manifest_key(&gui_path),
        (gui_sha256.to_ascii_uppercase(), gui_path),
    );
    let cli_path = "antidefender-cli.exe".to_owned();
    entries.insert(
        manifest_key(&cli_path),
        (cli_sha256.to_ascii_uppercase(), cli_path),
    );

    for relative in forced_manifest_files(root)? {
        let key = manifest_key(&relative);
        if entries.contains_key(&key) {
            continue;
        }
        let path = root.join(relative.replace('/', "\\"));
        let hash = sha256_file(&path).map_err(|error| error.to_string())?;
        entries.insert(key, (hash.to_ascii_uppercase(), relative));
    }

    let mut lines = entries
        .into_values()
        .map(|(hash, path)| format!("{hash} *{}", path.replace('/', "\\")))
        .collect::<Vec<_>>();
    lines.sort_by(|left, right| {
        left.to_ascii_lowercase()
            .cmp(&right.to_ascii_lowercase())
            .then_with(|| left.cmp(right))
    });
    let mut bytes = lines.join("\n");
    if !bytes.is_empty() {
        bytes.push('\n');
    }
    Ok(ManifestBuild {
        bytes,
        entries: lines.len(),
    })
}

fn parse_manifest_entry(line: &str) -> Option<(String, String)> {
    let (hash, path) = line.split_once(" *")?;
    if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) || path.is_empty() {
        return None;
    }
    let path = validate_relative_manifest_path(path)?;
    Some((hash.to_ascii_uppercase(), path))
}

fn validate_relative_manifest_path(path: &str) -> Option<String> {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') || path.contains(':') {
        return None;
    }
    let normalized = path.replace('\\', "/");
    let mut parts = Vec::new();
    for part in normalized.split('/') {
        if part.is_empty() || matches!(part, "." | "..") || part.chars().any(char::is_control) {
            return None;
        }
        parts.push(part);
    }
    Some(parts.join("/"))
}

fn manifest_key(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

fn is_excluded_manifest_path(path: &str) -> bool {
    let normalized = manifest_key(path);
    let segments = normalized.split('/').collect::<Vec<_>>();
    if matches!(segments.first(), Some(&"databases" | &"outputs")) {
        return true;
    }
    if segments.first() == Some(&"runtimes") {
        if segments.len() >= 2
            && matches!(
                segments[1],
                "kudu"
                    | "windowsclear"
                    | "ccleanerplus"
                    | "databases"
                    | "backups"
                    | "toolchains"
                    | "app-cli"
                    | "app-core"
                    | "app-integration"
                    | "app-platform-windows"
                    | "app-ui"
                    | "app-unified"
                    | "powershell"
                    | "materialskin"
            )
        {
            return true;
        }
        if normalized == "runtimes/thirdpartynotices.txt"
            || normalized.starts_with("runtimes/android-cleanad/")
            || (segments.len() >= 2
                && (segments[1].starts_with("antidefenderengine")
                    || segments[1] == "antidefender.engine.exe"))
        {
            return true;
        }
    }
    if segments.first() == Some(&"scripts") {
        let is_ccleaner_config = segments.len() == 5
            && segments[1] == "ccleanerplus"
            && segments[2] == "upstream"
            && segments[3] == "config"
            && segments[4].ends_with(".json");
        let is_win11_config = segments.len() == 5
            && segments[1] == "thirdparty"
            && segments[2] == "win11debloat"
            && segments[3] == "config"
            && matches!(
                segments[4],
                "apps.json" | "defaultsettings.json" | "features.json"
            );
        if !(is_ccleaner_config || is_win11_config) {
            return true;
        }
    }
    if normalized.starts_with("licenses/third-party/runtime/materialskin/")
        || normalized.starts_with("licenses/third-party/runtime/powershell/")
        || normalized.split('/').any(|part| {
            part == "python"
                || part.strip_prefix("python").is_some_and(|suffix| {
                    !suffix.is_empty()
                        && suffix
                            .chars()
                            .all(|character| character.is_ascii_digit() || character == '.')
                })
        })
        || normalized.split('/').any(|part| {
            matches!(part, "backups" | "pywebview" | "pyinstaller")
                || matches!(
                    part.replace('-', "").replace('_', "").as_str(),
                    "androiddevicebackup" | "testdevicebackup"
                )
        })
        || [".py", ".pyw", ".pyd", ".pyc", ".spec"]
            .iter()
            .any(|suffix| normalized.ends_with(suffix))
    {
        return true;
    }
    false
}

fn forced_manifest_files(root: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for relative in [
        "configs/android-cleanad/package-policy.json",
        "configs/android-cleanad/recipe-catalog.json",
        "configs/android-cleanad/help.md",
        "configs/android-cleanad/prompts/android-settings-guide.zh-CN.md",
        "configs/android-cleanad/UPSTREAM.md",
        "configs/android/platform-tools.json",
        "configs/android/usb-driver-sources.json",
        "scripts/thirdParty/win11Debloat/Config/Apps.json",
        "scripts/thirdParty/win11Debloat/Config/DefaultSettings.json",
        "scripts/thirdParty/win11Debloat/Config/Features.json",
    ] {
        let path = root.join(relative.replace('/', "\\"));
        if path.exists() {
            ensure_regular_file(root, &path)?;
            files.push(relative.to_owned());
        }
    }
    collect_tree_files(root, &root.join("assets"), "assets", &mut files, false)?;
    collect_tree_files(root, &root.join("licenses"), "licenses", &mut files, true)?;
    let ccleaner_config = root.join("scripts/cCleanerPlus/upstream/config");
    if ccleaner_config.exists() {
        ensure_no_reparse_ancestors(&ccleaner_config)?;
        for entry in fs::read_dir(&ccleaner_config)
            .map_err(|error| format!("枚举 C Cleaner Plus 配置失败：{error}"))?
        {
            let entry = entry.map_err(|error| format!("读取 C Cleaner Plus 配置失败：{error}"))?;
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
            {
                ensure_regular_file(root, &path)?;
                files.push(relative_path_string(root, &path)?);
            }
        }
    }
    Ok(files)
}

fn collect_tree_files(
    root: &Path,
    directory: &Path,
    relative_directory: &str,
    output: &mut Vec<String>,
    exclude_legacy_runtime_licenses: bool,
) -> Result<(), String> {
    if !directory.exists() {
        return Ok(());
    }
    ensure_directory_contained(root, directory)?;
    let mut entries = fs::read_dir(directory)
        .map_err(|error| format!("枚举 {} 失败：{error}", directory.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("读取 {} 失败：{error}", directory.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("读取 {} 属性失败：{error}", path.display()))?;
        if is_reparse_point(&metadata) {
            return Err(format!(
                "发布清单目录中不能包含符号链接或重解析点：{}",
                path.display()
            ));
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{relative_directory}/{name}");
        if metadata.is_dir() {
            if exclude_legacy_runtime_licenses
                && relative
                    .to_ascii_lowercase()
                    .starts_with("licenses/third-party/runtime/")
                && is_legacy_runtime_license_directory(&relative)
            {
                continue;
            }
            collect_tree_files(
                root,
                &path,
                &relative,
                output,
                exclude_legacy_runtime_licenses,
            )?;
        } else if metadata.is_file() {
            output.push(relative);
        }
    }
    Ok(())
}

fn is_legacy_runtime_license_directory(relative: &str) -> bool {
    let normalized = relative.replace('\\', "/").to_ascii_lowercase();
    normalized == "licenses/third-party/runtime/materialskin"
        || normalized.starts_with("licenses/third-party/runtime/materialskin/")
        || normalized == "licenses/third-party/runtime/powershell"
        || normalized.starts_with("licenses/third-party/runtime/powershell/")
}

fn relative_path_string(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| format!("路径超出项目目录：{}", path.display()))?;
    let parts = relative
        .components()
        .map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("项目相对路径无效：{}", path.display()))?;
    Ok(parts.join("/"))
}

#[cfg(windows)]
fn compile_release_binaries(root: &Path) -> Result<(), String> {
    let toolchain_root = root.join("runtimes/toolchains");
    let cargo_home = std::env::var_os("OSXUTILITY_CARGO_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| toolchain_root.join("cargo-home"));
    let rustup_home = std::env::var_os("OSXUTILITY_RUSTUP_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| toolchain_root.join("rustup-home"));
    if !cargo_home.is_absolute() || !rustup_home.is_absolute() {
        return Err("Cargo and Rustup homes must be absolute paths".into());
    }
    let rustup = cargo_home.join("bin/rustup.exe");
    let cargo_config = root.join("configs/.cargo/config.toml");
    let mingw_bin = std::env::var_os("OSXUTILITY_MINGW_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| toolchain_root.join("mingw/mingw64/bin"));
    if !mingw_bin.is_absolute() {
        return Err("OSXUTILITY_MINGW_BIN must be an absolute path".into());
    }
    let gcc = mingw_bin.join("gcc.exe");
    let windres = mingw_bin.join("windres.exe");
    ensure_regular_file(&cargo_home, &rustup)?;
    ensure_no_reparse_ancestors(&rustup_home)?;
    ensure_regular_file(root, &cargo_config)?;
    for file in [&gcc, &windres] {
        ensure_regular_file(&mingw_bin, file)?;
    }

    let mut path_entries = vec![mingw_bin, cargo_home.join("bin")];
    if let Some(existing) = std::env::var_os("PATH") {
        path_entries.extend(std::env::split_paths(&existing));
    }
    let path =
        std::env::join_paths(path_entries).map_err(|error| format!("构建 PATH 无效：{error}"))?;
    let target_dir = root.join("outputs/cargo-target");
    ensure_directory(&target_dir)?;
    ensure_no_cargo_processes()?;

    // Keep canonical paths for file validation. MinGW tools need ordinary paths, not
    // Windows verbatim paths, and must see the same target directory as the first build.
    let working_directory = std::env::current_dir()
        .ok()
        .filter(|dir| fs::canonicalize(dir).is_ok_and(|path| path == root))
        .unwrap_or_else(|| root.to_path_buf());
    let mut command = Command::new(&rustup);
    command
        .arg("run")
        .arg("stable-x86_64-pc-windows-gnu")
        .arg("cargo")
        .arg("--config")
        .arg("configs/.cargo/config.toml")
        .arg("build")
        .arg("--package")
        .arg("app-unified")
        .arg("--bin")
        .arg("osxutility-unified")
        .arg("--package")
        .arg("app-cli")
        .arg("--bin")
        .arg("antidefender-cli")
        .arg("--locked")
        .arg("--jobs")
        .arg("4")
        .arg("--release")
        .arg("--target")
        .arg(TARGET_TRIPLE)
        .arg("--target-dir")
        .arg("outputs/cargo-target")
        .current_dir(working_directory)
        .env("CARGO_HOME", cargo_home)
        .env("RUSTUP_HOME", rustup_home)
        .env("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER", gcc)
        .env("WINDRES", windres)
        .env("PATH", path);
    println!("开始构建 GUI 与 CLI（target {TARGET_TRIPLE}）。");
    let status = command
        .status()
        .map_err(|error| format!("启动项目本地 Rust 构建失败：{error}"))?;
    ensure_success(status, "Rust GUI/CLI Release 构建")
}

#[cfg(windows)]
fn ensure_no_cargo_processes() -> Result<(), String> {
    use windows::Win32::Foundation::ERROR_NO_MORE_FILES;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|error| format!("创建进程快照失败，无法确保构建串行：{error}"))?;
    let _snapshot = HandleGuard(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if !unsafe { Process32FirstW(snapshot, &mut entry) }.as_bool() {
        return Err(format!(
            "读取进程快照失败，无法确保构建串行：{}",
            windows::core::Error::from_win32()
        ));
    }
    loop {
        let length = entry
            .szExeFile
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
        if name.eq_ignore_ascii_case("cargo.exe") || name.eq_ignore_ascii_case("rustc.exe") {
            return Err(format!(
                "检测到正在运行的 Rust 构建进程（{}，PID {}）；请等待其结束后再构建。",
                name, entry.th32ProcessID
            ));
        }
        entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if !unsafe { Process32NextW(snapshot, &mut entry) }.as_bool() {
            let error = unsafe { windows::Win32::Foundation::GetLastError() };
            if error != ERROR_NO_MORE_FILES {
                return Err(format!(
                    "枚举进程失败，无法确保构建串行：{}",
                    windows::core::Error::from_win32()
                ));
            }
            break;
        }
    }
    Ok(())
}

#[cfg(windows)]
struct BuildMutex(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl BuildMutex {
    fn acquire() -> Result<Self, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{
            CloseHandle, GetLastError, SetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS,
        };
        use windows::Win32::System::Threading::CreateMutexW;

        let name = OsStr::new("Local\\AntiDefenderRustBuildMain")
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        unsafe { SetLastError(ERROR_SUCCESS) };
        let handle = unsafe { CreateMutexW(None, true, PCWSTR::from_raw(name.as_ptr())) }
            .map_err(|error| format!("创建 Rust 构建互斥锁失败：{error}"))?;
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(handle) };
            return Err("另一个 AntiDefender Rust 构建任务已持有互斥锁。".to_owned());
        }
        Ok(Self(handle))
    }
}

#[cfg(windows)]
impl Drop for BuildMutex {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Threading::ReleaseMutex(self.0) };
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(windows)]
struct HandleGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DeploymentFileKind {
    MainGui,
    MainCli,
    HashManifest,
    LauncherOutput,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DeploymentFailurePoint {
    LauncherStage,
    BeforeReplace(DeploymentFileKind),
    AfterReplaceBeforeVerify(DeploymentFileKind),
}

#[derive(Default)]
struct DeploymentFailureInjection {
    #[cfg(test)]
    point: Option<DeploymentFailurePoint>,
}

impl DeploymentFailureInjection {
    fn fail_at(&mut self, point: DeploymentFailurePoint) -> Result<(), String> {
        #[cfg(test)]
        {
            if self.point == Some(point) {
                self.point = None;
                Err(format!("测试故障注入：{point:?}"))
            } else {
                Ok(())
            }
        }
        #[cfg(not(test))]
        {
            let _ = point;
            Ok(())
        }
    }
}

#[derive(Clone, Debug)]
struct DeploymentFile {
    kind: DeploymentFileKind,
    staged: PathBuf,
    destination: PathBuf,
    backup: PathBuf,
    expected_sha256: String,
    original_sha256: Option<String>,
}

impl DeploymentFile {
    fn new(
        kind: DeploymentFileKind,
        staged: PathBuf,
        destination: PathBuf,
        backup: PathBuf,
        expected_sha256: String,
    ) -> Self {
        Self {
            kind,
            staged,
            destination,
            backup,
            expected_sha256,
            original_sha256: None,
        }
    }
}

fn commit_deployment(
    root: &Path,
    files: &[DeploymentFile],
    failure_injection: &mut DeploymentFailureInjection,
) -> Result<(), String> {
    let mut prepared = files.to_vec();
    for file in &mut prepared {
        ensure_no_reparse_ancestors(file.destination.parent().unwrap_or(root))?;
        match fs::symlink_metadata(&file.destination) {
            Ok(metadata) => {
                if is_reparse_point(&metadata) || !metadata.is_file() {
                    return Err(format!(
                        "拒绝替换非普通文件：{}",
                        file.destination.display()
                    ));
                }
                let source_hash =
                    sha256_file(&file.destination).map_err(|error| error.to_string())?;
                fs::copy(&file.destination, &file.backup).map_err(|error| {
                    format!(
                        "备份 {} 失败，尚未替换任何文件：{error}",
                        file.destination.display()
                    )
                })?;
                let backup_hash = sha256_file(&file.backup).map_err(|error| error.to_string())?;
                if !source_hash.eq_ignore_ascii_case(&backup_hash) {
                    return Err(format!(
                        "备份 {} 后哈希不一致。",
                        file.destination.display()
                    ));
                }
                file.original_sha256 = Some(source_hash);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                file.original_sha256 = None;
            }
            Err(error) => {
                return Err(format!("检查 {} 失败：{error}", file.destination.display()));
            }
        }
    }

    let mut committed = Vec::new();
    for file in &prepared {
        if let Err(error) = ensure_snapshot_unchanged(file) {
            return rollback_deployment(root, &prepared, &committed, error);
        }
        if let Err(error) =
            failure_injection.fail_at(DeploymentFailurePoint::BeforeReplace(file.kind))
        {
            return rollback_deployment(root, &prepared, &committed, error);
        }
        if let Err(error) = atomic_replace(&file.staged, &file.destination) {
            return rollback_deployment(
                root,
                &prepared,
                &committed,
                format!("替换 {} 失败：{error}", file.destination.display()),
            );
        }
        committed.push(file.destination.clone());
        if let Err(error) =
            failure_injection.fail_at(DeploymentFailurePoint::AfterReplaceBeforeVerify(file.kind))
        {
            return rollback_deployment(root, &prepared, &committed, error);
        }
        match sha256_file(&file.destination) {
            Ok(hash) if hash.eq_ignore_ascii_case(&file.expected_sha256) => {}
            Ok(_) => {
                return rollback_deployment(
                    root,
                    &prepared,
                    &committed,
                    format!(
                        "部署后复核 {} 的 SHA-256 不一致。",
                        file.destination.display()
                    ),
                );
            }
            Err(error) => {
                return rollback_deployment(
                    root,
                    &prepared,
                    &committed,
                    format!("无法复核部署后的 {}：{error}", file.destination.display()),
                );
            }
        }
    }
    Ok(())
}

fn ensure_snapshot_unchanged(file: &DeploymentFile) -> Result<(), String> {
    match (
        &file.original_sha256,
        fs::symlink_metadata(&file.destination),
    ) {
        (Some(expected), Ok(metadata)) if metadata.is_file() && !is_reparse_point(&metadata) => {
            let current = sha256_file(&file.destination).map_err(|error| error.to_string())?;
            if current.eq_ignore_ascii_case(expected) {
                Ok(())
            } else {
                Err(format!(
                    "{} 在部署期间被外部修改，停止覆盖。",
                    file.destination.display()
                ))
            }
        }
        (None, Err(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(format!(
            "{} 在部署期间发生变化，停止覆盖。",
            file.destination.display()
        )),
    }
}

fn rollback_deployment(
    root: &Path,
    files: &[DeploymentFile],
    committed: &[PathBuf],
    cause: String,
) -> Result<(), String> {
    let mut rollback_errors = Vec::new();
    for file in files
        .iter()
        .rev()
        .filter(|file| committed.contains(&file.destination))
    {
        let restore = match &file.original_sha256 {
            Some(expected) => match sha256_file(&file.backup) {
                Ok(hash) if hash.eq_ignore_ascii_case(expected) => {
                    match ensure_regular_file(root, &file.destination).and_then(|_| {
                        sha256_file(&file.destination).map_err(|error| error.to_string())
                    }) {
                        Ok(current) if current.eq_ignore_ascii_case(&file.expected_sha256) => {
                            atomic_replace(&file.backup, &file.destination).map_err(|error| {
                                format!(
                                    "恢复 {} 失败：{error}；原文件备份保留于 {}。",
                                    file.destination.display(),
                                    file.backup.display()
                                )
                            })
                        }
                        Ok(_) => Err(format!(
                            "{} 在部署后被外部修改，拒绝回滚覆盖；原文件备份保留于 {}。",
                            file.destination.display(),
                            file.backup.display()
                        )),
                        Err(error) => Err(format!(
                            "读取 {} 的当前内容失败，拒绝回滚覆盖：{error}；原文件备份保留于 {}。",
                            file.destination.display(),
                            file.backup.display()
                        )),
                    }
                }
                Ok(_) => Err(format!(
                    "备份 {} 的哈希变化，拒绝回滚；备份文件保留于 {}。",
                    file.destination.display(),
                    file.backup.display()
                )),
                Err(error) => Err(format!(
                    "读取 {} 的回滚备份失败：{error}；备份文件保留于 {}。",
                    file.destination.display(),
                    file.backup.display()
                )),
            },
            None => remove_new_destination(root, file),
        };
        if let Err(error) = restore {
            rollback_errors.push(error);
        }
    }
    if rollback_errors.is_empty() {
        Err(cause)
    } else {
        Err(format!(
            "{cause}；且回滚不完整：{}",
            rollback_errors.join("；")
        ))
    }
}

fn remove_new_destination(root: &Path, file: &DeploymentFile) -> Result<(), String> {
    ensure_regular_file(root, &file.destination)?;
    let current = sha256_file(&file.destination).map_err(|error| error.to_string())?;
    if !current.eq_ignore_ascii_case(&file.expected_sha256) {
        return Err(format!(
            "新文件 {} 已被外部修改，拒绝删除。",
            file.destination.display()
        ));
    }
    fs::remove_file(&file.destination).map_err(|error| {
        format!(
            "移除本次创建的 {} 失败：{error}",
            file.destination.display()
        )
    })
}

fn atomic_replace(source: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };

        let source = source
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let destination = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let result = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(destination.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if result.as_bool() {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().to_string())
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(source, destination).map_err(|error| error.to_string())
    }
}

fn copy_verified(root: &Path, source: &Path, destination: &Path) -> Result<(), String> {
    ensure_regular_file(root, source)?;
    let source_metadata =
        fs::metadata(source).map_err(|error| format!("读取构建产物大小失败：{error}"))?;
    if source_metadata.len() == 0 {
        return Err(format!("Cargo 构建产物为空：{}", source.display()));
    }
    if let Some(parent) = destination.parent() {
        ensure_directory_contained(root, parent)?;
    }
    let source_hash = sha256_file(source).map_err(|error| error.to_string())?;
    let mut input = File::open(source).map_err(|error| format!("打开构建产物失败：{error}"))?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|error| format!("创建构建产物暂存文件失败：{error}"))?;
    std::io::copy(&mut input, &mut output).map_err(|error| format!("复制构建产物失败：{error}"))?;
    output
        .sync_all()
        .map_err(|error| format!("刷新构建产物暂存文件失败：{error}"))?;
    drop(output);
    let copied_hash = sha256_file(destination).map_err(|error| error.to_string())?;
    if !copied_hash.eq_ignore_ascii_case(&source_hash) {
        return Err("Cargo 构建产物暂存复制后的 SHA-256 不一致。".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn validate_launcher_output_path(root: &Path, requested: &Path) -> Result<PathBuf, String> {
    if !requested.is_absolute()
        || requested
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("LauncherOutputPath 必须是 outputs 内的绝对路径，且不能包含 ..。".to_owned());
    }

    let outputs = root.join("outputs");
    let output_key = normalized_windows_path(&outputs);
    let requested_key = normalized_windows_path(requested);
    let output_prefix = format!("{output_key}\\");
    if requested_key == output_key
        || !requested_key.starts_with(&output_prefix)
        || requested.file_name().is_none()
    {
        return Err("LauncherOutputPath 必须位于项目 outputs 目录内。".to_owned());
    }
    if is_reserved_launcher_output_path(&output_key, &requested_key) {
        return Err("LauncherOutputPath 不能覆盖 outputs 内的构建或发行暂存目录。".to_owned());
    }

    ensure_no_reparse_ancestors(requested)?;
    match fs::symlink_metadata(requested) {
        Ok(_) => ensure_regular_file(root, requested)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "检查 LauncherOutputPath {} 失败：{error}",
                requested.display()
            ));
        }
    }
    Ok(requested.to_path_buf())
}

#[cfg(windows)]
fn is_reserved_launcher_output_path(output_key: &str, requested_key: &str) -> bool {
    let prefix = format!("{}\\", output_key.trim_end_matches('\\'));
    let Some(relative) = requested_key.strip_prefix(&prefix) else {
        return true;
    };
    relative.split('\\').any(|component| {
        component == "cargo-target"
            || component == "release-stage"
            || component.starts_with("build-main-transaction-")
            || component.starts_with("release-staging-")
    })
}

#[cfg(windows)]
fn prepare_launcher_output(
    root: &Path,
    gui_source: &Path,
    destination: &Path,
    transaction_directory: &Path,
    failure_injection: &mut DeploymentFailureInjection,
) -> Result<DeploymentFile, String> {
    let destination = validate_launcher_output_path(root, destination)?;
    let output_root = root.join("outputs");
    let parent = destination
        .parent()
        .ok_or_else(|| "LauncherOutputPath 缺少父目录。".to_owned())?;
    ensure_directory_contained(&output_root, parent)?;
    validate_launcher_output_path(root, &destination)?;

    let staged = transaction_directory.join("LauncherOutput.exe.new");
    failure_injection.fail_at(DeploymentFailurePoint::LauncherStage)?;
    copy_verified(root, gui_source, &staged)?;
    let expected_hash = sha256_file(&staged).map_err(|error| error.to_string())?;
    Ok(DeploymentFile::new(
        DeploymentFileKind::LauncherOutput,
        staged,
        destination,
        transaction_directory.join("LauncherOutput.exe.backup"),
        expected_hash,
    ))
}

#[cfg(windows)]
fn normalized_windows_path(path: &Path) -> String {
    let normalized = normalized_path(path);
    if let Some(rest) = normalized.strip_prefix("\\\\?\\unc\\") {
        format!("\\\\{rest}")
    } else if let Some(rest) = normalized.strip_prefix("\\\\?\\") {
        rest.to_owned()
    } else {
        normalized
    }
}

fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("创建暂存哈希清单失败：{error}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("写入暂存哈希清单失败：{error}"))
}

fn sha256_file_bytes(bytes: &[u8]) -> Result<String, String> {
    sha256_bytes(bytes).map_err(|error| error.to_string())
}

fn find_project_root() -> Result<PathBuf, String> {
    let executable =
        std::env::current_exe().map_err(|error| format!("读取程序路径失败：{error}"))?;
    let current_directory =
        std::env::current_dir().map_err(|error| format!("读取当前目录失败：{error}"))?;
    for candidate in executable.ancestors().chain(current_directory.ancestors()) {
        if candidate.join("Cargo.toml").is_file()
            && candidate.join("configs/.cargo/config.toml").is_file()
            && candidate.join("runtimes/app-cli/Cargo.toml").is_file()
        {
            return fs::canonicalize(candidate)
                .map_err(|error| format!("规范化项目根目录失败：{error}"));
        }
    }
    Err("无法从程序或当前目录定位 AntiDefender 项目根目录。".to_owned())
}

fn ensure_directory(path: &Path) -> Result<(), String> {
    ensure_no_reparse_ancestors(path)?;
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !is_reparse_point(&metadata) => Ok(()),
        Ok(_) => Err(format!("目录路径不是普通目录：{}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(path)
                .map_err(|error| format!("创建目录 {} 失败：{error}", path.display()))?;
            ensure_no_reparse_ancestors(path)?;
            let metadata = fs::symlink_metadata(path)
                .map_err(|error| format!("读取目录 {} 属性失败：{error}", path.display()))?;
            if metadata.is_dir() && !is_reparse_point(&metadata) {
                Ok(())
            } else {
                Err(format!("创建的目录路径不安全：{}", path.display()))
            }
        }
        Err(error) => Err(format!("检查目录 {} 失败：{error}", path.display())),
    }
}

fn ensure_directory_contained(root: &Path, directory: &Path) -> Result<(), String> {
    if !path_is_within(root, directory) {
        return Err(format!("目录超出受控项目范围：{}", directory.display()));
    }
    ensure_directory(directory)?;
    let canonical_root =
        fs::canonicalize(root).map_err(|error| format!("规范化根目录失败：{error}"))?;
    let canonical_directory =
        fs::canonicalize(directory).map_err(|error| format!("规范化目录失败：{error}"))?;
    if !path_is_within(&canonical_root, &canonical_directory) {
        return Err(format!("目录超出受控项目范围：{}", directory.display()));
    }
    Ok(())
}

fn ensure_regular_file(root: &Path, file: &Path) -> Result<(), String> {
    ensure_no_reparse_ancestors(file)?;
    let metadata = fs::symlink_metadata(file)
        .map_err(|error| format!("读取文件 {} 属性失败：{error}", file.display()))?;
    if !metadata.is_file() || is_reparse_point(&metadata) {
        return Err(format!("拒绝使用非普通文件：{}", file.display()));
    }
    let canonical_root =
        fs::canonicalize(root).map_err(|error| format!("规范化项目根目录失败：{error}"))?;
    let canonical_file =
        fs::canonicalize(file).map_err(|error| format!("规范化文件路径失败：{error}"))?;
    if !path_is_within(&canonical_root, &canonical_file) {
        return Err(format!("文件超出项目目录：{}", file.display()));
    }
    Ok(())
}

fn path_is_within(root: &Path, path: &Path) -> bool {
    let root = normalized_path(root);
    let path = normalized_path(path);
    path == root || path.starts_with(&(root.trim_end_matches('\\').to_owned() + "\\"))
}

fn normalized_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("读取当前目录失败：{error}"))?
            .join(path)
    };
    let mut current = Some(absolute.as_path());
    while let Some(component) = current {
        match fs::symlink_metadata(component) {
            Ok(metadata) if is_reparse_point(&metadata) => {
                return Err(format!(
                    "路径经过符号链接或重解析点：{}",
                    component.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("检查路径 {} 失败：{error}", component.display()));
            }
        }
        current = component.parent();
    }
    Ok(())
}

fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_type().is_symlink()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn ensure_success(status: ExitStatus, label: &str) -> Result<(), String> {
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label}失败，退出状态：{status}"))
    }
}

fn validate_relative_path_for_root(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let normalized = validate_relative_manifest_path(relative)
        .ok_or_else(|| format!("哈希清单包含不安全路径：{relative}"))?;
    let joined = root.join(normalized.replace('/', "\\"));
    if !path_is_within(root, &joined) {
        return Err(format!("哈希清单路径超出项目目录：{relative}"));
    }
    Ok(joined)
}

struct TransactionDirectory {
    path: PathBuf,
    preserve_for_recovery: bool,
}

impl TransactionDirectory {
    fn create(outputs: &Path) -> Result<Self, String> {
        for _ in 0..32 {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = outputs.join(format!(
                "build-main-transaction-{}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => {
                    if let Err(error) = ensure_no_reparse_ancestors(&path) {
                        let _ = fs::remove_dir(&path);
                        return Err(error);
                    }
                    return Ok(Self {
                        path,
                        preserve_for_recovery: false,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("创建构建事务目录失败：{error}")),
            }
        }
        Err("无法分配唯一构建事务目录。".to_owned())
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn preserve_for_recovery(&mut self) {
        self.preserve_for_recovery = true;
    }
}

impl Drop for TransactionDirectory {
    fn drop(&mut self) {
        if !self.preserve_for_recovery && ensure_no_reparse_ancestors(&self.path).is_ok() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(windows)]
struct ReleaseStageDirectory {
    path: PathBuf,
}

#[cfg(windows)]
impl ReleaseStageDirectory {
    fn create(outputs: &Path) -> Result<Self, String> {
        for _ in 0..32 {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = outputs.join(format!("release-staging-{}-{sequence}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    if let Err(error) = ensure_no_reparse_ancestors(&path) {
                        let _ = fs::remove_dir(&path);
                        return Err(error);
                    }
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("创建发行暂存目录失败：{error}")),
            }
        }
        Err("无法分配唯一发行暂存目录。".to_owned())
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(windows)]
impl Drop for ReleaseStageDirectory {
    fn drop(&mut self) {
        if safe_stage_tree(&self.path) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(windows)]
fn safe_stage_tree(root: &Path) -> bool {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) if metadata.is_dir() && !is_reparse_point(&metadata) => metadata,
        _ => return false,
    };
    let _ = metadata;
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => return false,
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => return false,
            };
            let metadata = match fs::symlink_metadata(entry.path()) {
                Ok(metadata) if !is_reparse_point(&metadata) => metadata,
                _ => return false,
            };
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if !metadata.is_file() {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{
        is_excluded_manifest_path, parse_build_main_options, parse_manifest_entry,
        validate_relative_manifest_path,
    };
    use std::ffi::OsString;
    use std::path::PathBuf;

    #[test]
    fn build_main_options_accept_only_optional_launcher_output_pair() {
        assert_eq!(parse_build_main_options(&[]).unwrap(), None);
        assert_eq!(
            parse_build_main_options(&[
                OsString::from("--launcher-output"),
                OsString::from(r"D:\AntiDefender\outputs\copy\AntiDefender.exe"),
            ])
            .unwrap(),
            Some(PathBuf::from(
                r"D:\AntiDefender\outputs\copy\AntiDefender.exe"
            ))
        );
        assert!(parse_build_main_options(&[OsString::from("--unknown")]).is_err());
        assert!(
            parse_build_main_options(&[OsString::from("--launcher-output"), OsString::new(),])
                .is_err()
        );
        assert!(parse_build_main_options(&[
            OsString::from("--launcher-output"),
            OsString::from("one.exe"),
            OsString::from("extra"),
        ])
        .is_err());
    }

    #[cfg(windows)]
    #[test]
    fn launcher_output_path_must_stay_strictly_inside_outputs() {
        use super::{is_reserved_launcher_output_path, validate_launcher_output_path};
        use std::path::Path;

        let root = Path::new(r"D:\AntiDefender");
        assert!(validate_launcher_output_path(
            root,
            Path::new(r"D:\AntiDefender\outputs\copy\AntiDefender.exe")
        )
        .is_ok());
        for invalid in [
            r"D:\AntiDefender\AntiDefender.exe",
            r"D:\AntiDefender\outputs",
            r"D:\AntiDefender\outputs\..\outside.exe",
            r"D:\AntiDefender\outputs\cargo-target\x86_64-pc-windows-gnu\release\antidefender-cli.exe",
            r"D:\AntiDefender\outputs\release-stage\AntiDefender.zip",
            r"D:\AntiDefender\outputs\release-staging-123\AntiDefender.zip",
            r"D:\Other\AntiDefender.exe",
        ] {
            assert!(
                validate_launcher_output_path(root, Path::new(invalid)).is_err(),
                "{invalid}"
            );
        }
        assert!(is_reserved_launcher_output_path(
            r"d:\antidefender\outputs",
            r"d:\antidefender\outputs\build-main-transaction-12\AntiDefender.exe"
        ));
    }

    #[test]
    fn manifest_paths_reject_rooted_and_traversal_paths() {
        for path in [
            "../outside.dll",
            "a/../../outside",
            "C:\\temp\\x.exe",
            "\\\\server\\x",
        ] {
            assert!(validate_relative_manifest_path(path).is_none(), "{path}");
        }
        assert_eq!(
            validate_relative_manifest_path("runtimes\\clamAv\\clamscan.exe").as_deref(),
            Some("runtimes/clamAv/clamscan.exe")
        );
    }

    #[test]
    fn manifest_entry_parser_requires_a_sha256_and_safe_relative_path() {
        let line = format!("{} *assets/icon.ico", "a".repeat(64));
        assert!(parse_manifest_entry(&line).is_some());
        assert!(parse_manifest_entry("abcd *assets/icon.ico").is_none());
        assert!(parse_manifest_entry(&format!("{} *../outside.exe", "a".repeat(64))).is_none());
    }

    #[test]
    fn existing_legacy_and_python_entries_are_filtered_but_rust_configuration_is_kept() {
        for path in [
            "databases/clamAv/current/main.cvd",
            "runtimes/powershell/pwsh.exe",
            "scripts/thirdParty/win11Debloat/Win11Debloat.ps1",
            "scripts/archive/old.ps1",
            "runtimes/app-cli/src/main.rs",
            "runtimes/android-cleanad/tool/run.py",
            "outputs/release-stage/AntiDefender.zip",
            "outputs/build-main-transaction-42/AntiDefender.exe.backup",
        ] {
            assert!(is_excluded_manifest_path(path), "{path}");
        }
        for path in [
            "scripts/thirdParty/win11Debloat/Config/Apps.json",
            "scripts/cCleanerPlus/upstream/config/rules.json",
            "configs/android-cleanad/package-policy.json",
            "licenses/ThirdPartyNotices.md",
        ] {
            assert!(!is_excluded_manifest_path(path), "{path}");
        }
        assert!(is_excluded_manifest_path(
            "outputs/launcher/AntiDefender.exe"
        ));
    }

    #[cfg(windows)]
    struct DeploymentFixture {
        root: PathBuf,
        transaction: PathBuf,
        gui_source: PathBuf,
        launcher_destination: PathBuf,
        targets: Vec<PathBuf>,
    }

    #[cfg(windows)]
    impl DeploymentFixture {
        fn new() -> Self {
            use std::fs;

            let root = create_test_root();
            let outputs = root.join("outputs");
            let transaction = outputs.join("build-main-transaction-test");
            let gui_source = outputs
                .join("cargo-target")
                .join("x86_64-pc-windows-gnu")
                .join("release")
                .join("osxutility-unified.exe");
            let launcher_directory = outputs.join("launcher");
            fs::create_dir_all(&transaction).unwrap();
            fs::create_dir_all(gui_source.parent().unwrap()).unwrap();
            fs::create_dir_all(&launcher_directory).unwrap();
            fs::write(&gui_source, b"new gui binary").unwrap();

            let targets = vec![
                root.join("AntiDefender.exe"),
                root.join("antidefender-cli.exe"),
                root.join("Sha256Sums.txt"),
                launcher_directory.join("AntiDefender.exe"),
            ];
            for (path, content) in targets.iter().zip([
                b"old gui binary".as_slice(),
                b"old cli binary".as_slice(),
                b"old hash manifest".as_slice(),
                b"old launcher copy".as_slice(),
            ]) {
                fs::write(path, content).unwrap();
            }

            let fixture = Self {
                root,
                transaction,
                gui_source,
                launcher_destination: targets[3].clone(),
                targets,
            };
            fixture
        }

        fn main_destinations(&self) -> Vec<super::DeploymentFile> {
            use super::{DeploymentFile, DeploymentFileKind};
            use std::fs;

            let staged_files = [
                (
                    DeploymentFileKind::MainGui,
                    "AntiDefender.exe.new",
                    &self.targets[0],
                    "new gui binary".as_bytes(),
                ),
                (
                    DeploymentFileKind::MainCli,
                    "antidefender-cli.exe.new",
                    &self.targets[1],
                    "new cli binary".as_bytes(),
                ),
                (
                    DeploymentFileKind::HashManifest,
                    "Sha256Sums.txt.new",
                    &self.targets[2],
                    "new hash manifest\n".as_bytes(),
                ),
            ];
            staged_files
                .into_iter()
                .map(|(kind, name, destination, content)| {
                    let staged = self.transaction.join(name);
                    fs::write(&staged, content).unwrap();
                    DeploymentFile::new(
                        kind,
                        staged,
                        destination.clone(),
                        self.transaction.join(format!("{name}.backup")),
                        super::sha256_file(&self.transaction.join(name)).unwrap(),
                    )
                })
                .collect()
        }

        fn hashes(&self) -> Vec<String> {
            self.targets
                .iter()
                .map(|path| super::sha256_file(path).unwrap())
                .collect()
        }
    }

    #[cfg(windows)]
    impl Drop for DeploymentFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[cfg(windows)]
    fn create_test_root() -> PathBuf {
        use std::fs;

        for _ in 0..32 {
            let path = std::env::temp_dir().join(format!(
                "antidefender-release-transaction-test-{}-{}",
                std::process::id(),
                super::TEMP_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create deployment test root: {error}"),
            }
        }
        panic!("could not create a unique deployment test root");
    }

    #[cfg(windows)]
    fn prepare_test_launcher(
        fixture: &DeploymentFixture,
        failure_injection: &mut super::DeploymentFailureInjection,
    ) -> super::DeploymentFile {
        super::prepare_launcher_output(
            &fixture.root,
            &fixture.gui_source,
            &fixture.launcher_destination,
            &fixture.transaction,
            failure_injection,
        )
        .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn launcher_staging_failure_leaves_all_deployment_targets_unchanged() {
        use super::{DeploymentFailureInjection, DeploymentFailurePoint};

        let fixture = DeploymentFixture::new();
        let before = fixture.hashes();
        let mut injection = DeploymentFailureInjection {
            point: Some(DeploymentFailurePoint::LauncherStage),
        };

        let result = super::prepare_launcher_output(
            &fixture.root,
            &fixture.gui_source,
            &fixture.launcher_destination,
            &fixture.transaction,
            &mut injection,
        );

        assert!(result.unwrap_err().contains("LauncherStage"));
        assert_eq!(fixture.hashes(), before);
        assert!(!fixture.transaction.join("LauncherOutput.exe.new").exists());
    }

    #[cfg(windows)]
    #[test]
    fn launcher_replace_failure_rolls_back_main_files_and_manifest() {
        use super::{DeploymentFailureInjection, DeploymentFailurePoint, DeploymentFileKind};

        let fixture = DeploymentFixture::new();
        let before = fixture.hashes();
        let mut injection = DeploymentFailureInjection {
            point: Some(DeploymentFailurePoint::BeforeReplace(
                DeploymentFileKind::LauncherOutput,
            )),
        };
        let mut destinations = fixture.main_destinations();
        destinations.push(prepare_test_launcher(&fixture, &mut injection));

        let result = super::commit_deployment(&fixture.root, &destinations, &mut injection);

        assert!(result.unwrap_err().contains("LauncherOutput"));
        assert_eq!(fixture.hashes(), before);
    }

    #[cfg(windows)]
    #[test]
    fn launcher_verification_failure_rolls_back_all_deployment_targets() {
        use super::{DeploymentFailureInjection, DeploymentFailurePoint, DeploymentFileKind};

        let fixture = DeploymentFixture::new();
        let before = fixture.hashes();
        let mut injection = DeploymentFailureInjection {
            point: Some(DeploymentFailurePoint::AfterReplaceBeforeVerify(
                DeploymentFileKind::LauncherOutput,
            )),
        };
        let mut destinations = fixture.main_destinations();
        destinations.push(prepare_test_launcher(&fixture, &mut injection));

        let result = super::commit_deployment(&fixture.root, &destinations, &mut injection);

        assert!(result.unwrap_err().contains("LauncherOutput"));
        assert_eq!(fixture.hashes(), before);
    }

    #[cfg(windows)]
    #[test]
    fn main_commit_failure_rolls_back_prior_files_before_launcher_commit() {
        use super::{DeploymentFailureInjection, DeploymentFailurePoint, DeploymentFileKind};

        let fixture = DeploymentFixture::new();
        let before = fixture.hashes();
        let mut injection = DeploymentFailureInjection {
            point: Some(DeploymentFailurePoint::BeforeReplace(
                DeploymentFileKind::MainCli,
            )),
        };
        let mut destinations = fixture.main_destinations();
        destinations.push(prepare_test_launcher(&fixture, &mut injection));

        let result = super::commit_deployment(&fixture.root, &destinations, &mut injection);

        assert!(result.unwrap_err().contains("MainCli"));
        assert_eq!(fixture.hashes(), before);
    }
}
