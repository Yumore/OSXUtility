use app_core::cancellation::CancellationToken;
use app_core::kudu_disk_analyzer::{
    KuduDiskAnalyzerProvider, KuduDiskDrive, KuduDiskFileType, KuduDiskNode, KuduDiskProgress,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TREE_DEPTH: usize = 3;
const FILE_TYPE_DEPTH: usize = 4;
const MAX_RECURSION_DEPTH: usize = 128;
const MAX_ENTRIES: usize = 500_000;
const MAX_DURATION: Duration = Duration::from_secs(120);

struct ScanContext<'a> {
    cancellation: &'a CancellationToken,
    progress: &'a dyn Fn(KuduDiskProgress),
    phase: &'static str,
    started: Instant,
    last_report: Instant,
    visited: usize,
    total_bytes: u64,
}

impl ScanContext<'_> {
    fn checkpoint(&mut self, path: &Path) -> Result<(), String> {
        if self.cancellation.is_cancelled() {
            return Err("磁盘分析已取消。".to_owned());
        }
        if self.visited >= MAX_ENTRIES || self.started.elapsed() >= MAX_DURATION {
            return Err("磁盘分析达到 500,000 个目录项或 120 秒安全上限。".to_owned());
        }
        if self.last_report.elapsed() >= Duration::from_millis(500) {
            self.last_report = Instant::now();
            (self.progress)(KuduDiskProgress {
                phase: self.phase.to_owned(),
                current_path: path.to_string_lossy().into_owned(),
                items_found: self.visited,
                size_bytes: self.total_bytes,
            });
        }
        Ok(())
    }

    fn visit(&mut self, path: &Path) -> Result<(), String> {
        self.visited = self.visited.saturating_add(1);
        self.checkpoint(path)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduDiskAnalyzer;

impl KuduDiskAnalyzerProvider for WindowsKuduDiskAnalyzer {
    fn drives(&self) -> Result<Vec<KuduDiskDrive>, String> {
        windows_drives()
    }

    fn analyze(
        &self,
        drive: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduDiskProgress),
    ) -> Result<KuduDiskNode, String> {
        let root = resolve_drive(drive)?;
        let mut context = ScanContext {
            cancellation,
            progress,
            phase: "disk",
            started: Instant::now(),
            last_report: Instant::now(),
            visited: 0,
            total_bytes: 0,
        };
        let result = analyze_directory(&root, 0, &mut context)?;
        (progress)(KuduDiskProgress {
            phase: "disk".to_owned(),
            current_path: root.to_string_lossy().into_owned(),
            items_found: context.visited,
            size_bytes: result.size_bytes,
        });
        Ok(result)
    }

    fn file_types(
        &self,
        drive: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduDiskProgress),
    ) -> Result<Vec<KuduDiskFileType>, String> {
        let root = resolve_drive(drive)?;
        let mut context = ScanContext {
            cancellation,
            progress,
            phase: "disk-file-types",
            started: Instant::now(),
            last_report: Instant::now(),
            visited: 0,
            total_bytes: 0,
        };
        let mut types = HashMap::<String, (u64, u64)>::new();
        collect_file_types(&root, 0, &mut types, &mut context)?;
        let mut result = types
            .into_iter()
            .map(|(extension, (total_bytes, file_count))| KuduDiskFileType {
                extension,
                total_bytes,
                file_count,
            })
            .collect::<Vec<_>>();
        result.sort_by_key(|item| std::cmp::Reverse(item.total_bytes));
        (progress)(KuduDiskProgress {
            phase: "disk-file-types".to_owned(),
            current_path: root.to_string_lossy().into_owned(),
            items_found: context.visited,
            size_bytes: context.total_bytes,
        });
        Ok(result)
    }
}

fn windows_drives() -> Result<Vec<KuduDiskDrive>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(format!(
            "无法读取逻辑磁盘：{}",
            std::io::Error::last_os_error()
        ));
    }
    let system_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_owned())
        .trim_end_matches([':', '\\'])
        .to_ascii_uppercase();
    let mut drives = Vec::new();
    for index in 0..26 {
        if mask & (1 << index) == 0 {
            continue;
        }
        let letter = char::from(b'A' + index as u8);
        let root = format!("{letter}:\\");
        let root_wide = root.encode_utf16().chain([0]).collect::<Vec<_>>();
        if unsafe { GetDriveTypeW(PCWSTR::from_raw(root_wide.as_ptr())) } != DRIVE_FIXED {
            continue;
        }
        let mut available = 0u64;
        let mut total = 0u64;
        let mut free = 0u64;
        if !(unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR::from_raw(root_wide.as_ptr()),
                Some(&mut available),
                Some(&mut total),
                Some(&mut free),
            )
        })
        .as_bool()
        {
            continue;
        }
        let mut label = [0u16; 261];
        let label_ok = unsafe {
            GetVolumeInformationW(
                PCWSTR::from_raw(root_wide.as_ptr()),
                Some(&mut label),
                None,
                None,
                None,
                None,
            )
        }
        .as_bool();
        let label = if label_ok {
            let end = label
                .iter()
                .position(|value| *value == 0)
                .unwrap_or(label.len());
            String::from_utf16_lossy(&label[..end])
        } else {
            String::new()
        };
        let label = if label.is_empty() {
            letter.to_string()
        } else {
            label
        };
        drives.push(KuduDiskDrive {
            root: letter.to_string(),
            label,
            is_system: letter.to_string() == system_drive,
            total_bytes: total,
            free_bytes: free,
            used_bytes: total.saturating_sub(free),
        });
    }
    Ok(drives)
}

fn resolve_drive(drive: &str) -> Result<PathBuf, String> {
    if drive.len() != 1 || !drive.as_bytes()[0].is_ascii_alphabetic() {
        return Err("请选择一个有效的 Windows 磁盘盘符。".to_owned());
    }
    let root = PathBuf::from(format!("{}:\\", drive.to_ascii_uppercase()));
    if !root.is_dir() {
        return Err(format!("磁盘不可访问：{}", root.display()));
    }
    Ok(root)
}

fn metadata_is_reparse(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

fn analyze_directory(
    path: &Path,
    depth: usize,
    context: &mut ScanContext<'_>,
) -> Result<KuduDiskNode, String> {
    context.checkpoint(path)?;
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let mut node = KuduDiskNode {
        name,
        path: path.to_string_lossy().into_owned(),
        is_directory: true,
        size_bytes: 0,
        children: Vec::new(),
    };
    if depth >= TREE_DEPTH {
        node.size_bytes = measure_directory(path, 0, context)?;
        return Ok(node);
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return Ok(node);
    };
    for entry in entries.flatten() {
        let child_path = entry.path();
        context.visit(&child_path)?;
        let Ok(metadata) = std::fs::symlink_metadata(&child_path) else {
            continue;
        };
        if metadata_is_reparse(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            let child = analyze_directory(&child_path, depth + 1, context)?;
            node.size_bytes = node.size_bytes.saturating_add(child.size_bytes);
            node.children.push(child);
        } else if metadata.is_file() {
            let size = metadata.len();
            node.size_bytes = node.size_bytes.saturating_add(size);
            node.children.push(KuduDiskNode {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: child_path.to_string_lossy().into_owned(),
                is_directory: false,
                size_bytes: size,
                children: Vec::new(),
            });
        }
    }
    node.children
        .sort_by_key(|child| std::cmp::Reverse(child.size_bytes));
    context.total_bytes = node.size_bytes;
    Ok(node)
}

fn measure_directory(
    path: &Path,
    depth: usize,
    context: &mut ScanContext<'_>,
) -> Result<u64, String> {
    if depth > MAX_RECURSION_DEPTH {
        return Err("磁盘目录嵌套超过 128 层安全上限。".to_owned());
    }
    context.checkpoint(path)?;
    let Ok(entries) = std::fs::read_dir(path) else {
        return Ok(0);
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let child_path = entry.path();
        context.visit(&child_path)?;
        let Ok(metadata) = std::fs::symlink_metadata(&child_path) else {
            continue;
        };
        if metadata_is_reparse(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            total = total.saturating_add(measure_directory(&child_path, depth + 1, context)?);
        } else if metadata.is_file() {
            total = total.saturating_add(metadata.len());
        }
    }
    context.total_bytes = total;
    Ok(total)
}

fn collect_file_types(
    path: &Path,
    depth: usize,
    types: &mut HashMap<String, (u64, u64)>,
    context: &mut ScanContext<'_>,
) -> Result<(), String> {
    if depth >= FILE_TYPE_DEPTH {
        return Ok(());
    }
    context.checkpoint(path)?;
    let Ok(entries) = std::fs::read_dir(path) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let child_path = entry.path();
        context.visit(&child_path)?;
        let Ok(metadata) = std::fs::symlink_metadata(&child_path) else {
            continue;
        };
        if metadata_is_reparse(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            collect_file_types(&child_path, depth + 1, types, context)?;
        } else if metadata.is_file() {
            let extension = extension_label(&child_path);
            let entry = types.entry(extension).or_default();
            entry.0 = entry.0.saturating_add(metadata.len());
            entry.1 = entry.1.saturating_add(1);
        }
    }
    Ok(())
}

fn extension_label(path: &Path) -> String {
    path.extension()
        .map(|value| format!(".{}", value.to_string_lossy().to_lowercase()))
        .filter(|value| value.len() > 1)
        .unwrap_or_else(|| "(no extension)".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        analyze_directory, collect_file_types, extension_label, resolve_drive, ScanContext,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::operation_id::OperationId;
    use std::collections::HashMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    struct TestTree(PathBuf);

    impl TestTree {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("AntiDefender-Kudu-Disk-{}", OperationId::new()));
            fs::create_dir_all(&path).expect("create isolated test tree");
            Self(path)
        }
    }

    impl Drop for TestTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn context<'a>(
        cancellation: &'a CancellationToken,
        progress: &'a dyn Fn(super::KuduDiskProgress),
        phase: &'static str,
    ) -> ScanContext<'a> {
        let now = Instant::now();
        ScanContext {
            cancellation,
            progress,
            phase,
            started: now,
            last_report: now,
            visited: 0,
            total_bytes: 0,
        }
    }

    #[test]
    fn disk_tree_and_file_type_totals_match_isolated_files() {
        let tree = TestTree::new();
        fs::create_dir(tree.0.join("nested")).expect("create nested directory");
        fs::write(tree.0.join("top.TXT"), b"123").expect("create top file");
        fs::write(tree.0.join("nested").join("lower.txt"), b"12").expect("create nested file");
        fs::write(tree.0.join("no-extension"), b"12345").expect("create extensionless file");
        let cancellation = CancellationToken::default();
        let progress = |_| {};
        let mut tree_context = context(&cancellation, &progress, "disk");

        let result = analyze_directory(&tree.0, 0, &mut tree_context).expect("analyze test tree");
        assert_eq!(result.size_bytes, 10);
        assert_eq!(result.children.len(), 3);
        assert!(result.children.iter().any(|child| child.is_directory));

        let mut file_types = HashMap::new();
        let mut file_type_context = context(&cancellation, &progress, "disk-file-types");
        collect_file_types(&tree.0, 0, &mut file_types, &mut file_type_context)
            .expect("scan file types");
        assert_eq!(file_types.get(".txt"), Some(&(5, 2)));
        assert_eq!(file_types.get("(no extension)"), Some(&(5, 1)));
    }

    #[test]
    fn extension_labels_are_case_insensitive_and_drive_input_is_bounded() {
        assert_eq!(extension_label(Path::new("report.PDF")), ".pdf");
        assert_eq!(extension_label(Path::new("README")), "(no extension)");
        assert!(resolve_drive("C:\\").is_err());
        assert!(resolve_drive("C; format c:").is_err());
    }
}
