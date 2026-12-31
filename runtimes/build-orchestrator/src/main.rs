use fs2::FileExt;
use std::collections::HashSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const TOOLCHAIN: &str = "stable-x86_64-pc-windows-gnu";

#[derive(Clone, Copy, Debug)]
enum Action {
    Validate,
    Format,
    Lint,
    Test,
    Build,
    Release,
    ReleaseTool,
    BuildMain,
    FinalizeRelease,
}

impl Action {
    fn parse(value: &OsStr) -> Option<Self> {
        let value = value.to_str()?;
        if value.eq_ignore_ascii_case("Validate") {
            Some(Self::Validate)
        } else if value.eq_ignore_ascii_case("Format") {
            Some(Self::Format)
        } else if value.eq_ignore_ascii_case("Lint") {
            Some(Self::Lint)
        } else if value.eq_ignore_ascii_case("Test") {
            Some(Self::Test)
        } else if value.eq_ignore_ascii_case("Build") {
            Some(Self::Build)
        } else if value.eq_ignore_ascii_case("Release") {
            Some(Self::Release)
        } else if value.eq_ignore_ascii_case("ReleaseTool") {
            Some(Self::ReleaseTool)
        } else if value.eq_ignore_ascii_case("BuildMain") {
            Some(Self::BuildMain)
        } else if value.eq_ignore_ascii_case("FinalizeRelease") {
            Some(Self::FinalizeRelease)
        } else {
            None
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Validate => "Validate",
            Self::Format => "Format",
            Self::Lint => "Lint",
            Self::Test => "Test",
            Self::Build => "Build",
            Self::Release => "Release",
            Self::ReleaseTool => "ReleaseTool",
            Self::BuildMain => "BuildMain",
            Self::FinalizeRelease => "FinalizeRelease",
        }
    }
}

struct Paths {
    root: PathBuf,
    rustup: PathBuf,
    cargo_config: PathBuf,
    mingw_gcc: PathBuf,
    windres: PathBuf,
}

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    };
    if code != 0 {
        std::process::exit(code);
    }
}

fn run() -> Result<i32, String> {
    let (action, arguments) = parse_action()?;
    let paths = resolve_paths()?;
    validate_prerequisites(&paths)?;
    let _lock = acquire_action_lock(&paths.root)?;
    reject_concurrent_cargo()?;

    if !matches!(action, Action::BuildMain | Action::FinalizeRelease) && !arguments.is_empty() {
        return Err(format!(
            "{} does not accept additional arguments.",
            action.label()
        ));
    }

    if matches!(action, Action::Validate) {
        for step in [Action::Format, Action::Lint, Action::Test, Action::Build] {
            let code = invoke_action(step, &paths)?;
            if code != 0 {
                return Ok(code);
            }
        }
        return Ok(0);
    }

    if matches!(action, Action::BuildMain | Action::FinalizeRelease) {
        return invoke_release_workflow(action, &arguments, &paths);
    }

    invoke_action(action, &paths)
}

fn parse_action() -> Result<(Action, Vec<OsString>), String> {
    let mut arguments = env::args_os().skip(1);
    let Some(value) = arguments.next() else {
        return Ok((Action::Validate, Vec::new()));
    };
    let action = Action::parse(&value).ok_or_else(|| {
        format!(
            "Unknown action '{}'. Expected Validate, Format, Lint, Test, Build, Release, ReleaseTool, BuildMain, or FinalizeRelease.",
            value.to_string_lossy()
        )
    })?;
    Ok((action, arguments.collect()))
}

fn resolve_paths() -> Result<Paths, String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| {
            "Unable to resolve the repository root from the build orchestrator.".to_owned()
        })?
        .to_path_buf();
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "项目 CARGO_HOME 未设置。".to_owned())?;
    let rustup_name = if cfg!(windows) {
        "rustup.exe"
    } else {
        "rustup"
    };

    let bin = mingw_directory(&root, env::var_os("OSXUTILITY_MINGW_BIN"))?;
    Ok(Paths {
        cargo_config: root.join("configs/.cargo/config.toml"),
        mingw_gcc: bin.join("gcc.exe"),
        windres: bin.join("windres.exe"),
        rustup: cargo_home.join("bin").join(rustup_name),
        root,
    })
}

fn mingw_directory(root: &Path, configured: Option<OsString>) -> Result<PathBuf, String> {
    let path = configured
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("runtimes/toolchains/mingw/mingw64/bin"));
    if !path.is_absolute() {
        return Err("OSXUTILITY_MINGW_BIN must be an absolute path".into());
    }
    Ok(path)
}

#[test]
fn resolves_mingw_bin_without_searching_untrusted_relative_paths() {
    let root = env::temp_dir();
    assert_eq!(
        mingw_directory(&root, None).unwrap(),
        root.join("runtimes/toolchains/mingw/mingw64/bin")
    );
    assert_eq!(
        mingw_directory(&root, Some(root.clone().into_os_string())).unwrap(),
        root
    );
    assert!(mingw_directory(&root, Some("relative".into())).is_err());
}

fn validate_prerequisites(paths: &Paths) -> Result<(), String> {
    for (path, message) in [
        (&paths.rustup, "项目本地 rustup 不存在"),
        (&paths.cargo_config, "项目 Cargo 配置不存在"),
        (&paths.mingw_gcc, "MinGW-w64 gcc 不存在"),
        (&paths.windres, "MinGW-w64 windres 不存在"),
    ] {
        if !path.is_file() {
            return Err(format!("{message}：{}", path.display()));
        }
    }
    Ok(())
}

fn acquire_action_lock(root: &Path) -> Result<File, String> {
    let target_directory = root.join("outputs/cargo-target");
    fs::create_dir_all(&target_directory).map_err(|error| {
        format!(
            "无法创建 Cargo 输出目录 {}：{error}",
            target_directory.display()
        )
    })?;
    let lock_path = target_directory.join(".build-orchestrator.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|error| format!("无法打开构建互斥锁 {}：{error}", lock_path.display()))?;
    file.try_lock_exclusive().map_err(|error| {
        if error.kind() == io::ErrorKind::WouldBlock {
            "另一个 Rust 构建动作正在运行，请等待其结束后再运行。".to_owned()
        } else {
            format!("无法获取构建互斥锁 {}：{error}", lock_path.display())
        }
    })?;
    Ok(file)
}

fn reject_concurrent_cargo() -> Result<(), String> {
    let mut system = System::new().map_err(|error| format!("无法读取系统进程列表：{error}"))?;
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());

    let current_pid = Pid::from(std::process::id() as usize);
    let ancestors = process_ancestors(&system, current_pid);
    let conflicts = system
        .processes()
        .iter()
        .filter(|(pid, _)| !ancestors.contains(pid))
        .filter_map(|(pid, process)| {
            let name = process.name().to_string_lossy();
            let normalized = name.to_ascii_lowercase();
            matches!(
                normalized.as_str(),
                "cargo" | "cargo.exe" | "rustc" | "rustc.exe"
            )
            .then(|| format!("{} (PID: {pid})", name))
        })
        .collect::<Vec<_>>();

    if conflicts.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "检测到正在运行的 Cargo/Rust 编译进程（{}）。请等待其结束后再运行。",
            conflicts.join(", ")
        ))
    }
}

fn process_ancestors(system: &System, current_pid: Pid) -> HashSet<Pid> {
    let mut ancestors = HashSet::new();
    let mut current = Some(current_pid);
    while let Some(pid) = current {
        if !ancestors.insert(pid) {
            break;
        }
        current = system.process(pid).and_then(|process| process.parent());
    }
    ancestors
}

fn invoke_release_workflow(
    action: Action,
    arguments: &[OsString],
    paths: &Paths,
) -> Result<i32, String> {
    let release_arguments = match action {
        Action::BuildMain => {
            let current_directory =
                env::current_dir().map_err(|error| format!("无法读取当前目录：{error}"))?;
            parse_build_main_arguments(arguments, &paths.root, &current_directory)?
        }
        Action::FinalizeRelease => parse_finalize_arguments(arguments)?,
        _ => unreachable!("only release workflow actions are routed here"),
    };

    // Resolve GUI and CLI features in the same build as the release tool. Validation-only
    // still needs just the tool and must not replace the binaries under inspection.
    let build_action = if matches!(action, Action::FinalizeRelease)
        && release_arguments
            .first()
            .is_some_and(|arg| arg == "release")
    {
        Action::Release
    } else {
        Action::ReleaseTool
    };
    let build_code = invoke_action(build_action, paths)?;
    if build_code != 0 {
        return Ok(build_code);
    }

    let release_tool = paths
        .root
        .join("outputs/cargo-target/x86_64-pc-windows-gnu/release/antidefender-release.exe");
    if !release_tool.is_file() {
        return Err(format!(
            "Rust release tool is missing after a successful build: {}",
            release_tool.display()
        ));
    }

    println!(
        "Running {}: antidefender-release {}",
        action.label(),
        release_arguments
            .iter()
            .map(|argument| argument.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    );
    let status = Command::new(&release_tool)
        .current_dir(&paths.root)
        .env("ANTI_DEFENDER_PROJECT_ROOT", &paths.root)
        .args(&release_arguments)
        .status()
        .map_err(|error| format!("无法启动 Rust release 工具：{error}"))?;
    if status.success() {
        Ok(0)
    } else {
        let code = status.code().unwrap_or(1);
        Err(format!(
            "antidefender-release {} 失败，退出码 {code}。",
            release_arguments
                .iter()
                .map(|argument| argument.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        ))
    }
}

fn parse_build_main_arguments(
    arguments: &[OsString],
    root: &Path,
    current_directory: &Path,
) -> Result<Vec<OsString>, String> {
    let mut main_only = false;
    let mut launcher_output = None;
    let mut index = 0;
    while index < arguments.len() {
        if arguments[index] == OsStr::new("--main-only") {
            main_only = true;
            index += 1;
        } else if arguments[index] == OsStr::new("--launcher-output") {
            let path = arguments.get(index + 1).filter(|path| !path.is_empty()).ok_or_else(|| {
                "Usage: build-orchestrator BuildMain [--main-only] [--launcher-output <outputs 内路径>]".to_owned()
            })?;
            let path = normalize_absolute_path(Path::new(path), current_directory)?;
            validate_launcher_output_root(root, &path)?;
            if launcher_output.replace(path.into_os_string()).is_some() {
                return Err("LauncherOutputPath can only be provided once.".to_owned());
            }
            index += 2;
        } else {
            return Err(format!(
                "Unknown BuildMain argument: {}",
                arguments[index].to_string_lossy()
            ));
        }
    }
    if main_only && launcher_output.is_some() {
        return Err(
            "LauncherOutputPath cannot be combined with MainOnly; the main program is built to the project root."
                .to_owned(),
        );
    }

    let mut release_arguments = vec![OsString::from("build-main")];
    if let Some(path) = launcher_output {
        release_arguments.push(OsString::from("--launcher-output"));
        release_arguments.push(path);
    }
    Ok(release_arguments)
}

fn normalize_absolute_path(path: &Path, current_directory: &Path) -> Result<PathBuf, String> {
    let combined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        current_directory.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in combined.components() {
        match component {
            std::path::Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            std::path::Component::RootDir => normalized.push(component.as_os_str()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !normalized.pop() {
                    return Err("LauncherOutputPath 不能解析到文件系统根目录之外。".to_owned());
                }
            }
            std::path::Component::Normal(value) => normalized.push(value),
        }
    }
    if !normalized.is_absolute() {
        return Err("LauncherOutputPath 必须可以解析为绝对路径。".to_owned());
    }
    Ok(normalized)
}

fn validate_launcher_output_root(root: &Path, requested: &Path) -> Result<(), String> {
    let output_key = normalized_windows_path(&root.join("outputs"));
    let requested_key = normalized_windows_path(requested);
    let output_prefix = format!("{}\\", output_key.trim_end_matches('\\'));
    if requested_key == output_key || !requested_key.starts_with(&output_prefix) {
        return Err("LauncherOutputPath must be inside the project outputs directory.".to_owned());
    }
    if requested.file_name().is_none() {
        return Err("LauncherOutputPath must identify a file inside outputs.".to_owned());
    }
    Ok(())
}

fn normalized_windows_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn parse_finalize_arguments(arguments: &[OsString]) -> Result<Vec<OsString>, String> {
    let mut skip_asset_preparation = false;
    let mut validate_only = false;
    for argument in arguments {
        if argument == OsStr::new("--skip-asset-preparation") {
            skip_asset_preparation = true;
        } else if argument == OsStr::new("--validate-only") {
            validate_only = true;
        } else {
            return Err(format!(
                "Unknown FinalizeRelease argument: {}",
                argument.to_string_lossy()
            ));
        }
    }
    if validate_only && !skip_asset_preparation {
        return Err(
            "ValidateOnly requires SkipAssetPreparation so validation cannot refresh local assets."
                .to_owned(),
        );
    }
    if skip_asset_preparation && !validate_only {
        return Err("SkipAssetPreparation is restricted to validation-only runs.".to_owned());
    }

    Ok(vec![OsString::from(if validate_only {
        "validate"
    } else {
        "release"
    })])
}

fn invoke_action(action: Action, paths: &Paths) -> Result<i32, String> {
    let cargo_arguments = match action {
        Action::Validate | Action::BuildMain | Action::FinalizeRelease => {
            unreachable!("workflow action is expanded before invoking Cargo")
        }
        Action::Format => vec!["fmt", "--all", "--", "--check"],
        Action::Lint => vec![
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        Action::Test => vec!["test", "--workspace", "--locked", "--", "--test-threads=4"],
        Action::Build => vec!["build", "--workspace", "--locked", "--jobs", "4"],
        Action::Release => vec![
            "build",
            "-p",
            "app-unified",
            "-p",
            "app-cli",
            "--bins",
            "--locked",
            "--jobs",
            "4",
            "--release",
        ],
        Action::ReleaseTool => vec![
            "build",
            "-p",
            "app-cli",
            "--bin",
            "antidefender-release",
            "--locked",
            "--jobs",
            "4",
            "--release",
        ],
    };

    println!(
        "Running {}: cargo {}",
        action.label(),
        cargo_arguments.join(" ")
    );
    let status = Command::new(&paths.rustup)
        .current_dir(&paths.root)
        .arg("run")
        .arg(TOOLCHAIN)
        .arg("cargo")
        .arg("--config")
        .arg(&paths.cargo_config)
        .env(
            "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER",
            &paths.mingw_gcc,
        )
        .env("WINDRES", &paths.windres)
        .args(&cargo_arguments)
        .status()
        .map_err(|error| format!("无法启动项目本地 rustup：{error}"))?;

    if status.success() {
        Ok(0)
    } else {
        let code = status.code().unwrap_or(1);
        eprintln!("cargo {} 失败，退出码 {code}。", cargo_arguments.join(" "));
        Ok(code)
    }
}
