use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output};

const SPARKLE_FEED_URL: &str =
    "https://github.com/Yumore/OSXUtility/releases/latest/download/appcast.xml";
const MAIN_INFO_TEMPLATE: &str = include_str!("../resources/Info.plist.template");

fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("打包失败：{error}");
            ExitCode::from(1)
        }
    }
}

fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let Some(arguments) = parse_arguments(arguments)? else {
        return Ok(());
    };
    if env::consts::OS != "macos" {
        return Err("统一 macOS 应用打包器仅支持 macOS。".to_owned());
    }

    let root = project_root();
    let short_version = nonempty_environment("OSXUTILITY_SHORT_VERSION")
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    let build_version = nonempty_environment("OSXUTILITY_BUILD_VERSION")
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    let sparkle_public_key = env::var("OSXUTILITY_SPARKLE_PUBLIC_ED_KEY").unwrap_or_default();
    validate_short_version(&short_version)?;
    validate_build_version(&build_version)?;
    validate_sparkle_public_key(&sparkle_public_key)?;

    validate_executable(&arguments.source_binary, "Release binary")?;
    validate_executable(&arguments.finder_extension_binary, "Finder Sync extension")?;
    validate_finder_extension_type(&arguments.finder_extension_binary)?;
    validate_architectures(&arguments.source_binary, &arguments.finder_extension_binary)?;

    let output_bundle = prepare_output_path(&arguments.output_bundle)?;
    let staging = StagingDirectory::create(output_bundle.parent().expect("output has a parent"))?;
    let bundle = staging.path().join(
        output_bundle
            .file_name()
            .ok_or_else(|| "输出应用包路径缺少名称。".to_owned())?,
    );
    assemble_bundle(
        &root,
        &arguments.source_binary,
        &arguments.finder_extension_binary,
        &bundle,
        &short_version,
        &build_version,
        &sparkle_public_key,
    )?;

    if path_exists_or_is_symlink(&output_bundle)? {
        return Err(format!(
            "打包期间输出路径已出现，拒绝覆盖：{}",
            output_bundle.display()
        ));
    }
    fs::rename(&bundle, &output_bundle)
        .map_err(|error| format!("发布应用包 {} 失败：{error}", output_bundle.display()))?;
    println!("{}", arguments.output_bundle.display());
    Ok(())
}

struct Arguments {
    source_binary: PathBuf,
    output_bundle: PathBuf,
    finder_extension_binary: PathBuf,
}

fn parse_arguments(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<Option<Arguments>, String> {
    let root = project_root();
    let mut arguments = arguments.into_iter();
    let first = arguments.next();
    if first.as_ref().is_some_and(is_help_argument) {
        print_usage();
        return Ok(None);
    }
    let source_binary =
        nonempty_path(first).unwrap_or_else(|| root.join("target/release/osxutility-unified"));
    let output_bundle =
        nonempty_path(arguments.next()).unwrap_or_else(|| root.join("dist/OSXUtility-Unified.app"));
    let finder_extension_binary = nonempty_path(arguments.next())
        .unwrap_or_else(|| root.join("target/release/finder-uninstall-extension"));
    if let Some(extra) = arguments.next() {
        return Err(format!("参数过多：{}", extra.to_string_lossy()));
    }
    Ok(Some(Arguments {
        source_binary,
        output_bundle,
        finder_extension_binary,
    }))
}

fn is_help_argument(argument: &OsString) -> bool {
    argument == "-h" || argument == "--help"
}

fn nonempty_path(path: Option<OsString>) -> Option<PathBuf> {
    path.filter(|path| !path.is_empty()).map(PathBuf::from)
}

fn print_usage() {
    println!("用法：package-unified-macos [release-binary] [output.app] [finder-extension-binary]");
}

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("macOS packager crate must be under runtimes/")
        .to_path_buf()
}

fn nonempty_environment(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn validate_short_version(value: &str) -> Result<(), String> {
    let mut characters = value.chars();
    let valid_first = characters
        .next()
        .is_some_and(|character| character.is_ascii_alphanumeric());
    let valid_rest = characters.all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '.' | '+' | '_' | '-')
    });
    if !valid_first || !valid_rest || value.len() > 64 {
        return Err("OSXUTILITY_SHORT_VERSION 必须是 1 至 64 字节的受限版本字符串。".to_owned());
    }
    Ok(())
}

fn validate_build_version(value: &str) -> Result<(), String> {
    let components = value.split('.').collect::<Vec<_>>();
    if !(1..=3).contains(&components.len())
        || components.iter().any(|component| {
            component.is_empty() || !component.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err("OSXUTILITY_BUILD_VERSION 必须包含一至三个由点分隔的数字部分。".to_owned());
    }
    Ok(())
}

fn validate_sparkle_public_key(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    if value.len() != 44
        || !value.ends_with('=')
        || !value
            .bytes()
            .take(43)
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
    {
        return Err(
            "OSXUTILITY_SPARKLE_PUBLIC_ED_KEY 必须是 Base64 编码的 EdDSA 公钥。".to_owned(),
        );
    }
    let decoded = STANDARD
        .decode(value)
        .map_err(|_| "OSXUTILITY_SPARKLE_PUBLIC_ED_KEY 不是有效的 Base64。".to_owned())?;
    if decoded.len() != 32 {
        return Err("OSXUTILITY_SPARKLE_PUBLIC_ED_KEY 解码后必须为 32 字节。".to_owned());
    }
    Ok(())
}

fn validate_executable(path: &Path, label: &str) -> Result<(), String> {
    let metadata =
        fs::metadata(path).map_err(|_| format!("{label} 缺失或不可读取：{}", path.display()))?;
    if !metadata.is_file() || !is_executable(path) {
        return Err(format!("{label} 必须是可执行文件：{}", path.display()));
    }
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    fs::metadata(path).is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

fn validate_finder_extension_type(path: &Path) -> Result<(), String> {
    let output = run_output("file", &["-b", "--"], path)?;
    let description = String::from_utf8_lossy(&output.stdout);
    if !description.contains("executable") {
        return Err(format!(
            "Finder Sync 扩展必须是 Mach-O 可执行文件：{}",
            path.display()
        ));
    }
    Ok(())
}

fn validate_architectures(app: &Path, extension: &Path) -> Result<(), String> {
    let app_architectures = read_architectures(app)?;
    let extension_architectures = read_architectures(extension)?;
    for architecture in app_architectures {
        if !extension_architectures.contains(&architecture) {
            return Err(format!(
                "Finder Sync 扩展缺少应用架构 {architecture}：{}",
                extension.display()
            ));
        }
    }
    Ok(())
}

fn read_architectures(path: &Path) -> Result<Vec<String>, String> {
    let output = run_output("lipo", &["-archs"], path)?;
    let architectures = String::from_utf8_lossy(&output.stdout)
        .split_ascii_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if architectures.is_empty() {
        return Err(format!("无法从 Mach-O 文件读取架构：{}", path.display()));
    }
    Ok(architectures)
}

fn run_output(program: &str, prefix_arguments: &[&str], path: &Path) -> Result<Output, String> {
    let output = Command::new(program)
        .args(prefix_arguments)
        .arg(path)
        .output()
        .map_err(|error| format!("启动 {program} 失败：{error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{program} 处理 {} 失败：{}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output)
}

fn prepare_output_path(path: &Path) -> Result<PathBuf, String> {
    if path_exists_or_is_symlink(path)? {
        return Err(format!("输出已存在：{}", path.display()));
    }
    let name = path
        .file_name()
        .ok_or_else(|| "输出应用包路径缺少名称。".to_owned())?;
    if !name.to_string_lossy().ends_with(".app") {
        return Err("输出应用包必须以 .app 结尾。".to_owned());
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("创建输出父目录 {} 失败：{error}", parent.display()))?;
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("解析输出父目录 {} 失败：{error}", parent.display()))?;
    let output = parent.join(name);
    if path_exists_or_is_symlink(&output)? {
        return Err(format!("输出已存在：{}", output.display()));
    }
    Ok(output)
}

fn path_exists_or_is_symlink(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("检查路径 {} 失败：{error}", path.display())),
    }
}

fn assemble_bundle(
    root: &Path,
    source_binary: &Path,
    finder_extension_binary: &Path,
    bundle: &Path,
    short_version: &str,
    build_version: &str,
    sparkle_public_key: &str,
) -> Result<(), String> {
    let contents = bundle.join("Contents");
    let main_executable = contents.join("MacOS/osxutility-unified");
    let main_resources = contents.join("Resources");
    let helper_bundle = contents.join("Library/LoginItems/OSXUtilityMenuBarAgent.app");
    let helper_executable = helper_bundle.join("Contents/MacOS/OSXUtilityMenuBarAgent");
    let extension_bundle = contents.join("PlugIns/OSXUtilityFinderExtension.appex");
    let extension_executable = extension_bundle.join("Contents/MacOS/OSXUtilityFinderExtension");

    for directory in [
        contents.join("MacOS"),
        main_resources.clone(),
        helper_bundle.join("Contents/MacOS"),
        extension_bundle.join("Contents/MacOS"),
    ] {
        fs::create_dir_all(&directory)
            .map_err(|error| format!("创建应用包目录 {} 失败：{error}", directory.display()))?;
    }

    copy_file_with_mode(source_binary, &main_executable, 0o755)?;
    copy_file_with_mode(source_binary, &helper_executable, 0o755)?;
    copy_file_with_mode(finder_extension_binary, &extension_executable, 0o755)?;
    copy_file_with_mode(
        &root.join("runtimes/finder-uninstall-extension/Info.plist"),
        &extension_bundle.join("Contents/Info.plist"),
        0o644,
    )?;

    let helper_info = helper_info_plist(short_version, build_version);
    fs::write(helper_bundle.join("Contents/Info.plist"), helper_info)
        .map_err(|error| format!("写入菜单栏助手 Info.plist 失败：{error}"))?;
    let main_info = MAIN_INFO_TEMPLATE
        .replace("{{SHORT_VERSION}}", short_version)
        .replace("{{BUILD_VERSION}}", build_version)
        .replace("{{SPARKLE_FEED_URL}}", SPARKLE_FEED_URL)
        .replace("{{SPARKLE_PUBLIC_KEY}}", sparkle_public_key);
    fs::write(contents.join("Info.plist"), main_info)
        .map_err(|error| format!("写入应用 Info.plist 失败：{error}"))?;

    let icon_staging = staging_sibling(bundle, "AppIcon.iconset");
    fs::create_dir(&icon_staging).map_err(|error| format!("创建图标暂存目录失败：{error}"))?;
    copy_icon_pngs(&root.join("assets/AppIcon.iconset"), &icon_staging)?;
    run_checked(
        "iconutil",
        &[
            "-c".into(),
            "icns".into(),
            icon_staging.as_os_str().to_owned(),
            "-o".into(),
            main_resources.join("AppIcon.icns").into_os_string(),
        ],
    )?;

    copy_directory(&root.join("LICENSES"), &main_resources.join("Licenses"))?;
    copy_active_yara_database(root, &main_resources)?;
    // The Finder binary may itself be universal even in a single-architecture app.
    for arch in read_architectures(&extension_executable)? {
        let target = darwin_target(&arch)?;
        let output = main_resources.join("Licenses/crates").join(target);
        collect_cargo_licenses(root, &output, target)?;
        if output.join("missing-license-files.txt").is_file() {
            if env::var("OSXUTILITY_LOCAL_PREVIEW").as_deref() != Ok("1") {
                return Err(format!("Missing dependency licenses for {target}. Set OSXUTILITY_LOCAL_PREVIEW=1 only for a local preview."));
            }
            fs::write(
                main_resources.join("LOCAL-PREVIEW-ONLY.txt"),
                "Missing dependency licenses. Do not redistribute. See Licenses/crates/.",
            )
            .map_err(|error| error.to_string())?;
            eprintln!("LOCAL PREVIEW ONLY: incomplete dependency licenses for {target}");
        }
    }

    for info in [
        contents.join("Info.plist"),
        helper_bundle.join("Contents/Info.plist"),
        extension_bundle.join("Contents/Info.plist"),
    ] {
        run_checked("plutil", &["-lint".into(), info.into_os_string()])?;
    }
    run_checked(
        "codesign",
        &[
            "--force".into(),
            "--sign".into(),
            "-".into(),
            "--timestamp=none".into(),
            helper_bundle.into_os_string(),
        ],
    )?;
    run_checked(
        "codesign",
        &[
            "--force".into(),
            "--sign".into(),
            "-".into(),
            "--timestamp=none".into(),
            "--entitlements".into(),
            root.join("runtimes/finder-uninstall-extension/OSXUtilityFinderExtension.entitlements")
                .into_os_string(),
            extension_bundle.into_os_string(),
        ],
    )?;
    run_checked(
        "codesign",
        &[
            "--force".into(),
            "--sign".into(),
            "-".into(),
            "--timestamp=none".into(),
            bundle.as_os_str().to_owned(),
        ],
    )?;
    run_checked(
        "codesign",
        &[
            "--verify".into(),
            "--strict".into(),
            "--verbose=2".into(),
            bundle.as_os_str().to_owned(),
        ],
    )?;
    Ok(())
}

fn copy_active_yara_database(root: &Path, resources: &Path) -> Result<(), String> {
    let source_root = root.join("databases/yaraX");
    let source_metadata = match fs::symlink_metadata(&source_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("读取 YARA-X 资源目录失败：{error}")),
    };
    if !source_metadata.is_dir() || source_metadata.file_type().is_symlink() {
        return Err("YARA-X 资源目录必须是普通目录。".to_owned());
    }
    let active_bytes = read_bounded_regular_file(&source_root.join("ActiveVersion.txt"), 256)?;
    let active = std::str::from_utf8(&active_bytes)
        .map_err(|_| "YARA-X 活动规则库版本格式无效。".to_owned())?
        .trim();
    let (commit, version) = active
        .split_once('-')
        .ok_or_else(|| "YARA-X 活动规则库版本格式无效。".to_owned())?;
    if commit.len() != 40
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !valid_version(version)
    {
        return Err("YARA-X 活动规则库版本格式无效。".to_owned());
    }
    let source_version = source_root.join("versions").join(active);
    require_directory(&source_root.join("versions"))?;
    require_directory(&source_version)?;
    let manifest_bytes = read_bounded_regular_file(
        &source_version.join("RuleDatabaseManifest.json"),
        1024 * 1024,
    )?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| "YARA-X 规则清单无法解析。".to_owned())?;
    let field = |name: &str| manifest.get(name).and_then(serde_json::Value::as_str);
    let rule_count = manifest
        .get("RuleCount")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default();
    let expected_compiled_hash = field("CompiledRulesSha256").unwrap_or_default();
    let archive_hash = field("ArchiveSha256").unwrap_or_default();
    if field("Engine") != Some("YARA-X")
        || field("RuleSource") != Some("ReversingLabs/reversinglabs-yara-rules")
        || field("Commit") != Some(commit)
        || field("YaraXVersion") != Some(yara_x::VERSION)
        || version != yara_x::VERSION
        || rule_count == 0
        || field("License") != Some("MIT")
        || field("LicensePath") != Some("LICENSE")
        || !valid_sha256(expected_compiled_hash)
        || !valid_sha256(archive_hash)
    {
        return Err("YARA-X 活动规则库清单无效或与当前引擎不匹配。".to_owned());
    }
    let license = read_bounded_regular_file(&source_version.join("LICENSE"), 128 * 1024)?;
    let license = String::from_utf8_lossy(&license);
    if !license.contains("Permission is hereby granted, free of charge")
        || !license.contains("The above copyright notice and this permission notice")
        || !license.contains("THE SOFTWARE IS PROVIDED \"AS IS\"")
    {
        return Err("YARA-X MIT 许可证校验失败。".to_owned());
    }
    let compiled =
        read_bounded_regular_file(&source_version.join("yara-rules.yarc"), 512 * 1024 * 1024)?;
    let actual_compiled_hash = format!("{:x}", Sha256::digest(&compiled));
    if !actual_compiled_hash.eq_ignore_ascii_case(expected_compiled_hash) {
        return Err("YARA-X 编译规则库 SHA-256 校验失败。".to_owned());
    }
    let compiled_rules = yara_x::Rules::deserialize(compiled)
        .map_err(|_| "YARA-X 编译规则库无法由当前引擎载入。".to_owned())?;
    if usize::try_from(rule_count).ok() != Some(compiled_rules.iter().len())
        || compiled_rules.iter().len() == 0
    {
        return Err("YARA-X 编译规则数与活动清单不匹配。".to_owned());
    }
    let destination_root = resources.join("databases/yaraX");
    let destination_version = destination_root.join("versions").join(active);
    fs::create_dir_all(&destination_version)
        .map_err(|error| format!("创建 YARA-X 资源目录失败：{error}"))?;
    copy_file_with_mode(
        &source_root.join("ActiveVersion.txt"),
        &destination_root.join("ActiveVersion.txt"),
        0o644,
    )?;
    for name in ["RuleDatabaseManifest.json", "LICENSE", "yara-rules.yarc"] {
        copy_file_with_mode(
            &source_version.join(name),
            &destination_version.join(name),
            0o644,
        )?;
    }
    Ok(())
}

fn require_directory(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| format!("YARA-X 规则目录不可用：{}", path.display()))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("YARA-X 规则目录必须是普通目录。".to_owned());
    }
    Ok(())
}

fn read_bounded_regular_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| format!("YARA-X 规则资源不可用：{}", path.display()))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit {
        return Err("YARA-X 规则资源不是有效的普通文件。".to_owned());
    }
    let bytes = fs::read(path).map_err(|_| "YARA-X 规则资源读取失败。".to_owned())?;
    if bytes.len() as u64 > limit {
        return Err("YARA-X 规则资源超过安全上限。".to_owned());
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

fn staging_sibling(bundle: &Path, name: &str) -> PathBuf {
    bundle
        .parent()
        .expect("bundle has a staging parent")
        .join(name)
}

fn copy_icon_pngs(source: &Path, destination: &Path) -> Result<(), String> {
    let entries = fs::read_dir(source)
        .map_err(|error| format!("读取图标资源目录失败：{error}"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("枚举图标资源失败：{error}"))?;
    for entry in entries {
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension == "png") {
            let name = path
                .file_name()
                .ok_or_else(|| "图标文件缺少名称。".to_owned())?;
            copy_file_with_mode(&path, &destination.join(name), 0o644)?;
        }
    }
    Ok(())
}

fn copy_file_with_mode(source: &Path, destination: &Path, mode: u32) -> Result<(), String> {
    fs::copy(source, destination).map_err(|error| {
        format!(
            "复制 {} 到 {} 失败：{error}",
            source.display(),
            destination.display()
        )
    })?;
    set_file_mode(destination, mode)
}

#[cfg(unix)]
fn set_file_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = fs::Permissions::from_mode(mode);
    fs::set_permissions(path, permissions)
        .map_err(|error| format!("设置文件权限 {} 失败：{error}", path.display()))
}

#[cfg(not(unix))]
fn set_file_mode(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), String> {
    let status = Command::new("cp")
        .arg("-R")
        .arg("--")
        .arg(source)
        .arg(destination)
        .status()
        .map_err(|error| format!("启动 cp 复制许可证目录失败：{error}"))?;
    if !status.success() {
        return Err(format!("复制许可证目录失败，退出状态：{status}"));
    }
    Ok(())
}

fn darwin_target(arch: &str) -> Result<&'static str, String> {
    match arch {
        "x86_64" => Ok("x86_64-apple-darwin"),
        "arm64" => Ok("aarch64-apple-darwin"),
        _ => Err(format!("Unsupported Mach-O architecture: {arch}")),
    }
}

#[test]
fn license_targets_follow_macho_slices() {
    assert_eq!(darwin_target("arm64").unwrap(), "aarch64-apple-darwin");
    assert_eq!(darwin_target("x86_64").unwrap(), "x86_64-apple-darwin");
    assert!(darwin_target("unknown").is_err());
}

fn collect_cargo_licenses(root: &Path, output: &Path, target: &str) -> Result<(), String> {
    run_checked(
        "cargo",
        &[
            "run".into(),
            "--locked".into(),
            "--offline".into(),
            "--manifest-path".into(),
            root.join("Cargo.toml").into_os_string(),
            "-p".into(),
            "app-license-collector".into(),
            "--bin".into(),
            "collect-unified-cargo-licenses".into(),
            "--".into(),
            root.as_os_str().to_owned(),
            output.as_os_str().to_owned(),
            target.into(),
        ],
    )
}

fn run_checked(program: &str, arguments: &[OsString]) -> Result<(), String> {
    let status = Command::new(program)
        .args(arguments)
        .status()
        .map_err(|error| format!("启动 {program} 失败：{error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} 失败，退出状态：{status}"))
    }
}

fn helper_info_plist(short_version: &str, build_version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleExecutable</key><string>OSXUtilityMenuBarAgent</string>
    <key>CFBundleIdentifier</key><string>com.yumore.OSXUtility.MenuBarAgent</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>OSXUtilityMenuBarAgent</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>{short_version}</string>
    <key>CFBundleVersion</key><string>{build_version}</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSUIElement</key><true/>
</dict>
</plist>
"#
    )
}

struct StagingDirectory(PathBuf);

impl StagingDirectory {
    fn create(parent: &Path) -> Result<Self, String> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for sequence in 0..128_u32 {
            let path = parent.join(format!(
                ".osxutility-unified.{}.{timestamp}.{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("创建应用打包暂存目录失败：{error}"));
                }
            }
        }
        Err("无法分配唯一应用打包暂存目录。".to_owned())
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for StagingDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
