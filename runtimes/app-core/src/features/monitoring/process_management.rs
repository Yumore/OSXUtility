use crate::cancellation::CancellationToken;
use crate::error::AppError;
use crate::high_resource_process::ProcessSnapshot;
use std::collections::{BTreeMap, HashSet, VecDeque};

const PROTECTED_PROCESS_NAMES: &[&str] = &[
    "system",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "services",
    "lsass",
    "winlogon",
    "fontdrvhost",
    "dwm",
    "svchost",
    "explorer",
];

#[derive(Clone, Debug, PartialEq)]
pub struct ProcessManagementRow {
    pub process: ProcessSnapshot,
    pub cpu_percent: f64,
    pub memory_percent: f64,
    pub child_process_ids: Vec<u32>,
    pub verified_parent_process_id: Option<u32>,
    pub protection_reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessManagementEnvironment {
    pub logical_processor_count: u32,
    pub physical_memory_bytes: u64,
    pub current_process_id: u32,
    pub windows_directory: String,
    pub tool_root: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenResourceMatch {
    pub process_id: u32,
    pub resource_path: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcessManagementSearchResult {
    pub rows: Vec<ProcessManagementRow>,
    pub resources: Vec<OpenResourceMatch>,
    pub resource_error: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessActionStatus {
    Stopped,
    AlreadyExited,
    IdentityChanged,
    Protected,
    Failed,
}

impl ProcessActionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "Stopped",
            Self::AlreadyExited => "AlreadyExited",
            Self::IdentityChanged => "IdentityChanged",
            Self::Protected => "Protected",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessActionResult {
    pub process_id: u32,
    pub name: String,
    pub status: ProcessActionStatus,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StopProcessTreeResult {
    pub results: Vec<ProcessActionResult>,
    pub stopped_count: usize,
    pub failed_count: usize,
}

pub trait ProcessManagementProvider: Send + Sync {
    fn snapshot(&self) -> Result<Vec<ProcessSnapshot>, AppError>;
    fn logical_processor_count(&self) -> Result<u32, AppError>;
    fn physical_memory_bytes(&self) -> Result<u64, AppError>;
    fn current_process_id(&self) -> u32;
    fn windows_directory(&self) -> String;
    fn tool_root(&self) -> String;
    fn terminate_and_wait(
        &self,
        expected: &ProcessSnapshot,
        timeout_milliseconds: u32,
    ) -> Result<bool, AppError>;
}

pub trait OpenResourceSearcher: Send + Sync {
    fn search(
        &self,
        keyword: &str,
        cancellation: &CancellationToken,
    ) -> Result<Vec<OpenResourceMatch>, AppError>;
}

pub fn build_process_management_snapshot(
    before: &[ProcessSnapshot],
    after: &[ProcessSnapshot],
    elapsed_seconds: f64,
    environment: &ProcessManagementEnvironment,
) -> Vec<ProcessManagementRow> {
    let before_by_id = before
        .iter()
        .map(|process| (process.process_id, process))
        .collect::<BTreeMap<_, _>>();
    let after_by_id = after
        .iter()
        .map(|process| (process.process_id, process))
        .collect::<BTreeMap<_, _>>();
    let protected_ids = descendant_ids(&[environment.current_process_id], after);
    let cpu_count = f64::from(environment.logical_processor_count.max(1));
    let mut children = BTreeMap::<u32, Vec<u32>>::new();
    for process in after {
        if let Some(parent_id) = process.parent_process_id {
            children
                .entry(parent_id)
                .or_default()
                .push(process.process_id);
        }
    }
    let mut rows = after
        .iter()
        .map(|process| {
            let cpu_percent = before_by_id
                .get(&process.process_id)
                .filter(|initial| same_process_identity(initial, process))
                .and_then(|initial| Some((initial.cpu_time_ticks?, process.cpu_time_ticks?)))
                .map(|(initial, current)| {
                    ((current.saturating_sub(initial) as f64 / 10_000_000.0)
                        / elapsed_seconds.max(0.000_001)
                        / cpu_count
                        * 100.0)
                        .max(0.0)
                })
                .unwrap_or(0.0);
            let memory_percent = if environment.physical_memory_bytes > 0 {
                process
                    .private_bytes
                    .map(|bytes| bytes as f64 / environment.physical_memory_bytes as f64 * 100.0)
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            let mut process_children = children
                .get(&process.process_id)
                .map(|child_ids| descendant_ids(child_ids, after))
                .unwrap_or_default()
                .into_iter()
                .filter(|child_id| *child_id != process.process_id)
                .collect::<Vec<_>>();
            process_children.sort_unstable();
            ProcessManagementRow {
                process: process.clone(),
                cpu_percent: (cpu_percent * 10.0).round() / 10.0,
                memory_percent: (memory_percent * 100.0).round() / 100.0,
                child_process_ids: process_children,
                verified_parent_process_id: verified_parent_process_id(process, &after_by_id),
                protection_reason: protection_reason(
                    process,
                    &protected_ids,
                    environment.current_process_id,
                    &environment.windows_directory,
                    &environment.tool_root,
                ),
            }
        })
        .collect::<Vec<_>>();
    rows.sort_by(|left, right| {
        left.process
            .name
            .cmp(&right.process.name)
            .then(left.process.process_id.cmp(&right.process.process_id))
    });
    rows
}

pub fn normalize_process_name_keyword(keyword: &str) -> Option<String> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return None;
    }
    let name = keyword
        .rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(keyword);
    let normalized = name
        .rsplit_once('.')
        .filter(|(_, extension)| extension.eq_ignore_ascii_case("exe"))
        .map(|(stem, _)| stem)
        .unwrap_or(name);
    Some(
        if normalized.is_empty() {
            name
        } else {
            normalized
        }
        .to_owned(),
    )
}

pub fn search_process_rows(
    keyword: &str,
    rows: &[ProcessManagementRow],
    resources: &[OpenResourceMatch],
) -> Result<Vec<ProcessManagementRow>, AppError> {
    let process_keyword = normalize_process_name_keyword(keyword)
        .ok_or_else(|| AppError::new("请输入进程名称或资源名称关键字。"))?;
    let mut matches = BTreeMap::<u32, ProcessManagementRow>::new();
    for row in rows {
        if row
            .process
            .name
            .to_lowercase()
            .contains(&process_keyword.to_lowercase())
        {
            matches.insert(row.process.process_id, row.clone());
        }
    }
    for resource in resources {
        if resource
            .resource_path
            .to_lowercase()
            .contains(&keyword.to_lowercase())
        {
            if let Some(row) = rows
                .iter()
                .find(|row| row.process.process_id == resource.process_id)
            {
                matches.insert(row.process.process_id, row.clone());
            }
        }
    }
    Ok(matches.into_values().collect())
}

pub fn search_process_management(
    keyword: &str,
    rows: &[ProcessManagementRow],
    resource_search: Result<Vec<OpenResourceMatch>, AppError>,
) -> Result<ProcessManagementSearchResult, AppError> {
    let (resources, resource_error) = match resource_search {
        Ok(resources) => (resources, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    let matches = search_process_rows(keyword, rows, &resources)?;
    Ok(ProcessManagementSearchResult {
        rows: matches,
        resources,
        resource_error,
    })
}

pub fn stop_selected_process_trees(
    provider: &dyn ProcessManagementProvider,
    selected: &[ProcessSnapshot],
) -> Result<StopProcessTreeResult, AppError> {
    let current = provider.snapshot()?;
    let current_by_id = current
        .iter()
        .map(|process| (process.process_id, process))
        .collect::<BTreeMap<_, _>>();
    let protected_ids = descendant_ids(&[provider.current_process_id()], &current);
    let mut selected_by_id = BTreeMap::<u32, &ProcessSnapshot>::new();
    for process in selected {
        selected_by_id.entry(process.process_id).or_insert(process);
    }
    let mut results = Vec::new();
    let mut valid_roots = Vec::new();
    for selected_process in selected_by_id.values() {
        let process_id = selected_process.process_id;
        let Some(live) = current_by_id.get(&process_id) else {
            results.push(action_result(
                selected_process,
                ProcessActionStatus::AlreadyExited,
                "进程已退出。",
            ));
            continue;
        };
        if !same_process_identity(selected_process, live) {
            results.push(action_result(
                selected_process,
                ProcessActionStatus::IdentityChanged,
                "进程身份已变化，未结束。",
            ));
            continue;
        }
        let reason = protection_reason(
            live,
            &protected_ids,
            provider.current_process_id(),
            &provider.windows_directory(),
            &provider.tool_root(),
        );
        if !reason.is_empty() {
            results.push(action_result(
                selected_process,
                ProcessActionStatus::Protected,
                &reason,
            ));
            continue;
        }
        valid_roots.push(process_id);
    }
    if valid_roots.is_empty() {
        let stopped_count = 0;
        let failed_count = results.len();
        return Ok(StopProcessTreeResult {
            results,
            stopped_count,
            failed_count,
        });
    }
    let selected_roots = valid_roots.iter().copied().collect::<HashSet<_>>();
    let mut tree_roots = Vec::new();
    for process_id in &valid_roots {
        let mut parent_id = current_by_id
            .get(process_id)
            .and_then(|process| process.parent_process_id);
        let mut visited = HashSet::new();
        let mut has_selected_ancestor = false;
        while let Some(parent) = parent_id.filter(|parent| visited.insert(*parent)) {
            if selected_roots.contains(&parent) {
                has_selected_ancestor = true;
                break;
            }
            parent_id = current_by_id
                .get(&parent)
                .and_then(|process| process.parent_process_id);
        }
        if !has_selected_ancestor {
            tree_roots.push(*process_id);
        }
    }
    let depths = descendant_depths(&tree_roots, &current);
    let mut ordered = depths.into_iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| right.1.cmp(&left.1).then(right.0.cmp(&left.0)));
    for (process_id, _) in ordered {
        let Some(process) = current_by_id.get(&process_id) else {
            continue;
        };
        let reason = protection_reason(
            process,
            &protected_ids,
            provider.current_process_id(),
            &provider.windows_directory(),
            &provider.tool_root(),
        );
        if !reason.is_empty() {
            results.push(action_result(
                process,
                ProcessActionStatus::Protected,
                &reason,
            ));
            continue;
        }
        let result = match provider.terminate_and_wait(process, 10_000) {
            Ok(true) => action_result(process, ProcessActionStatus::Stopped, "进程已结束。"),
            Ok(false) => action_result(process, ProcessActionStatus::Failed, "等待进程退出超时。"),
            Err(error) => action_result(
                process,
                if error.message.contains("身份已变化") {
                    ProcessActionStatus::IdentityChanged
                } else {
                    ProcessActionStatus::Failed
                },
                &error.to_string(),
            ),
        };
        results.push(result);
    }
    let stopped_count = results
        .iter()
        .filter(|result| result.status == ProcessActionStatus::Stopped)
        .count();
    let failed_count = results.len().saturating_sub(stopped_count);
    Ok(StopProcessTreeResult {
        results,
        stopped_count,
        failed_count,
    })
}

pub fn stop_selected_processes(
    provider: &dyn ProcessManagementProvider,
    selected: &[ProcessSnapshot],
) -> Result<StopProcessTreeResult, AppError> {
    let current = provider.snapshot()?;
    let current_by_id = current
        .iter()
        .map(|process| (process.process_id, process))
        .collect::<BTreeMap<_, _>>();
    let protected_ids = descendant_ids(&[provider.current_process_id()], &current);
    let mut selected_by_id = BTreeMap::<u32, &ProcessSnapshot>::new();
    for process in selected {
        selected_by_id.entry(process.process_id).or_insert(process);
    }
    let mut results = Vec::new();
    for selected_process in selected_by_id.values() {
        let process_id = selected_process.process_id;
        if process_id <= 4 {
            results.push(action_result(
                selected_process,
                ProcessActionStatus::Protected,
                "系统关键进程 ID 受保护。",
            ));
            continue;
        }
        let Some(live) = current_by_id.get(&process_id) else {
            results.push(action_result(
                selected_process,
                ProcessActionStatus::AlreadyExited,
                "进程已退出。",
            ));
            continue;
        };
        if !same_process_identity(selected_process, live) {
            results.push(action_result(
                selected_process,
                ProcessActionStatus::IdentityChanged,
                "进程身份已变化，未结束。",
            ));
            continue;
        }
        let reason = protection_reason(
            live,
            &protected_ids,
            provider.current_process_id(),
            &provider.windows_directory(),
            &provider.tool_root(),
        );
        if !reason.is_empty() {
            results.push(action_result(
                selected_process,
                ProcessActionStatus::Protected,
                &reason,
            ));
            continue;
        }
        results.push(match provider.terminate_and_wait(live, 10_000) {
            Ok(true) => action_result(live, ProcessActionStatus::Stopped, "进程已结束。"),
            Ok(false) => action_result(live, ProcessActionStatus::Failed, "等待进程退出超时。"),
            Err(error) => action_result(
                live,
                if error.message.contains("身份已变化") {
                    ProcessActionStatus::IdentityChanged
                } else {
                    ProcessActionStatus::Failed
                },
                &error.to_string(),
            ),
        });
    }
    let stopped_count = results
        .iter()
        .filter(|result| result.status == ProcessActionStatus::Stopped)
        .count();
    let failed_count = results.len().saturating_sub(stopped_count);
    Ok(StopProcessTreeResult {
        results,
        stopped_count,
        failed_count,
    })
}

fn same_process_identity(left: &ProcessSnapshot, right: &ProcessSnapshot) -> bool {
    left.start_time_ticks.is_some()
        && left.start_time_ticks == right.start_time_ticks
        && left.image_path.as_deref().is_some_and(|left_path| {
            right
                .image_path
                .as_deref()
                .is_some_and(|right_path| left_path.eq_ignore_ascii_case(right_path))
        })
}

fn verified_parent_process_id(
    process: &ProcessSnapshot,
    processes_by_id: &BTreeMap<u32, &ProcessSnapshot>,
) -> Option<u32> {
    let parent_id = process.parent_process_id?;
    if parent_id == process.process_id {
        return None;
    }
    let parent = processes_by_id.get(&parent_id)?;
    match (parent.start_time_ticks, process.start_time_ticks) {
        (Some(parent_start), Some(process_start)) if parent_start < process_start => {
            Some(parent_id)
        }
        _ => None,
    }
}

fn protection_reason(
    process: &ProcessSnapshot,
    protected_ids: &HashSet<u32>,
    current_process_id: u32,
    windows_directory: &str,
    tool_root: &str,
) -> String {
    if protected_ids.contains(&process.process_id) {
        return "AntiDefender 当前进程树受保护".to_owned();
    }
    if PROTECTED_PROCESS_NAMES
        .iter()
        .any(|name| process.name.eq_ignore_ascii_case(name))
    {
        return "Windows 关键进程受保护".to_owned();
    }
    if process.start_time_ticks.is_none()
        || process
            .image_path
            .as_deref()
            .map_or(true, |path| path.trim().is_empty())
    {
        return "无法验证进程身份，禁止结束".to_owned();
    }
    if process.process_id == current_process_id {
        return "AntiDefender 当前进程受保护".to_owned();
    }
    let Some(path) = process.image_path.as_deref() else {
        return "无法验证进程路径，禁止结束".to_owned();
    };
    let Some(image) = normalize_windows_path(path) else {
        return "无法验证进程路径，禁止结束".to_owned();
    };
    let Some(windows) = normalize_windows_path(windows_directory) else {
        return "无法验证 Windows 目录，禁止结束".to_owned();
    };
    let Some(tool) = normalize_windows_path(tool_root) else {
        return "无法验证程序目录，禁止结束".to_owned();
    };
    if is_within_path(&image, &windows) {
        return "Windows 系统目录进程受保护".to_owned();
    }
    if is_within_path(&image, &tool) {
        return "AntiDefender 文件受保护".to_owned();
    }
    String::new()
}

fn normalize_windows_path(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    let normalized = path.trim().replace('/', "\\");
    Some(normalized.trim_end_matches('\\').to_lowercase() + "\\")
}

fn is_within_path(candidate: &str, root: &str) -> bool {
    candidate.starts_with(root)
}

fn descendant_ids(roots: &[u32], processes: &[ProcessSnapshot]) -> HashSet<u32> {
    descendant_depths(roots, processes)
        .into_keys()
        .collect::<HashSet<_>>()
}

fn descendant_depths(roots: &[u32], processes: &[ProcessSnapshot]) -> BTreeMap<u32, usize> {
    let mut children = BTreeMap::<u32, Vec<u32>>::new();
    for process in processes {
        if let Some(parent) = process.parent_process_id {
            children.entry(parent).or_default().push(process.process_id);
        }
    }
    let mut depths = BTreeMap::new();
    let mut queue = VecDeque::new();
    for root in roots {
        if depths.insert(*root, 0).is_none() {
            queue.push_back(*root);
        }
    }
    while let Some(process_id) = queue.pop_front() {
        let depth = depths[&process_id];
        if let Some(child_ids) = children.get(&process_id) {
            for child_id in child_ids {
                if depths.contains_key(child_id) {
                    continue;
                }
                depths.insert(*child_id, depth + 1);
                queue.push_back(*child_id);
            }
        }
    }
    depths
}

fn action_result(
    process: &ProcessSnapshot,
    status: ProcessActionStatus,
    message: &str,
) -> ProcessActionResult {
    ProcessActionResult {
        process_id: process.process_id,
        name: process.name.clone(),
        status,
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_process_management_snapshot, normalize_process_name_keyword,
        search_process_management, search_process_rows, stop_selected_process_trees,
        stop_selected_processes, OpenResourceMatch, ProcessActionStatus,
        ProcessManagementEnvironment, ProcessManagementProvider, ProcessManagementRow,
    };
    use crate::error::AppError;
    use crate::high_resource_process::ProcessSnapshot;
    use std::sync::Mutex;

    struct FakeProcessProvider {
        processes: Vec<ProcessSnapshot>,
        terminated: Mutex<Vec<u32>>,
    }

    impl ProcessManagementProvider for FakeProcessProvider {
        fn snapshot(&self) -> Result<Vec<ProcessSnapshot>, AppError> {
            Ok(self.processes.clone())
        }

        fn logical_processor_count(&self) -> Result<u32, AppError> {
            Ok(4)
        }

        fn physical_memory_bytes(&self) -> Result<u64, AppError> {
            Ok(4096)
        }

        fn current_process_id(&self) -> u32 {
            99
        }

        fn windows_directory(&self) -> String {
            r"C:\Windows".to_owned()
        }

        fn tool_root(&self) -> String {
            r"C:\AntiDefender".to_owned()
        }

        fn terminate_and_wait(
            &self,
            expected: &ProcessSnapshot,
            _timeout_milliseconds: u32,
        ) -> Result<bool, AppError> {
            self.terminated.lock().unwrap().push(expected.process_id);
            Ok(true)
        }
    }

    fn process(id: u32, name: &str, parent: Option<u32>, path: &str) -> ProcessSnapshot {
        ProcessSnapshot {
            process_id: id,
            name: name.to_owned(),
            start_time_ticks: Some(10),
            image_path: Some(path.to_owned()),
            parent_process_id: parent,
            cpu_time_ticks: Some(10_000_000),
            private_bytes: Some(100),
            working_set_bytes: Some(100),
        }
    }

    fn row(process: ProcessSnapshot) -> ProcessManagementRow {
        ProcessManagementRow {
            process,
            cpu_percent: 0.0,
            memory_percent: 0.0,
            child_process_ids: Vec::new(),
            verified_parent_process_id: None,
            protection_reason: String::new(),
        }
    }

    #[test]
    fn process_snapshot_calculates_resources_descendants_and_protected_paths() {
        let before = vec![process(4, "worker", Some(1), r"C:\Apps\worker.exe")];
        let after = vec![
            process(4, "worker", Some(1), r"C:\Apps\worker.exe"),
            process(5, "child", Some(4), r"C:\Apps\child.exe"),
            process(10, "system-tool", Some(1), r"C:\Windows\System32\tool.exe"),
        ];
        let rows = build_process_management_snapshot(
            &before,
            &after,
            1.0,
            &ProcessManagementEnvironment {
                logical_processor_count: 2,
                physical_memory_bytes: 1000,
                current_process_id: 99,
                windows_directory: r"C:\Windows".to_owned(),
                tool_root: r"C:\AntiDefender".to_owned(),
            },
        );
        let worker = rows.iter().find(|row| row.process.process_id == 4).unwrap();
        assert_eq!(worker.child_process_ids, vec![5]);
        assert_eq!(worker.cpu_percent, 0.0);
        let system = rows
            .iter()
            .find(|row| row.process.process_id == 10)
            .unwrap();
        assert_eq!(system.protection_reason, "Windows 系统目录进程受保护");
    }

    #[test]
    fn normalizes_file_names_and_searches_process_or_resource_paths() {
        assert_eq!(
            normalize_process_name_keyword(r"C:\Temp\Worker.EXE").as_deref(),
            Some("Worker")
        );
        assert_eq!(normalize_process_name_keyword("  "), None);
        let rows = vec![
            row(process(1, "worker", None, r"C:\Apps\worker.exe")),
            row(process(2, "other", None, r"C:\Apps\other.exe")),
        ];
        let matches = search_process_rows(
            "secret.db",
            &rows,
            &[OpenResourceMatch {
                process_id: 2,
                resource_path: r"D:\data\secret.db".to_owned(),
            }],
        )
        .unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].process.process_id, 2);
        assert!(search_process_rows("missing", &rows, &[])
            .unwrap()
            .is_empty());
        assert!(search_process_rows("", &rows, &[]).is_err());
    }

    #[test]
    fn search_keeps_same_name_processes_and_matches_long_resource_paths_case_insensitively() {
        let rows = vec![
            row(process(1, "worker", None, r"C:\Apps\worker.exe")),
            row(process(2, "worker", None, r"D:\Apps\worker.exe")),
        ];
        let same_name = search_process_rows("WORKER.EXE", &rows, &[]).unwrap();
        assert_eq!(
            same_name
                .iter()
                .map(|item| item.process.process_id)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );

        let long_resource = format!(
            r"D:\{}\SensitiveDatabase.DB",
            "nested-directory-0123456789\\".repeat(18)
        );
        let resource_only = search_process_rows(
            "sensitivedatabase.db",
            &rows,
            &[OpenResourceMatch {
                process_id: 2,
                resource_path: long_resource,
            }],
        )
        .unwrap();
        assert_eq!(resource_only.len(), 1);
        assert_eq!(resource_only[0].process.process_id, 2);
    }

    #[test]
    fn resource_permission_failure_preserves_process_name_matches() {
        let rows = vec![
            row(process(1, "worker", None, r"C:\Apps\worker.exe")),
            row(process(2, "other", None, r"C:\Apps\other.exe")),
        ];
        let result =
            search_process_management("worker", &rows, Err(AppError::new("访问被拒绝"))).unwrap();
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.rows[0].process.process_id, 1);
        assert!(result.resources.is_empty());
        assert_eq!(result.resource_error.as_deref(), Some("访问被拒绝"));
    }

    #[test]
    fn stops_selected_tree_children_first_and_never_ends_protected_children() {
        let processes = vec![
            process(1, "parent", None, r"D:\Apps\parent.exe"),
            process(2, "child", Some(1), r"D:\Apps\child.exe"),
            process(3, "grandchild", Some(2), r"D:\Apps\grandchild.exe"),
            process(4, "svchost", Some(1), r"C:\Windows\System32\svchost.exe"),
            process(99, "antidefender", None, r"C:\AntiDefender\app.exe"),
            process(100, "worker", Some(99), r"D:\Apps\worker.exe"),
        ];
        let provider = FakeProcessProvider {
            processes: processes.clone(),
            terminated: Mutex::new(Vec::new()),
        };
        let result = stop_selected_process_trees(&provider, &[processes[0].clone()]).unwrap();
        assert_eq!(*provider.terminated.lock().unwrap(), vec![3, 2, 1]);
        assert!(result.results.iter().any(|entry| {
            entry.process_id == 4 && entry.status == ProcessActionStatus::Protected
        }));
        assert!(!provider.terminated.lock().unwrap().contains(&4));
        assert!(!provider.terminated.lock().unwrap().contains(&100));
    }

    #[test]
    fn stopping_selected_process_does_not_terminate_its_children() {
        let processes = vec![
            process(8, "parent", None, r"D:\Apps\parent.exe"),
            process(9, "child", Some(8), r"D:\Apps\child.exe"),
        ];
        let provider = FakeProcessProvider {
            processes: processes.clone(),
            terminated: Mutex::new(Vec::new()),
        };
        let result = stop_selected_processes(&provider, &[processes[0].clone()]).unwrap();
        assert_eq!(result.stopped_count, 1);
        assert_eq!(*provider.terminated.lock().unwrap(), vec![8]);
    }

    #[test]
    fn stopping_a_process_that_exited_after_search_reports_already_exited() {
        let selected = process(8, "worker", None, r"D:\Apps\worker.exe");
        let provider = FakeProcessProvider {
            processes: Vec::new(),
            terminated: Mutex::new(Vec::new()),
        };
        let result = stop_selected_processes(&provider, &[selected]).unwrap();
        assert_eq!(result.stopped_count, 0);
        assert_eq!(result.failed_count, 1);
        assert_eq!(result.results[0].status, ProcessActionStatus::AlreadyExited);
        assert!(provider.terminated.lock().unwrap().is_empty());
    }

    #[test]
    fn stopping_selected_process_still_rejects_stale_identity_and_protected_processes() {
        let processes = vec![
            process(8, "worker", None, r"D:\Apps\worker.exe"),
            process(7, "csrss", None, r"C:\Windows\System32\csrss.exe"),
        ];
        let provider = FakeProcessProvider {
            processes: processes.clone(),
            terminated: Mutex::new(Vec::new()),
        };
        let stale = ProcessSnapshot {
            start_time_ticks: Some(8),
            ..processes[0].clone()
        };
        let result = stop_selected_processes(&provider, &[stale, processes[1].clone()]).unwrap();
        assert_eq!(result.stopped_count, 0);
        assert!(result.results.iter().any(|item| {
            item.process_id == 8 && item.status == ProcessActionStatus::IdentityChanged
        }));
        assert!(result
            .results
            .iter()
            .any(|item| { item.process_id == 7 && item.status == ProcessActionStatus::Protected }));
        assert!(provider.terminated.lock().unwrap().is_empty());
    }

    #[test]
    fn refuses_stale_process_identity_before_terminating() {
        let live = process(7, "worker", None, r"D:\Apps\worker.exe");
        let provider = FakeProcessProvider {
            processes: vec![live],
            terminated: Mutex::new(Vec::new()),
        };
        let stale = ProcessSnapshot {
            start_time_ticks: Some(9),
            ..process(7, "worker", None, r"D:\Apps\worker.exe")
        };
        let result = stop_selected_process_trees(&provider, &[stale]).unwrap();
        assert_eq!(
            result.results[0].status,
            ProcessActionStatus::IdentityChanged
        );
        assert!(provider.terminated.lock().unwrap().is_empty());
    }
}
