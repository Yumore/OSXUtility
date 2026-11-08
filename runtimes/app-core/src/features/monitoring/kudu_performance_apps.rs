use crate::kudu_performance_monitor::KuduPerformanceProcess;
use std::collections::{BTreeMap, HashSet, VecDeque};

pub const APP_HISTORY_WINDOW_MS: u64 = 15 * 60 * 1000;
pub const APP_HISTORY_MAX_SAMPLES: usize = 91;
pub const APP_PROCESS_STALE_MS: u64 = 30 * 1000;

#[derive(Clone, Debug, PartialEq)]
pub struct KuduPerformanceMemorySample {
    pub sampled_at_unix_ms: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduPerformanceApp {
    pub key: String,
    pub name: String,
    pub path: String,
    pub user: String,
    pub estimated: bool,
    pub processes: Vec<KuduPerformanceProcess>,
    pub memory_bytes: u64,
    pub cpu_percent: f64,
    pub history: VecDeque<KuduPerformanceMemorySample>,
}

pub fn group_apps(
    processes: &[KuduPerformanceProcess],
    sampled_at_unix_ms: u64,
    previous: &[KuduPerformanceApp],
) -> Vec<KuduPerformanceApp> {
    let previous_by_key = previous
        .iter()
        .map(|app| (app.key.as_str(), app))
        .collect::<BTreeMap<_, _>>();
    let mut groups = BTreeMap::<String, KuduPerformanceApp>::new();
    for process in processes {
        let name = process.name.trim();
        let path = process
            .process_snapshot
            .image_path
            .as_deref()
            .unwrap_or_default()
            .trim();
        let user = process.user.trim();
        let key = app_key(name, path, user);
        let app = groups
            .entry(key.clone())
            .or_insert_with(|| KuduPerformanceApp {
                key,
                name: if name.is_empty() {
                    process.process_id.to_string()
                } else {
                    name.to_owned()
                },
                path: path.to_owned(),
                user: user.to_owned(),
                estimated: path.is_empty() || user.is_empty(),
                processes: Vec::new(),
                memory_bytes: 0,
                cpu_percent: 0.0,
                history: VecDeque::new(),
            });
        app.memory_bytes = app.memory_bytes.saturating_add(process.private_bytes);
        app.cpu_percent += process.cpu_percent;
        app.processes.push(process.clone());
    }
    for app in groups.values_mut() {
        let prior = previous_by_key.get(app.key.as_str()).copied();
        let last = prior.and_then(|old| old.history.back());
        let identities = prior
            .into_iter()
            .flat_map(|old| old.processes.iter())
            .filter_map(process_identity)
            .collect::<HashSet<_>>();
        let continuous = last.is_some_and(|last| {
            sampled_at_unix_ms > last.sampled_at_unix_ms
                && sampled_at_unix_ms - last.sampled_at_unix_ms <= APP_PROCESS_STALE_MS
                && app.processes.iter().any(|process| {
                    process_identity(process).is_some_and(|identity| identities.contains(&identity))
                })
        });
        if continuous {
            app.history = prior
                .map(|old| old.history.clone())
                .unwrap_or_default()
                .into_iter()
                .filter(|sample| {
                    sampled_at_unix_ms.saturating_sub(sample.sampled_at_unix_ms)
                        <= APP_HISTORY_WINDOW_MS
                })
                .collect();
        }
        app.history.push_back(KuduPerformanceMemorySample {
            sampled_at_unix_ms,
            bytes: app.memory_bytes,
        });
        while app.history.len() > APP_HISTORY_MAX_SAMPLES {
            app.history.pop_front();
        }
    }
    groups.into_values().collect()
}

pub fn memory_change(app: &KuduPerformanceApp, window_ms: u64) -> Option<(i128, u64)> {
    let last = app.history.back()?;
    let threshold = last.sampled_at_unix_ms.saturating_sub(window_ms);
    let first = app
        .history
        .iter()
        .find(|sample| sample.sampled_at_unix_ms >= threshold)?;
    let elapsed = last
        .sampled_at_unix_ms
        .checked_sub(first.sampled_at_unix_ms)?;
    if elapsed < 30_000 {
        return None;
    }
    Some((
        i128::from(last.bytes) - i128::from(first.bytes),
        elapsed / 1000,
    ))
}

fn app_key(name: &str, path: &str, user: &str) -> String {
    format!(
        "{}\0{}\0{}",
        name.to_lowercase(),
        path.to_lowercase(),
        user.to_lowercase()
    )
}

fn process_identity(process: &KuduPerformanceProcess) -> Option<(u32, u64, String)> {
    Some((
        process.process_id,
        process.process_snapshot.start_time_ticks?,
        process
            .process_snapshot
            .image_path
            .as_deref()?
            .to_lowercase(),
    ))
}

#[cfg(test)]
mod tests {
    use super::{group_apps, memory_change, APP_HISTORY_MAX_SAMPLES};
    use crate::high_resource_process::ProcessSnapshot;
    use crate::kudu_performance_monitor::KuduPerformanceProcess;

    fn process(
        pid: u32,
        memory: u64,
        start: u64,
        path: &str,
        user: &str,
    ) -> KuduPerformanceProcess {
        KuduPerformanceProcess {
            process_id: pid,
            name: "browser.exe".to_owned(),
            parent_process_id: None,
            cpu_percent: 2.0,
            private_bytes: memory,
            process_snapshot: ProcessSnapshot {
                process_id: pid,
                name: "browser.exe".to_owned(),
                start_time_ticks: Some(start),
                image_path: Some(path.to_owned()),
                parent_process_id: None,
                cpu_time_ticks: Some(1),
                private_bytes: Some(memory),
                working_set_bytes: Some(memory),
            },
            user: user.to_owned(),
        }
    }

    #[test]
    fn groups_by_executable_and_account_and_aggregates_every_process() {
        let mut processes = (10..260)
            .map(|pid| process(pid, 1024, pid as u64, r"C:\Apps\browser.exe", "alice"))
            .collect::<Vec<_>>();
        processes.push(process(300, 2048, 1, r"D:\Apps\browser.exe", "alice"));
        processes.push(process(301, 4096, 1, r"C:\Apps\browser.exe", "bob"));
        let apps = group_apps(&processes, 1000, &[]);
        assert_eq!(apps.len(), 3);
        assert_eq!(apps[0].processes.len(), 250);
        assert_eq!(apps[0].memory_bytes, 250 * 1024);
        assert_eq!(apps[0].cpu_percent, 500.0);
    }

    #[test]
    fn keeps_history_through_verified_process_churn_but_resets_reused_pid() {
        let first = group_apps(
            &[process(10, 1024, 1, r"C:\Apps\browser.exe", "alice")],
            10_000,
            &[],
        );
        let churned = group_apps(
            &[
                process(10, 2048, 1, r"C:\Apps\browser.exe", "alice"),
                process(11, 1024, 2, r"C:\Apps\browser.exe", "alice"),
            ],
            20_000,
            &first,
        );
        assert_eq!(churned[0].history.len(), 2);
        assert_eq!(memory_change(&churned[0], 60_000), None);
        let reused = group_apps(
            &[process(10, 4096, 99, r"C:\Apps\browser.exe", "alice")],
            40_000,
            &churned,
        );
        assert_eq!(reused[0].history.len(), 1);
    }

    #[test]
    fn reports_memory_growth_only_after_thirty_seconds_and_bounds_history() {
        let mut apps = group_apps(
            &[process(10, 1024, 1, r"C:\Apps\browser.exe", "alice")],
            0,
            &[],
        );
        apps = group_apps(
            &[process(10, 2048, 1, r"C:\Apps\browser.exe", "alice")],
            30_000,
            &apps,
        );
        assert_eq!(memory_change(&apps[0], 60_000), Some((1024, 30)));
        for index in 4..110 {
            apps = group_apps(
                &[process(
                    10,
                    index * 1024,
                    1,
                    r"C:\Apps\browser.exe",
                    "alice",
                )],
                index * 10_000,
                &apps,
            );
        }
        assert_eq!(apps[0].history.len(), APP_HISTORY_MAX_SAMPLES);
    }

    #[test]
    fn marks_missing_path_or_account_as_estimated() {
        let mut unknown = process(10, 1024, 1, "", "");
        unknown.process_snapshot.image_path = None;
        let apps = group_apps(&[unknown], 1000, &[]);
        assert!(apps[0].estimated);
    }
}
