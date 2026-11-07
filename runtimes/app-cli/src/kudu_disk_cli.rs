use app_core::cancellation::CancellationToken;
use app_core::kudu_disk_analyzer::{
    KuduDiskAnalyzerProvider, KuduDiskDrive, KuduDiskFileType, KuduDiskNode,
};
use app_platform_windows::WindowsKuduDiskAnalyzer;
use serde_json::{json, Value};

#[derive(Clone, Debug, Eq, PartialEq)]
enum DiskCliAction {
    Help,
    Version,
    Drives,
    Analyze(String),
    FileTypes(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DiskCliCommand {
    action: DiskCliAction,
    json: bool,
    quiet: bool,
}

pub(super) fn run(args: &[String]) -> Result<(), (u8, String)> {
    let command = match parse_command(args) {
        Ok(command) => command,
        Err(message) => return report_error(args, 2, "invalid_usage", &message),
    };
    let provider = WindowsKuduDiskAnalyzer;
    match &command.action {
        DiskCliAction::Help => {
            println!("Usage: kudu --cli disk <drives|analyze|file-types> [drive-letter]")
        }
        DiskCliAction::Version => println!("Kudu v{}", crate::KUDU_CLI_VERSION),
        DiskCliAction::Drives => {
            // The upstream drive listing treats enumeration failure as an empty list.
            let drives = provider.drives().unwrap_or_default();
            write_drives(&drives, command.json, command.quiet);
        }
        DiskCliAction::Analyze(drive) => {
            cli_log(
                command.json,
                command.quiet,
                &format!("Analyzing drive {drive}:..."),
            );
            let tree = provider
                .analyze(drive, &CancellationToken::default(), &|_| {})
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            write_tree(&tree, command.json, command.quiet);
        }
        DiskCliAction::FileTypes(drive) => {
            cli_log(
                command.json,
                command.quiet,
                &format!("Analyzing file types on {drive}:..."),
            );
            let types = provider
                .file_types(drive, &CancellationToken::default(), &|_| {})
                .map_err(|message| reported_error(args, 1, "operation_failed", &message))?;
            write_file_types(&types, command.json, command.quiet);
        }
    }
    Ok(())
}

fn parse_command(args: &[String]) -> Result<DiskCliCommand, String> {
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
            "--verbose" | "--all" | "--include-cache-resets" | "--include-maintenance" => {}
            value if value.starts_with('-') => {
                return Err(format!("不支持的 disk 参数：{argument}"));
            }
            _ => positional.push(argument.as_str()),
        }
    }
    let action = if help {
        DiskCliAction::Help
    } else if version {
        DiskCliAction::Version
    } else {
        match positional.as_slice() {
            ["drives"] => DiskCliAction::Drives,
            ["analyze", drive] => DiskCliAction::Analyze(normalize_drive(drive)),
            ["file-types", drive] => DiskCliAction::FileTypes(normalize_drive(drive)),
            ["analyze"] => return Err("用法：kudu --cli disk analyze <drive-letter>".to_owned()),
            ["file-types"] => {
                return Err("用法：kudu --cli disk file-types <drive-letter>".to_owned());
            }
            _ => {
                return Err(
                    "用法：kudu --cli disk <drives|analyze|file-types> [drive-letter]".to_owned(),
                );
            }
        }
    };
    Ok(DiskCliCommand {
        action,
        json,
        quiet,
    })
}

fn normalize_drive(value: &str) -> String {
    value.replace(':', "")
}

fn write_drives(drives: &[KuduDiskDrive], json_output: bool, quiet: bool) {
    if json_output {
        let values = drives.iter().map(drive_json).collect::<Vec<_>>();
        print_json(&json!(values));
    } else if !quiet {
        for drive in drives {
            let total = drive.total_bytes;
            let percent = if total == 0 {
                "NaN".to_owned()
            } else {
                format!("{:.1}", drive.used_bytes as f64 / total as f64 * 100.0)
            };
            println!(
                "  {}: {} — {} / {} ({}% used)",
                drive.root,
                if drive.label.is_empty() {
                    "Local Disk"
                } else {
                    &drive.label
                },
                format_bytes(drive.used_bytes),
                format_bytes(total),
                percent
            );
        }
    }
}

fn drive_json(drive: &KuduDiskDrive) -> Value {
    json!({
        "letter": drive.root,
        "label": drive.label,
        "isSystem": drive.is_system,
        "totalSize": drive.total_bytes,
        "freeSpace": drive.free_bytes,
        "usedSpace": drive.used_bytes,
    })
}

fn write_tree(tree: &KuduDiskNode, json_output: bool, quiet: bool) {
    if json_output {
        print_json(&disk_node_json(tree));
    } else if !quiet {
        print_tree_node(tree, 0);
    }
}

fn print_tree_node(node: &KuduDiskNode, depth: usize) {
    if depth > 2 {
        return;
    }
    println!(
        "{}{} — {}",
        "  ".repeat(depth + 1),
        node.name,
        format_bytes(node.size_bytes)
    );
    if depth < 2 {
        for child in node.children.iter().take(10) {
            print_tree_node(child, depth + 1);
        }
    }
}

fn disk_node_json(node: &KuduDiskNode) -> Value {
    json!({
        "name": node.name,
        "path": node.path,
        "size": node.size_bytes,
        "children": node.children.iter().map(disk_node_json).collect::<Vec<_>>(),
    })
}

fn write_file_types(types: &[KuduDiskFileType], json_output: bool, quiet: bool) {
    if json_output {
        let values = types.iter().map(file_type_json).collect::<Vec<_>>();
        print_json(&json!(values));
    } else if !quiet {
        for item in types {
            println!(
                "  {}: {} files, {}",
                item.extension,
                item.file_count,
                format_bytes(item.total_bytes)
            );
        }
    }
}

fn file_type_json(item: &KuduDiskFileType) -> Value {
    json!({
        "extension": item.extension,
        "totalSize": item.total_bytes,
        "fileCount": item.file_count,
    })
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_owned();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}", UNITS[unit])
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

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".to_owned())
    );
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

    #[test]
    fn parses_disk_read_commands_and_normalizes_drive_colons() {
        assert_eq!(
            parse_command(&["analyze".to_owned(), "c:".to_owned(), "--json".to_owned()]).unwrap(),
            DiskCliCommand {
                action: DiskCliAction::Analyze("c".to_owned()),
                json: true,
                quiet: false,
            }
        );
        assert_eq!(
            parse_command(&["file-types".to_owned(), "D".to_owned()])
                .unwrap()
                .action,
            DiskCliAction::FileTypes("D".to_owned())
        );
        assert_eq!(
            parse_command(&["drives".to_owned()]).unwrap().action,
            DiskCliAction::Drives
        );
        assert_eq!(
            parse_command(&["drives".to_owned(), "--all".to_owned()])
                .unwrap()
                .action,
            DiskCliAction::Drives
        );
        assert!(parse_command(&["analyze".to_owned()]).is_err());
        assert!(
            parse_command(&["analyze".to_owned(), "C".to_owned(), "extra".to_owned()]).is_err()
        );
    }

    #[test]
    fn maps_drive_and_file_type_fields_to_the_legacy_json_contract() {
        let drive = KuduDiskDrive {
            root: "C".to_owned(),
            label: "System".to_owned(),
            is_system: true,
            total_bytes: 100,
            free_bytes: 40,
            used_bytes: 60,
        };
        let value = drive_json(&drive);
        assert_eq!(value["letter"], "C");
        assert_eq!(value["isSystem"], true);
        assert_eq!(value["totalSize"], 100);
        let file_type = file_type_json(&KuduDiskFileType {
            extension: ".log".to_owned(),
            total_bytes: 200,
            file_count: 2,
        });
        assert_eq!(file_type["totalSize"], 200);
        assert_eq!(file_type["fileCount"], 2);
    }

    #[test]
    fn maps_disk_tree_with_size_and_recursive_children() {
        let tree = KuduDiskNode {
            name: "C:".to_owned(),
            path: "C:\\".to_owned(),
            is_directory: true,
            size_bytes: 1024,
            children: vec![KuduDiskNode {
                name: "Users".to_owned(),
                path: "C:\\Users".to_owned(),
                is_directory: true,
                size_bytes: 512,
                children: Vec::new(),
            }],
        };
        let value = disk_node_json(&tree);
        assert_eq!(value["size"], 1024);
        assert_eq!(value["children"][0]["name"], "Users");
        assert_eq!(value["children"][0]["size"], 512);
    }

    #[test]
    fn byte_format_matches_kudu_cli_precision() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1_048_576), "1.00 MB");
    }
}
