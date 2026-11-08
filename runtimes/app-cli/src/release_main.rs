#[path = "features/release/release_orchestration.rs"]
mod release_orchestration;

use std::process::ExitCode;

fn main() -> ExitCode {
    match release_orchestration::run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("构建失败：{error}");
            ExitCode::from(1)
        }
    }
}
