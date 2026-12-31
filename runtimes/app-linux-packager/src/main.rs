use flate2::{Compression, GzBuilder};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};
use tar::{Builder, EntryType, Header};
use tempfile::Builder as TempFileBuilder;

const APP_NAME: &str = "OSXUtility";
const EXECUTABLE_NAME: &str = "osxutility-unified";
const INSTALL_ROOT: &str = "opt/osxutility";
const MAX_ACTIVE_VERSION_BYTES: u64 = 256;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_LICENSE_BYTES: u64 = 128 * 1024;
const MAX_COMPILED_RULE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_RULE_COUNT: u64 = 50_000;

fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Linux 打包失败：{error}");
            ExitCode::from(1)
        }
    }
}

fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let parsed = parse_arguments(arguments)?;
    if parsed.help {
        println!("{USAGE}");
        return Ok(());
    }
    let project_root = canonical_directory(&parsed.project_root, "Project root")?;
    let binary_path = match parsed.build_target.as_deref() {
        Some(target) => build_linux_release_binary(&project_root, target)?,
        None => parsed.binary,
    };
    let binary = canonical_regular_file(&binary_path, "Release binary")?;
    let architecture = validate_elf_binary(&binary)?;
    let output = prepare_output(&parsed.output)?;
    let yara_root = parsed
        .yara_database
        .unwrap_or_else(|| project_root.join("databases/yaraX"));
    let yara_bundle = match load_active_yara_bundle(&yara_root, parsed.yara_database_explicit)? {
        Some(bundle) => Some(bundle),
        None => {
            eprintln!("警告：未找到 YARA-X 活动规则库，本 Linux 包不含独立扫描规则资源。");
            None
        }
    };
    let icon = project_root.join("assets/AppIcon.iconset/icon_256x256.png");
    canonical_regular_file(&icon, "Application icon")?;

    write_package(
        &binary,
        &output,
        &project_root,
        &icon,
        architecture,
        yara_bundle.as_ref(),
    )?;
    println!("{}", output.display());
    Ok(())
}

const USAGE: &str = "用法：\n  package-unified-linux <linux-elf> <output.tar.gz> [--project-root <repo>] [--yara-database <databases/yaraX>]\n  package-unified-linux --build <output.tar.gz> --target <x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu> [--project-root <repo>] [--yara-database <databases/yaraX>]\n\n生成解压到 /opt/osxutility 的 Linux x86_64 或 AArch64 可移植归档。--build 会使用 Cargo 构建 Rust app-unified release 二进制。规则库参数省略时从项目根目录 databases/yaraX 查找。";

struct Arguments {
    binary: PathBuf,
    output: PathBuf,
    project_root: PathBuf,
    yara_database: Option<PathBuf>,
    yara_database_explicit: bool,
    build_target: Option<String>,
    help: bool,
}

fn parse_arguments(arguments: impl IntoIterator<Item = OsString>) -> Result<Arguments, String> {
    let values = arguments.into_iter().collect::<Vec<_>>();
    if values
        .first()
        .is_some_and(|value| value == "--help" || value == "-h")
    {
        return Ok(Arguments {
            binary: PathBuf::new(),
            output: PathBuf::new(),
            project_root: project_root(),
            yara_database: None,
            yara_database_explicit: false,
            build_target: None,
            help: true,
        });
    }
    if values.is_empty() {
        return Err(USAGE.to_owned());
    }
    let build_mode = values[0] == "--build";
    if values.len() < 2 {
        return Err(USAGE.to_owned());
    }
    let (binary, output, mut index) = if build_mode {
        (PathBuf::new(), PathBuf::from(&values[1]), 2)
    } else {
        (PathBuf::from(&values[0]), PathBuf::from(&values[1]), 2)
    };
    let mut project_root = project_root();
    let mut yara_database = None;
    let mut yara_database_explicit = false;
    let mut build_target = None;
    while index < values.len() {
        let option = values[index]
            .to_str()
            .ok_or_else(|| "命令选项不是有效 UTF-8。".to_owned())?;
        index += 1;
        let value = values
            .get(index)
            .ok_or_else(|| format!("命令选项 {option} 缺少参数。"))?;
        index += 1;
        match option {
            "--project-root" => project_root = PathBuf::from(value),
            "--target" if build_mode => {
                if build_target
                    .replace(
                        value
                            .to_str()
                            .ok_or_else(|| "Linux build target 不是有效 UTF-8。".to_owned())?
                            .to_owned(),
                    )
                    .is_some()
                {
                    return Err("--target 只能指定一次。".to_owned());
                }
            }
            "--yara-database" => {
                if yara_database_explicit {
                    return Err("--yara-database 只能指定一次。".to_owned());
                }
                yara_database = Some(PathBuf::from(value));
                yara_database_explicit = true;
            }
            _ => return Err(format!("未知参数：{option}\n\n{USAGE}")),
        }
    }
    if build_mode && build_target.is_none() {
        return Err("--build 必须同时指定 --target。\n\n".to_owned() + USAGE);
    }
    Ok(Arguments {
        binary,
        output,
        project_root,
        yara_database,
        yara_database_explicit,
        build_target,
        help: false,
    })
}

fn build_linux_release_binary(project_root: &Path, target: &str) -> Result<PathBuf, String> {
    if !matches!(
        target,
        "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu"
    ) {
        return Err(format!(
            "不支持 Linux build target {target}；仅支持 x86_64-unknown-linux-gnu 和 aarch64-unknown-linux-gnu。"
        ));
    }

    let target_directory = project_root.join("outputs/cargo-target");
    eprintln!("正在构建 Linux release：target={target}");
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = Command::new(cargo)
        .current_dir(project_root)
        .arg("build")
        .arg("--locked")
        .arg("--release")
        .arg("--package")
        .arg("app-unified")
        .arg("--bin")
        .arg(EXECUTABLE_NAME)
        .arg("--target")
        .arg(target)
        .arg("--target-dir")
        .arg(&target_directory)
        .status()
        .map_err(|error| format!("无法启动 Cargo 构建：{error}"))?;
    if !status.success() {
        return Err(format!(
            "Cargo Linux release 构建失败，target={target}，退出码 {}。",
            status.code().unwrap_or(1)
        ));
    }

    Ok(target_directory
        .join(target)
        .join("release")
        .join(EXECUTABLE_NAME))
}

fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn canonical_directory(path: &Path, label: &str) -> Result<PathBuf, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{label} is unavailable: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!("{label} must be a regular directory."));
    }
    path.canonicalize()
        .map_err(|error| format!("Could not resolve {label}: {error}"))
}

fn canonical_regular_file(path: &Path, label: &str) -> Result<PathBuf, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("{label} is unavailable: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(format!("{label} must be a regular file."));
    }
    path.canonicalize()
        .map_err(|error| format!("Could not resolve {label}: {error}"))
}

fn validate_elf_binary(path: &Path) -> Result<&'static str, String> {
    let mut binary =
        File::open(path).map_err(|error| format!("Could not open release binary: {error}"))?;
    let mut header = [0_u8; 20];
    binary
        .read_exact(&mut header)
        .map_err(|error| format!("Could not read ELF header: {error}"))?;
    if &header[..4] != b"\x7fELF" || header[4] != 2 || header[5] != 1 {
        return Err("Release binary must be a little-endian 64-bit Linux ELF.".to_owned());
    }
    if !matches!(u16::from_le_bytes([header[16], header[17]]), 2 | 3) {
        return Err(
            "Release ELF must be an executable or position-independent executable.".to_owned(),
        );
    }
    match u16::from_le_bytes([header[18], header[19]]) {
        62 => Ok("x86_64"),
        183 => Ok("aarch64"),
        _ => Err("Release ELF architecture must be x86_64 or AArch64.".to_owned()),
    }
}

fn prepare_output(path: &Path) -> Result<PathBuf, String> {
    if path.extension().is_none_or(|extension| extension != "gz")
        || path
            .file_name()
            .is_none_or(|name| !name.to_string_lossy().ends_with(".tar.gz"))
    {
        return Err("输出文件名必须以 .tar.gz 结尾。".to_owned());
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create output directory: {error}"))?;
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("Could not resolve output directory: {error}"))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| "输出路径缺少文件名。".to_owned())?;
    let output = parent.join(file_name);
    if fs::symlink_metadata(&output).is_ok() {
        return Err(format!("拒绝覆盖已有输出：{}", output.display()));
    }
    Ok(output)
}

struct ActiveYaraBundle {
    active_version: String,
    manifest: Vec<u8>,
    license: Vec<u8>,
    compiled: Vec<u8>,
}

fn load_active_yara_bundle(
    root: &Path,
    explicit: bool,
) -> Result<Option<ActiveYaraBundle>, String> {
    let root_metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if !explicit && error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("YARA-X resource directory is unavailable: {error}")),
    };
    if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
        return Err("YARA-X resource root must be a regular directory.".to_owned());
    }
    let active_path = root.join("ActiveVersion.txt");
    let active_bytes = read_bounded_regular_file(&active_path, MAX_ACTIVE_VERSION_BYTES)?;
    let active_version = std::str::from_utf8(&active_bytes)
        .map_err(|_| "YARA-X active version is not UTF-8.".to_owned())?
        .trim()
        .to_owned();
    let (commit, version) = active_version
        .split_once('-')
        .ok_or_else(|| "YARA-X active version format is invalid.".to_owned())?;
    if commit.len() != 40
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !valid_version(version)
        || version != yara_x::VERSION
    {
        return Err("YARA-X active version is incompatible with the packager.".to_owned());
    }
    let versions_root = root.join("versions");
    require_directory(&versions_root)?;
    let version_root = versions_root.join(&active_version);
    require_directory(&version_root)?;
    let manifest = read_bounded_regular_file(
        &version_root.join("RuleDatabaseManifest.json"),
        MAX_MANIFEST_BYTES,
    )?;
    let manifest_json: Value = serde_json::from_slice(&manifest)
        .map_err(|_| "YARA-X manifest cannot be parsed.".to_owned())?;
    let field = |name: &str| manifest_json.get(name).and_then(Value::as_str);
    let rule_count = manifest_json
        .get("RuleCount")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let compiled_hash = field("CompiledRulesSha256").unwrap_or_default();
    let archive_hash = field("ArchiveSha256").unwrap_or_default();
    if field("Engine") != Some("YARA-X")
        || field("RuleSource") != Some("ReversingLabs/reversinglabs-yara-rules")
        || field("Commit") != Some(commit)
        || field("YaraXVersion") != Some(yara_x::VERSION)
        || field("License") != Some("MIT")
        || field("LicensePath") != Some("LICENSE")
        || rule_count == 0
        || rule_count > MAX_RULE_COUNT
        || !valid_sha256(compiled_hash)
        || !valid_sha256(archive_hash)
    {
        return Err("YARA-X manifest provenance or engine version is invalid.".to_owned());
    }
    let license = read_bounded_regular_file(&version_root.join("LICENSE"), MAX_LICENSE_BYTES)?;
    let license_text = String::from_utf8_lossy(&license);
    if !license_text.contains("Permission is hereby granted, free of charge")
        || !license_text.contains("The above copyright notice and this permission notice")
        || !license_text.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
    {
        return Err("YARA-X MIT license verification failed.".to_owned());
    }
    let compiled = read_bounded_regular_file(
        &version_root.join("yara-rules.yarc"),
        MAX_COMPILED_RULE_BYTES,
    )?;
    let actual_hash = format!("{:x}", Sha256::digest(&compiled));
    if !actual_hash.eq_ignore_ascii_case(compiled_hash) {
        return Err("YARA-X compiled database SHA-256 does not match its manifest.".to_owned());
    }
    let rules = yara_x::Rules::deserialize(&compiled)
        .map_err(|_| "YARA-X compiled database cannot be loaded by this engine.".to_owned())?;
    if usize::try_from(rule_count).ok() != Some(rules.iter().len()) || rules.iter().len() == 0 {
        return Err("YARA-X compiled rule count does not match its manifest.".to_owned());
    }
    Ok(Some(ActiveYaraBundle {
        active_version,
        manifest,
        license,
        compiled,
    }))
}

fn require_directory(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("YARA-X directory is unavailable: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("YARA-X path must be a regular directory.".to_owned());
    }
    Ok(())
}

fn read_bounded_regular_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("YARA-X resource is unavailable: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit {
        return Err("YARA-X resource is not a bounded regular file.".to_owned());
    }
    let bytes =
        fs::read(path).map_err(|error| format!("Could not read YARA-X resource: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err("YARA-X resource exceeds its size limit.".to_owned());
    }
    Ok(bytes)
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_version(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn write_package(
    binary: &Path,
    output: &Path,
    project_root: &Path,
    icon: &Path,
    architecture: &str,
    yara_bundle: Option<&ActiveYaraBundle>,
) -> Result<(), String> {
    let parent = output
        .parent()
        .ok_or_else(|| "输出路径缺少父目录。".to_owned())?;
    let temporary = TempFileBuilder::new()
        .prefix(".osxutility-linux-package-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create package staging file: {error}"))?;
    let temporary_file = temporary
        .reopen()
        .map_err(|error| format!("Could not open package staging file: {error}"))?;
    let encoder = GzBuilder::new()
        .mtime(0)
        .write(temporary_file, Compression::default());
    let mut archive = Builder::new(encoder);
    archive.mode(tar::HeaderMode::Deterministic);
    let mut directories = BTreeSet::new();
    append_file(
        &mut archive,
        binary,
        &format!("{INSTALL_ROOT}/bin/{EXECUTABLE_NAME}"),
        0o755,
        &mut directories,
    )?;
    append_bytes(
        &mut archive,
        &format!("{INSTALL_ROOT}/share/applications/osxutility.desktop"),
        desktop_entry().as_bytes(),
        0o644,
        &mut directories,
    )?;
    append_file(
        &mut archive,
        icon,
        &format!("{INSTALL_ROOT}/share/icons/hicolor/256x256/apps/osxutility.png"),
        0o644,
        &mut directories,
    )?;
    append_bytes(
        &mut archive,
        &format!("{INSTALL_ROOT}/share/doc/osxutility/README.md"),
        package_readme(architecture, yara_bundle.is_some()).as_bytes(),
        0o644,
        &mut directories,
    )?;
    append_project_file(
        &mut archive,
        project_root,
        &project_root.join("ThirdPartyNotices.md"),
        &format!("{INSTALL_ROOT}/share/doc/osxutility/ThirdPartyNotices.md"),
        0o644,
        &mut directories,
    )?;
    append_license_tree(&mut archive, project_root, &mut directories)?;
    if let Some(bundle) = yara_bundle {
        append_bytes(
            &mut archive,
            &format!("{INSTALL_ROOT}/share/osxutility/databases/yaraX/ActiveVersion.txt"),
            format!("{}\n", bundle.active_version).as_bytes(),
            0o644,
            &mut directories,
        )?;
        let version_prefix = format!(
            "{INSTALL_ROOT}/share/osxutility/databases/yaraX/versions/{}/",
            bundle.active_version
        );
        append_bytes(
            &mut archive,
            &format!("{version_prefix}RuleDatabaseManifest.json"),
            &bundle.manifest,
            0o644,
            &mut directories,
        )?;
        append_bytes(
            &mut archive,
            &format!("{version_prefix}LICENSE"),
            &bundle.license,
            0o644,
            &mut directories,
        )?;
        append_bytes(
            &mut archive,
            &format!("{version_prefix}yara-rules.yarc"),
            &bundle.compiled,
            0o644,
            &mut directories,
        )?;
    }
    let encoder = archive
        .into_inner()
        .map_err(|error| format!("Could not finish package archive: {error}"))?;
    let staged_file = encoder
        .finish()
        .map_err(|error| format!("Could not finish gzip stream: {error}"))?;
    staged_file
        .sync_all()
        .map_err(|error| format!("Could not flush package archive: {error}"))?;
    #[cfg(unix)]
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))
        .map_err(|error| format!("Could not set package archive permissions: {error}"))?;
    #[cfg(unix)]
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| format!("Could not flush package archive permissions: {error}"))?;
    if fs::symlink_metadata(output).is_ok() {
        return Err(format!("拒绝覆盖已有输出：{}", output.display()));
    }
    temporary
        .persist_noclobber(output)
        .map_err(|error| format!("Could not publish package archive: {}", error.error))?;
    Ok(())
}

fn append_file<W: Write>(
    archive: &mut Builder<W>,
    source: &Path,
    archive_path: &str,
    mode: u32,
    directories: &mut BTreeSet<String>,
) -> Result<(), String> {
    let metadata = regular_file_metadata(source)?;
    append_parent_directories(archive, archive_path, directories)?;
    let file =
        File::open(source).map_err(|error| format!("Could not open package input: {error}"))?;
    if file
        .metadata()
        .map_err(|error| format!("Could not inspect package input: {error}"))?
        .len()
        != metadata.len()
    {
        return Err("Package input changed while the archive was being assembled.".to_owned());
    }
    let mut header = regular_header(metadata.len(), mode);
    archive
        .append_data(&mut header, archive_path, file)
        .map_err(|error| format!("Could not add package input: {error}"))
}

fn append_project_file<W: Write>(
    archive: &mut Builder<W>,
    project_root: &Path,
    source: &Path,
    archive_path: &str,
    mode: u32,
    directories: &mut BTreeSet<String>,
) -> Result<(), String> {
    let source = canonical_regular_file(source, "Project resource")?;
    if !source.starts_with(project_root) {
        return Err("Project resource must remain inside the project root.".to_owned());
    }
    append_file(archive, &source, archive_path, mode, directories)
}

fn append_license_tree<W: Write>(
    archive: &mut Builder<W>,
    project_root: &Path,
    directories: &mut BTreeSet<String>,
) -> Result<(), String> {
    let root = project_root.join("LICENSES");
    let metadata = fs::symlink_metadata(&root)
        .map_err(|error| format!("LICENSES directory is unavailable: {error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("LICENSES must be a regular directory.".to_owned());
    }
    let mut pending = vec![root.clone()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("Could not read LICENSES directory: {error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("Could not read LICENSES entry: {error}"))?;
            let path = entry.path();
            let item_metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("Could not inspect LICENSES entry: {error}"))?;
            if item_metadata.file_type().is_symlink() {
                return Err("LICENSES cannot contain symbolic links.".to_owned());
            }
            if item_metadata.is_dir() {
                pending.push(path);
            } else if item_metadata.is_file() {
                files.push(path);
            } else {
                return Err("LICENSES can contain only regular files and directories.".to_owned());
            }
        }
    }
    files.sort();
    for source in files {
        let relative = source
            .strip_prefix(project_root)
            .map_err(|_| "LICENSES resource escaped the project root.".to_owned())?;
        let archive_path = Path::new(INSTALL_ROOT)
            .join("share/doc/osxutility")
            .join(relative);
        let archive_path = archive_path
            .to_str()
            .ok_or_else(|| "LICENSES archive path is not UTF-8.".to_owned())?;
        append_file(archive, &source, archive_path, 0o644, directories)?;
    }
    Ok(())
}

fn regular_file_metadata(path: &Path) -> Result<Metadata, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Package input is unavailable: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("Package inputs must be regular non-symbolic files.".to_owned());
    }
    Ok(metadata)
}

fn append_bytes<W: Write>(
    archive: &mut Builder<W>,
    archive_path: &str,
    bytes: &[u8],
    mode: u32,
    directories: &mut BTreeSet<String>,
) -> Result<(), String> {
    append_parent_directories(archive, archive_path, directories)?;
    let mut header = regular_header(bytes.len() as u64, mode);
    archive
        .append_data(&mut header, archive_path, bytes)
        .map_err(|error| format!("Could not write package resource: {error}"))
}

fn append_parent_directories<W: Write>(
    archive: &mut Builder<W>,
    archive_path: &str,
    directories: &mut BTreeSet<String>,
) -> Result<(), String> {
    let path = Path::new(archive_path);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("Unsafe package archive path.".to_owned());
    }
    let mut current = String::new();
    for component in path.parent().into_iter().flat_map(Path::components) {
        let Component::Normal(component) = component else {
            continue;
        };
        if !current.is_empty() {
            current.push('/');
        }
        current.push_str(
            component
                .to_str()
                .ok_or_else(|| "Package archive path is not UTF-8.".to_owned())?,
        );
        if directories.insert(current.clone()) {
            let mut header = Header::new_gnu();
            header.set_entry_type(EntryType::Directory);
            header.set_size(0);
            header.set_mode(0o755);
            header.set_uid(0);
            header.set_gid(0);
            header.set_mtime(0);
            header.set_cksum();
            archive
                .append_data(&mut header, format!("{current}/"), io::empty())
                .map_err(|error| format!("Could not write package directory: {error}"))?;
        }
    }
    Ok(())
}

fn regular_header(size: u64, mode: u32) -> Header {
    let mut header = Header::new_gnu();
    header.set_entry_type(EntryType::Regular);
    header.set_size(size);
    header.set_mode(mode);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_cksum();
    header
}

fn desktop_entry() -> &'static str {
    "[Desktop Entry]\nType=Application\nName=OSXUtility\nName[zh_CN]=OSXUtility\nName[zh_TW]=OSXUtility\nComment=Cross-platform system utility\nExec=/opt/osxutility/bin/osxutility-unified\nTryExec=/opt/osxutility/bin/osxutility-unified\nIcon=/opt/osxutility/share/icons/hicolor/256x256/apps/osxutility.png\nTerminal=false\nCategories=Utility;System;\nStartupNotify=true\n"
}

fn package_readme(architecture: &str, includes_yara: bool) -> String {
    let yara_note = if includes_yara {
        "This archive includes the validated active ReversingLabs YARA-X database. Its MIT license is included under share/doc/osxutility/LICENSES/.\n"
    } else {
        "This archive does not include a standalone YARA-X database. The scan page can report rules unavailable until a valid database is installed or updated.\n"
    };
    format!(
        "# {APP_NAME} Linux package\n\nVersion: {}\nArchitecture: {architecture}\n\nThis portable tar.gz installs under `/opt/osxutility`. Extract it from the filesystem root so the executable and shared resources remain together:\n\n```sh\nsudo tar -xzf osxutility-{}-linux-{architecture}.tar.gz -C /\nsudo install -D -m 0644 /opt/osxutility/share/applications/osxutility.desktop /usr/share/applications/osxutility.desktop\n```\n\nLaunch the application from the desktop menu or run `/opt/osxutility/bin/{EXECUTABLE_NAME}`. The archive includes the project's third-party notices and license files under `/opt/osxutility/share/doc/osxutility/`. A graphical Linux session and system libraries compatible with the release binary are required. X11 sessions also need `libxkbcommon-x11.so.0` (Ubuntu package `libxkbcommon-x11-0`).\n\n{yara_note}",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_VERSION")
    )
}
