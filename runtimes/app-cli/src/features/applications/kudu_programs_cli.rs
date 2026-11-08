use app_core::kudu_programs::{KuduInstalledProgram, KuduProgramsProvider};
use app_platform_windows::WindowsKuduPrograms;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProgramsCliAction {
    Help,
    Version,
    List,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProgramsCliCommand {
    action: ProgramsCliAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    match command.action {
        ProgramsCliAction::Help => println!("Usage: kudu --cli programs list"),
        ProgramsCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        ProgramsCliAction::List => {
            cli_log(command.json, command.quiet, "Loading installed programs...");
            let programs = WindowsKuduPrograms
                .list_installed_programs()
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            write_programs(&programs, command.json, command.quiet);
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<ProgramsCliCommand, String> {
    let mut json = false;
    let mut quiet = false;
    let mut help = false;
    let mut version = false;
    let mut positional = Vec::with_capacity(args.len());
    for argument in args {
        match argument.as_str() {
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--help" | "-h" => help = true,
            "--version" | "-v" => version = true,
            "--verbose" | "--include-cache-resets" | "--include-maintenance" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 programs 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        ProgramsCliAction::Help
    } else if version {
        ProgramsCliAction::Version
    } else {
        match positional.as_slice() {
            ["list"] => ProgramsCliAction::List,
            _ => return Err("用法：kudu --cli programs list".to_owned()),
        }
    };
    Ok(ProgramsCliCommand {
        action,
        json,
        quiet,
    })
}

fn write_programs(programs: &[KuduInstalledProgram], json_output: bool, quiet: bool) {
    if json_output {
        let values = programs.iter().map(program_json).collect::<Vec<_>>();
        print_json(&json!({ "programs": values, "count": programs.len() }));
    } else if !quiet {
        println!("Found {} installed programs", programs.len());
        for program in programs {
            let size = if program.estimated_size > 0 {
                format_bytes(program.estimated_size)
            } else {
                String::new()
            };
            println!(
                "  {} {} — {} — {}",
                program.display_name,
                program.display_version,
                if program.publisher.is_empty() {
                    "Unknown publisher"
                } else {
                    &program.publisher
                },
                size
            );
        }
    }
}

fn program_json(program: &KuduInstalledProgram) -> Value {
    json!({
        "id": program.id,
        "displayName": program.display_name,
        "publisher": program.publisher,
        "displayVersion": program.display_version,
        "installDate": program.install_date,
        "estimatedSize": program.estimated_size,
        "installLocation": program.install_location,
        "uninstallString": program.uninstall_string,
        "quietUninstallString": program.quiet_uninstall_string,
        "displayIcon": program.display_icon,
        "registryKey": program.registry_key,
        "isSystemComponent": program.is_system_component,
        "isWindowsInstaller": program.is_windows_installer,
        "lastUsed": program.last_used,
    })
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}", UNITS[unit])
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_owned())
    );
}

fn cli_log(json_output: bool, quiet: bool, message: &str) {
    if quiet {
        return;
    }
    if json_output {
        eprintln!("{message}");
    } else {
        println!("{message}");
    }
}

fn report_error<T>(
    args: &[String],
    code: u8,
    kind: &str,
    message: &str,
) -> Result<T, (u8, String)> {
    Err(reported_error(args, code, kind, message))
}

fn reported_error(args: &[String], code: u8, kind: &str, message: &str) -> (u8, String) {
    if args.iter().any(|argument| argument == "--json") {
        println!("{}", json!({ "error": kind, "message": message }));
        (code, String::new())
    } else {
        (code, message.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program() -> KuduInstalledProgram {
        KuduInstalledProgram {
            id: "0123456789abcdef".to_owned(),
            display_name: "Example App".to_owned(),
            publisher: "Example Corp".to_owned(),
            display_version: "1.2".to_owned(),
            install_date: "20261020".to_owned(),
            estimated_size: 1_048_576,
            install_location: r"C:\Apps\Example".to_owned(),
            uninstall_string: "uninstall.exe".to_owned(),
            quiet_uninstall_string: "uninstall.exe /quiet".to_owned(),
            display_icon: r"C:\Apps\Example\app.exe,0".to_owned(),
            registry_key: r"HKLM\Software\Example".to_owned(),
            is_system_component: false,
            is_windows_installer: true,
            last_used: 1_798_732_800_000,
        }
    }

    #[test]
    fn parses_program_list_and_global_output_flags() {
        let parsed =
            parse_command(&["--json".to_owned(), "list".to_owned(), "--quiet".to_owned()]).unwrap();
        assert_eq!(parsed.action, ProgramsCliAction::List);
        assert!(parsed.json && parsed.quiet);
        assert!(parse_command(&["uninstall".to_owned(), "Example".to_owned()]).is_err());
        assert_eq!(
            parse_command(&["--help".to_owned()]).unwrap().action,
            ProgramsCliAction::Help
        );
    }

    #[test]
    fn json_program_fields_match_kudu_camel_case_contract() {
        let value = program_json(&program());
        assert_eq!(value["displayName"], "Example App");
        assert_eq!(value["estimatedSize"], 1_048_576);
        assert_eq!(value["installDate"], "20261020");
        assert_eq!(value["isWindowsInstaller"], true);
        assert_eq!(value["lastUsed"], 1_798_732_800_000i64);
    }

    #[test]
    fn byte_format_uses_binary_units() {
        assert_eq!(format_bytes(1_048_576), "1.00 MB");
        assert_eq!(format_bytes(900), "900.00 B");
    }
}
