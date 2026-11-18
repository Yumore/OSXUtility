use fs2::FileExt;
use std::collections::HashSet;
use std::env;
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
}

impl Action {
    fn parse(value: &str) -> Option<Self> {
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
        }
    }
}

struct Paths {
    root: PathBuf,
    rustup: PathBuf,
    cargo_config: PathBuf,
    mingw_gcc: PathBuf,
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
    let action = parse_action()?;
    let paths = resolve_paths()?;
    validate_prerequisites(&paths)?;
    let _lock = acquire_action_lock(&paths.root)?;
    reject_concurrent_cargo()?;

    if matches!(action, Action::Validate) {
        for step in [Action::Format, Action::Lint, Action::Test, Action::Build] {
            let code = invoke_action(step, &paths)?;
            if code != 0 {
                return Ok(code);
            }
        }
        return Ok(0);
    }

    invoke_action(action, &paths)
}

fn parse_action() -> Result<Action, String> {
    let mut arguments = env::args().skip(1);
    let Some(value) = arguments.next() else {
        return Ok(Action::Validate);
    };
    if arguments.next().is_some() {
        return Err(
            "Usage: build-orchestrator [Validate|Format|Lint|Test|Build|Release|ReleaseTool]"
                .to_owned(),
        );
    }
    Action::parse(&value).ok_or_else(|| {
        format!(
            "Unknown action '{value}'. Expected Validate, Format, Lint, Test, Build, Release, or ReleaseTool."
        )
    })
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

    Ok(Paths {
        cargo_config: root.join("configs/.cargo/config.toml"),
        mingw_gcc: root.join("runtimes/toolchains/mingw/mingw64/bin/gcc.exe"),
        rustup: cargo_home.join("bin").join(rustup_name),
        root,
    })
}

fn validate_prerequisites(paths: &Paths) -> Result<(), String> {
    for (path, message) in [
        (&paths.rustup, "项目本地 rustup 不存在"),
        (&paths.cargo_config, "项目 Cargo 配置不存在"),
        (&paths.mingw_gcc, "项目本地 MinGW-w64 gcc 不存在"),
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

fn invoke_action(action: Action, paths: &Paths) -> Result<i32, String> {
    let cargo_arguments = match action {
        Action::Validate => unreachable!("Validate is expanded before invoking Cargo"),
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
