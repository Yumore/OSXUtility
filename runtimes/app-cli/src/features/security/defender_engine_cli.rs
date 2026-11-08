use app_integration::inspect_defender_engine;

const USAGE: &str = "用法：antidefender-cli defender engine-check";

pub fn handle(args: &[String]) -> Option<Result<(), (u8, String)>> {
    let command = args.first()?;
    command
        .eq_ignore_ascii_case("defender")
        .then(|| run(&args[1..]))
}

fn run(args: &[String]) -> Result<(), (u8, String)> {
    match args {
        [action] if action.eq_ignore_ascii_case("engine-check") => {}
        [action] if action == "--help" || action == "-h" => {
            println!("{USAGE}");
            return Ok(());
        }
        _ => return Err((2, USAGE.to_owned())),
    }

    match inspect_defender_engine().map_err(|error| (1, error.to_string()))? {
        Some(info) => {
            println!("[OK]   MpCmdRun.exe found");
            println!("       Path    : {}", info.executable.display());
            println!(
                "       Version : {}",
                info.file_version.as_deref().unwrap_or("unknown")
            );
            Ok(())
        }
        None => {
            println!("[WARN] MpCmdRun.exe not found on this device");
            println!("       Microsoft Defender may be missing, disabled, or replaced by third-party AV.");
            println!("       This command does NOT download MpCmdRun.exe: there is no official standalone");
            println!(
                "       download, and a standalone copy cannot run without the Defender platform."
            );
            println!("       Run this tool on a system with Microsoft Defender enabled.");
            Err((1, String::new()))
        }
    }
}
