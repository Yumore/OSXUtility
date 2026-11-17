use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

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
    if env::consts::OS != "linux" {
        return Err("macOS 应用 ISO 打包器仅支持 Linux。".to_owned());
    }
    require_ubuntu_2604()?;
    if Command::new("xorriso").arg("-version").output().is_err() {
        return Err("缺少依赖 xorriso，请运行：sudo apt install xorriso".to_owned());
    }

    let app_bundle = canonical_existing_path(&arguments.app_bundle)?;
    validate_app_bundle(&app_bundle)?;
    let output_directory = prepare_output_directory(&arguments.output_directory, &app_bundle)?;

    let bundle_name = app_bundle
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".app"))
        .filter(|name| !name.is_empty())
        .ok_or_else(|| format!("输入路径必须以 .app 结尾：{}", app_bundle.display()))?;
    let artifact_path = output_directory.join(format!("{bundle_name}-macOS.iso"));
    if path_exists_or_is_symlink(&artifact_path)? {
        return Err(format!("输出已存在，拒绝覆盖：{}", artifact_path.display()));
    }

    let volume_name = iso_volume_name(bundle_name);
    let work_directory = WorkDirectory::create(&output_directory)?;
    let staging_directory = work_directory.path().join("staging");
    fs::create_dir(&staging_directory)
        .map_err(|error| format!("创建 ISO 暂存目录失败：{error}"))?;
    let copy_status = Command::new("cp")
        .args(["-a", "--"])
        .arg(&app_bundle)
        .arg(&staging_directory)
        .status()
        .map_err(|error| format!("启动 cp 复制应用 bundle 失败：{error}"))?;
    if !copy_status.success() {
        return Err(format!("复制应用 bundle 失败，退出状态：{copy_status}"));
    }
    create_applications_link(&staging_directory)?;

    let temporary_image = work_directory.path().join(format!("{bundle_name}.iso"));
    println!("正在为 {bundle_name} 创建 hybrid ISO…");
    let status = Command::new("xorriso")
        .args([
            "-as",
            "mkisofs",
            "-iso-level",
            "3",
            "-R",
            "-J",
            "-hfsplus",
            "-V",
        ])
        .arg(&volume_name)
        .arg("-o")
        .arg(&temporary_image)
        .arg(&staging_directory)
        .status()
        .map_err(|error| format!("启动 xorriso 失败：{error}"))?;
    if !status.success() {
        return Err(format!("xorriso 创建 ISO 失败，退出状态：{status}"));
    }
    let metadata = fs::symlink_metadata(&temporary_image)
        .map_err(|error| format!("读取临时 ISO 属性失败：{error}"))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("xorriso 没有生成有效的 ISO 文件。".to_owned());
    }
    fs::hard_link(&temporary_image, &artifact_path).map_err(|error| {
        format!(
            "无法以不覆盖方式发布 ISO {}：{error}",
            artifact_path.display()
        )
    })?;
    let _ = fs::remove_file(&temporary_image);
    println!("ISO 已创建：{}", artifact_path.display());
    println!("挂载 ISO 后，将 {bundle_name}.app 复制到 Applications。");
    Ok(())
}

struct Arguments {
    app_bundle: PathBuf,
    output_directory: PathBuf,
}

fn parse_arguments(
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<Option<Arguments>, String> {
    let root = project_root();
    let mut app_bundle = root.join("build/Release/OSXUtility.app");
    let mut output_directory = root.join("dist");
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--app") => {
                app_bundle = PathBuf::from(
                    arguments
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or_else(|| "--app 后缺少路径。".to_owned())?,
                );
            }
            Some("--output-dir") => {
                output_directory = PathBuf::from(
                    arguments
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or_else(|| "--output-dir 后缺少路径。".to_owned())?,
                );
            }
            Some("-h" | "--help") => {
                print_usage();
                return Ok(None);
            }
            _ => {
                print_usage();
                return Err(format!("未知参数：{}", argument.to_string_lossy()));
            }
        }
    }
    Ok(Some(Arguments {
        app_bundle,
        output_directory,
    }))
}

fn print_usage() {
    println!(
        "用法：package-macos-iso [--app /path/to/OSXUtility.app] [--output-dir /path/to/output]"
    );
}

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("packager crate must be under runtimes/")
        .to_path_buf()
}

fn require_ubuntu_2604() -> Result<(), String> {
    let os_release = fs::read_to_string("/etc/os-release")
        .map_err(|error| format!("无法读取 /etc/os-release：{error}"))?;
    let values = os_release
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .or_else(|| {
                    value
                        .strip_prefix('\'')
                        .and_then(|value| value.strip_suffix('\''))
                })
                .unwrap_or(value);
            Some((key, value))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    if values.get("ID") != Some(&"ubuntu") || values.get("VERSION_ID") != Some(&"26.04") {
        return Err("该打包流程要求 Ubuntu 26.04。".to_owned());
    }
    Ok(())
}

fn canonical_existing_path(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|error| format!("无法解析输入路径 {}：{error}", path.display()))
}

fn prepare_output_directory(path: &Path, app_bundle: &Path) -> Result<PathBuf, String> {
    let resolved = resolve_path_for_creation(path)?;
    if resolved.starts_with(app_bundle) {
        return Err("输出目录必须位于源 .app bundle 之外。".to_owned());
    }
    fs::create_dir_all(&resolved)
        .map_err(|error| format!("创建输出目录 {} 失败：{error}", resolved.display()))?;
    let canonical = resolved
        .canonicalize()
        .map_err(|error| format!("无法解析输出目录 {}：{error}", resolved.display()))?;
    if canonical.starts_with(app_bundle) {
        return Err("输出目录必须位于源 .app bundle 之外。".to_owned());
    }
    Ok(canonical)
}

fn resolve_path_for_creation(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .map_err(|error| format!("读取当前目录失败：{error}"))?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                let _ = normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    if !normalized.is_absolute() {
        return Err(format!("输出目录必须是绝对路径：{}", path.display()));
    }

    let mut ancestor = normalized.clone();
    let mut remaining = Vec::new();
    loop {
        match fs::symlink_metadata(&ancestor) {
            Ok(_) => {
                if !remaining.is_empty() && !fs::metadata(&ancestor).is_ok_and(|item| item.is_dir())
                {
                    return Err(format!(
                        "输出目录的现有父路径不是目录：{}",
                        ancestor.display()
                    ));
                }
                let mut resolved = ancestor
                    .canonicalize()
                    .map_err(|error| format!("无法解析输出父路径：{error}"))?;
                for component in remaining.iter().rev() {
                    resolved.push(component);
                }
                if remaining.is_empty() && !fs::metadata(&ancestor).is_ok_and(|item| item.is_dir())
                {
                    return Err(format!("输出路径不是目录：{}", resolved.display()));
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let name = ancestor
                    .file_name()
                    .ok_or_else(|| format!("无法解析输出路径：{}", path.display()))?;
                remaining.push(name.to_os_string());
                if !ancestor.pop() {
                    return Err(format!("无法解析输出路径：{}", path.display()));
                }
            }
            Err(error) => {
                return Err(format!("检查输出路径 {} 失败：{error}", ancestor.display()));
            }
        }
    }
}

fn path_exists_or_is_symlink(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("检查输出路径 {} 失败：{error}", path.display())),
    }
}

fn validate_app_bundle(path: &Path) -> Result<(), String> {
    let bundle_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "应用 bundle 路径无效。".to_owned())?;
    if !bundle_name.ends_with(".app") {
        return Err(format!("需要一个 .app bundle：{}", path.display()));
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("读取 .app bundle 失败：{error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!("输入不是普通 .app 目录：{}", path.display()));
    }
    let contents = path.join("Contents");
    let info = contents.join("Info.plist");
    let executable_directory = contents.join("MacOS");
    if !fs::metadata(&info).is_ok_and(|metadata| metadata.is_file())
        || !fs::symlink_metadata(&executable_directory)
            .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
    {
        return Err(".app bundle 必须包含 Contents/Info.plist 和 Contents/MacOS。".to_owned());
    }
    let executable_found = fs::read_dir(&executable_directory)
        .map_err(|error| format!("读取 .app 可执行文件目录失败：{error}"))?
        .filter_map(Result::ok)
        .any(|entry| is_executable_regular_file(&entry.path()));
    if !executable_found {
        return Err("Contents/MacOS 中没有可执行文件。".to_owned());
    }
    Ok(())
}

#[cfg(unix)]
fn is_executable_regular_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable_regular_file(_path: &Path) -> bool {
    false
}

#[cfg(unix)]
fn create_applications_link(staging_directory: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink("/Applications", staging_directory.join("Applications"))
        .map_err(|error| format!("创建 Applications 安装链接失败：{error}"))
}

#[cfg(not(unix))]
fn create_applications_link(_staging_directory: &Path) -> Result<(), String> {
    Err("当前系统不支持创建 ISO 中的 Applications 符号链接。".to_owned())
}

fn iso_volume_name(bundle_name: &str) -> String {
    let name = bundle_name
        .chars()
        .filter_map(|character| {
            if character.is_ascii_alphanumeric() {
                Some(character.to_ascii_uppercase())
            } else if character == '_' {
                Some('_')
            } else {
                None
            }
        })
        .take(32)
        .collect::<String>();
    if name.is_empty() {
        "OSXUTILITY".to_owned()
    } else {
        name
    }
}

struct WorkDirectory(PathBuf);

impl WorkDirectory {
    fn create(parent: &Path) -> Result<Self, String> {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        for sequence in 0..128_u32 {
            let path = parent.join(format!(
                ".package-{}-{timestamp}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("创建唯一打包暂存目录失败：{error}"));
                }
            }
        }
        Err("无法分配唯一打包暂存目录。".to_owned())
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for WorkDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
