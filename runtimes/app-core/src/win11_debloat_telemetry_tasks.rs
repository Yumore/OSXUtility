use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Win11DebloatTelemetryTaskDefinition {
    pub task_path: &'static str,
    pub task_name: &'static str,
}

pub const WIN11_DEBLOAT_TELEMETRY_TASKS: [Win11DebloatTelemetryTaskDefinition; 8] = [
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\Application Experience\",
        task_name: "Microsoft Compatibility Appraiser",
    },
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\Application Experience\",
        task_name: "Microsoft Compatibility Appraiser Exp",
    },
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\Application Experience\",
        task_name: "ProgramDataUpdater",
    },
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\Application Experience\",
        task_name: "StartupAppTask",
    },
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\Customer Experience Improvement Program\",
        task_name: "Consolidator",
    },
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\Customer Experience Improvement Program\",
        task_name: "UsbCeip",
    },
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\DiskDiagnostic\",
        task_name: "Microsoft-Windows-DiskDiagnosticDataCollector",
    },
    Win11DebloatTelemetryTaskDefinition {
        task_path: r"\Microsoft\Windows\Autochk\",
        task_name: "Proxy",
    },
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub enum Win11DebloatTelemetryTaskStatus {
    Enabled,
    Disabled,
    Missing,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Win11DebloatTelemetryTaskSnapshot {
    pub task_path: String,
    pub task_name: String,
    pub status: Win11DebloatTelemetryTaskStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win11DebloatTelemetryTaskAction {
    Disable,
    Enable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Win11DebloatTelemetryTaskPlanItem {
    pub task: Win11DebloatTelemetryTaskDefinition,
    pub action: Win11DebloatTelemetryTaskAction,
}

pub trait Win11DebloatTelemetryTaskAccess {
    fn read_status(
        &mut self,
        task_path: &str,
        task_name: &str,
    ) -> Result<Win11DebloatTelemetryTaskStatus, String>;

    fn set_enabled(
        &mut self,
        task_path: &str,
        task_name: &str,
        enabled: bool,
    ) -> Result<(), String>;
}

pub fn capture_win11_debloat_telemetry_task_snapshot<A: Win11DebloatTelemetryTaskAccess>(
    access: &mut A,
) -> Result<Vec<Win11DebloatTelemetryTaskSnapshot>, AppError> {
    WIN11_DEBLOAT_TELEMETRY_TASKS
        .iter()
        .map(|task| {
            let status = access
                .read_status(task.task_path, task.task_name)
                .map_err(|error| {
                    AppError::new(format!(
                        "读取遥测计划任务状态失败（{}{}）：{error}",
                        task.task_path, task.task_name
                    ))
                })?;
            Ok(Win11DebloatTelemetryTaskSnapshot {
                task_path: task.task_path.to_owned(),
                task_name: task.task_name.to_owned(),
                status,
            })
        })
        .collect()
}

pub fn ensure_win11_debloat_telemetry_task_snapshot_current<A: Win11DebloatTelemetryTaskAccess>(
    access: &mut A,
    expected: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<(), AppError> {
    validate_win11_debloat_telemetry_task_snapshot(expected)?;
    let current = capture_win11_debloat_telemetry_task_snapshot(access)?;
    if !win11_debloat_telemetry_snapshots_match(expected, &current) {
        return Err(AppError::new(
            "遥测计划任务状态自备份后已变化；未写入注册表或修改计划任务，请重新创建备份。",
        ));
    }
    Ok(())
}

pub fn disable_win11_debloat_telemetry_tasks<A: Win11DebloatTelemetryTaskAccess>(
    access: &mut A,
    expected: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<(), AppError> {
    ensure_win11_debloat_telemetry_task_snapshot_current(access, expected)?;
    let plan = plan_win11_debloat_telemetry_task_disable(expected)?;
    let mut attempted = Vec::new();
    for item in &plan {
        let current = access
            .read_status(item.task.task_path, item.task.task_name)
            .map_err(|error| {
                let rollback_errors = rollback_disable_attempts(access, &attempted);
                if rollback_errors.is_empty() {
                    AppError::new(format!(
                        "禁用遥测计划任务前复核失败（{}{}）：{error}；已回滚本次已尝试的任务。",
                        item.task.task_path, item.task.task_name
                    ))
                } else {
                    AppError::new(format!(
                        "禁用遥测计划任务前复核失败（{}{}）：{error}；任务回滚也未能完全完成：{}",
                        item.task.task_path,
                        item.task.task_name,
                        rollback_errors.join("；")
                    ))
                }
            })?;
        if current != Win11DebloatTelemetryTaskStatus::Enabled {
            let rollback_errors = rollback_disable_attempts(access, &attempted);
            let detail = format!("复核时状态为 {current:?}，预期 Enabled。");
            return Err(if rollback_errors.is_empty() {
                AppError::new(format!(
                    "禁用遥测计划任务前状态已变化（{}{}）：{detail} 已回滚本次已尝试的任务。",
                    item.task.task_path, item.task.task_name
                ))
            } else {
                AppError::new(format!(
                    "禁用遥测计划任务前状态已变化（{}{}）：{detail} 任务回滚也未能完全完成：{}",
                    item.task.task_path,
                    item.task.task_name,
                    rollback_errors.join("；")
                ))
            });
        }
        attempted.push(item.task);
        let result = access
            .set_enabled(item.task.task_path, item.task.task_name, false)
            .and_then(|()| {
                access
                    .read_status(item.task.task_path, item.task.task_name)
                    .and_then(|status| {
                        if status == Win11DebloatTelemetryTaskStatus::Disabled {
                            Ok(())
                        } else {
                            Err(format!("禁用后状态为 {status:?}，预期 Disabled。"))
                        }
                    })
            });
        if let Err(error) = result {
            let rollback_errors = rollback_disable_attempts(access, &attempted);
            return Err(if rollback_errors.is_empty() {
                AppError::new(format!(
                    "禁用遥测计划任务失败（{}{}）：{error}；已回滚本次已尝试的任务。",
                    item.task.task_path, item.task.task_name
                ))
            } else {
                AppError::new(format!(
                    "禁用遥测计划任务失败（{}{}）：{error}；任务回滚也未能完全完成：{}",
                    item.task.task_path,
                    item.task.task_name,
                    rollback_errors.join("；")
                ))
            });
        }
    }
    Ok(())
}

fn rollback_disable_attempts<A: Win11DebloatTelemetryTaskAccess>(
    access: &mut A,
    attempted: &[Win11DebloatTelemetryTaskDefinition],
) -> Vec<String> {
    let mut errors = Vec::new();
    for task in attempted.iter().rev() {
        match access.read_status(task.task_path, task.task_name) {
            Ok(Win11DebloatTelemetryTaskStatus::Enabled) => {}
            Ok(Win11DebloatTelemetryTaskStatus::Disabled) => {
                if let Err(error) = access.set_enabled(task.task_path, task.task_name, true) {
                    errors.push(format!(
                        "启用回滚 {}{} 失败：{error}",
                        task.task_path, task.task_name
                    ));
                    continue;
                }
                match access.read_status(task.task_path, task.task_name) {
                    Ok(Win11DebloatTelemetryTaskStatus::Enabled) => {}
                    Ok(status) => errors.push(format!(
                        "启用回滚 {}{} 后状态为 {status:?}。",
                        task.task_path, task.task_name
                    )),
                    Err(error) => errors.push(format!(
                        "验证启用回滚 {}{} 失败：{error}",
                        task.task_path, task.task_name
                    )),
                }
            }
            Ok(Win11DebloatTelemetryTaskStatus::Missing) => errors.push(format!(
                "回滚时任务已不存在：{}{}。",
                task.task_path, task.task_name
            )),
            Err(error) => errors.push(format!(
                "读取回滚任务 {}{} 失败：{error}",
                task.task_path, task.task_name
            )),
        }
    }
    errors
}

pub fn restore_win11_debloat_telemetry_tasks<A: Win11DebloatTelemetryTaskAccess>(
    access: &mut A,
    original: &[Win11DebloatTelemetryTaskSnapshot],
    current: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<usize, AppError> {
    let plan = plan_win11_debloat_telemetry_task_restore(original, current)?;
    let total = plan.len();
    let mut restored = 0;
    for item in plan {
        let status = access
            .read_status(item.task.task_path, item.task.task_name)
            .map_err(|error| {
                AppError::new(format!(
                    "注册表已还原，但遥测任务恢复部分失败（已恢复 {restored}/{total} 项）；重读 {}{} 失败：{error}。",
                    item.task.task_path, item.task.task_name
                ))
            })?;
        if status == Win11DebloatTelemetryTaskStatus::Missing {
            return Err(AppError::new(format!(
                "注册表已还原，但遥测任务恢复部分失败（已恢复 {restored}/{total} 项）；待恢复的任务已不存在：{}{}。",
                item.task.task_path, item.task.task_name
            )));
        }
        if status == Win11DebloatTelemetryTaskStatus::Enabled {
            continue;
        }
        access
            .set_enabled(item.task.task_path, item.task.task_name, true)
            .map_err(|error| {
                AppError::new(format!(
                    "注册表已还原，但遥测任务恢复部分失败（已恢复 {restored}/{total} 项）；启用 {}{} 失败：{error}。",
                    item.task.task_path, item.task.task_name
                ))
            })?;
        let verified = access
            .read_status(item.task.task_path, item.task.task_name)
            .map_err(|error| {
                AppError::new(format!(
                    "注册表已还原，但遥测任务恢复部分失败（已恢复 {restored}/{total} 项）；验证 {}{} 失败：{error}。",
                    item.task.task_path, item.task.task_name
                ))
            })?;
        if verified != Win11DebloatTelemetryTaskStatus::Enabled {
            return Err(AppError::new(format!(
                "注册表已还原，但遥测任务恢复部分失败（已恢复 {restored}/{total} 项）；{}{} 启用后状态为 {verified:?}。",
                item.task.task_path, item.task.task_name
            )));
        }
        restored += 1;
    }
    Ok(restored)
}

pub fn validate_win11_debloat_telemetry_task_snapshot(
    snapshot: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<(), AppError> {
    if snapshot.len() != WIN11_DEBLOAT_TELEMETRY_TASKS.len() {
        return Err(AppError::new(format!(
            "遥测计划任务快照必须恰好包含 {} 项。",
            WIN11_DEBLOAT_TELEMETRY_TASKS.len()
        )));
    }
    let mut found = [false; WIN11_DEBLOAT_TELEMETRY_TASKS.len()];
    for item in snapshot {
        let Some((index, _)) =
            WIN11_DEBLOAT_TELEMETRY_TASKS
                .iter()
                .enumerate()
                .find(|(_, task)| {
                    task.task_path.eq_ignore_ascii_case(&item.task_path)
                        && task.task_name.eq_ignore_ascii_case(&item.task_name)
                })
        else {
            return Err(AppError::new(format!(
                "遥测计划任务快照包含非白名单任务：{}{}。",
                item.task_path, item.task_name
            )));
        };
        if found[index] {
            return Err(AppError::new(format!(
                "遥测计划任务快照包含重复项：{}{}。",
                item.task_path, item.task_name
            )));
        }
        found[index] = true;
    }
    if found.iter().any(|present| !present) {
        return Err(AppError::new("遥测计划任务快照缺少白名单任务。"));
    }
    Ok(())
}

pub fn win11_debloat_telemetry_snapshots_match(
    left: &[Win11DebloatTelemetryTaskSnapshot],
    right: &[Win11DebloatTelemetryTaskSnapshot],
) -> bool {
    if validate_win11_debloat_telemetry_task_snapshot(left).is_err()
        || validate_win11_debloat_telemetry_task_snapshot(right).is_err()
    {
        return false;
    }
    WIN11_DEBLOAT_TELEMETRY_TASKS
        .iter()
        .all(|task| status_for(left, task) == status_for(right, task))
}

pub fn plan_win11_debloat_telemetry_task_disable(
    snapshot: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<Vec<Win11DebloatTelemetryTaskPlanItem>, AppError> {
    validate_win11_debloat_telemetry_task_snapshot(snapshot)?;
    Ok(WIN11_DEBLOAT_TELEMETRY_TASKS
        .iter()
        .copied()
        .filter(|task| status_for(snapshot, task) == Some(Win11DebloatTelemetryTaskStatus::Enabled))
        .map(|task| Win11DebloatTelemetryTaskPlanItem {
            task,
            action: Win11DebloatTelemetryTaskAction::Disable,
        })
        .collect())
}

pub fn plan_win11_debloat_telemetry_task_restore(
    original: &[Win11DebloatTelemetryTaskSnapshot],
    current: &[Win11DebloatTelemetryTaskSnapshot],
) -> Result<Vec<Win11DebloatTelemetryTaskPlanItem>, AppError> {
    validate_win11_debloat_telemetry_task_snapshot(original)?;
    validate_win11_debloat_telemetry_task_snapshot(current)?;
    Ok(WIN11_DEBLOAT_TELEMETRY_TASKS
        .iter()
        .copied()
        .filter(|task| {
            status_for(original, task) == Some(Win11DebloatTelemetryTaskStatus::Enabled)
                && status_for(current, task) == Some(Win11DebloatTelemetryTaskStatus::Disabled)
        })
        .map(|task| Win11DebloatTelemetryTaskPlanItem {
            task,
            action: Win11DebloatTelemetryTaskAction::Enable,
        })
        .collect())
}

fn status_for(
    snapshot: &[Win11DebloatTelemetryTaskSnapshot],
    task: &Win11DebloatTelemetryTaskDefinition,
) -> Option<Win11DebloatTelemetryTaskStatus> {
    snapshot
        .iter()
        .find(|item| {
            task.task_path.eq_ignore_ascii_case(&item.task_path)
                && task.task_name.eq_ignore_ascii_case(&item.task_name)
        })
        .map(|item| item.status)
}

#[cfg(test)]
mod tests {
    use super::{
        capture_win11_debloat_telemetry_task_snapshot, disable_win11_debloat_telemetry_tasks,
        plan_win11_debloat_telemetry_task_disable, plan_win11_debloat_telemetry_task_restore,
        restore_win11_debloat_telemetry_tasks, validate_win11_debloat_telemetry_task_snapshot,
        win11_debloat_telemetry_snapshots_match, Win11DebloatTelemetryTaskAccess,
        Win11DebloatTelemetryTaskAction as Action, Win11DebloatTelemetryTaskSnapshot as Snapshot,
        Win11DebloatTelemetryTaskStatus as Status, WIN11_DEBLOAT_TELEMETRY_TASKS,
    };
    use std::collections::BTreeSet;

    fn snapshot(statuses: &[Status]) -> Vec<Snapshot> {
        WIN11_DEBLOAT_TELEMETRY_TASKS
            .iter()
            .zip(statuses)
            .map(|(task, status)| Snapshot {
                task_path: task.task_path.to_owned(),
                task_name: task.task_name.to_owned(),
                status: *status,
            })
            .collect()
    }

    #[test]
    fn fixed_catalog_has_the_frozen_eight_tasks() {
        assert_eq!(WIN11_DEBLOAT_TELEMETRY_TASKS.len(), 8);
        assert_eq!(
            WIN11_DEBLOAT_TELEMETRY_TASKS[0].task_name,
            "Microsoft Compatibility Appraiser"
        );
        assert_eq!(WIN11_DEBLOAT_TELEMETRY_TASKS[7].task_name, "Proxy");
    }

    #[test]
    fn snapshot_requires_exact_unique_allowlisted_tasks_and_preserves_missing() {
        let complete = snapshot(&[
            Status::Enabled,
            Status::Disabled,
            Status::Missing,
            Status::Enabled,
            Status::Missing,
            Status::Disabled,
            Status::Enabled,
            Status::Missing,
        ]);
        assert!(validate_win11_debloat_telemetry_task_snapshot(&complete).is_ok());
        let mut duplicate = complete.clone();
        duplicate[1] = duplicate[0].clone();
        assert!(validate_win11_debloat_telemetry_task_snapshot(&duplicate).is_err());
        let mut outside_allowlist = complete.clone();
        outside_allowlist[0].task_name = "UntrustedTask".to_owned();
        assert!(validate_win11_debloat_telemetry_task_snapshot(&outside_allowlist).is_err());
        assert!(validate_win11_debloat_telemetry_task_snapshot(&complete[..7]).is_err());
    }

    #[test]
    fn disable_plan_touches_only_tasks_that_were_enabled() {
        let before = snapshot(&[
            Status::Enabled,
            Status::Disabled,
            Status::Missing,
            Status::Enabled,
            Status::Missing,
            Status::Disabled,
            Status::Enabled,
            Status::Missing,
        ]);
        let plan = plan_win11_debloat_telemetry_task_disable(&before).unwrap();
        assert_eq!(plan.len(), 3);
        assert!(plan.iter().all(|item| item.action == Action::Disable));
        assert_eq!(plan[0].task.task_name, "Microsoft Compatibility Appraiser");
        assert_eq!(plan[1].task.task_name, "StartupAppTask");
        assert_eq!(
            plan[2].task.task_name,
            "Microsoft-Windows-DiskDiagnosticDataCollector"
        );
    }

    #[test]
    fn restore_plan_only_reenables_originally_enabled_tasks_now_disabled() {
        let original = snapshot(&[
            Status::Enabled,
            Status::Disabled,
            Status::Missing,
            Status::Enabled,
            Status::Enabled,
            Status::Missing,
            Status::Disabled,
            Status::Enabled,
        ]);
        let current = snapshot(&[
            Status::Disabled,
            Status::Disabled,
            Status::Enabled,
            Status::Enabled,
            Status::Disabled,
            Status::Enabled,
            Status::Enabled,
            Status::Missing,
        ]);
        let plan = plan_win11_debloat_telemetry_task_restore(&original, &current).unwrap();
        assert_eq!(plan.len(), 2);
        assert!(plan.iter().all(|item| item.action == Action::Enable));
        assert_eq!(plan[0].task.task_name, "Microsoft Compatibility Appraiser");
        assert_eq!(plan[1].task.task_name, "Consolidator");
    }

    #[test]
    fn snapshot_comparison_is_order_independent_and_detects_state_changes() {
        let first = snapshot(&[Status::Enabled; 8]);
        let mut reordered = first.clone();
        reordered.swap(0, 7);
        assert!(win11_debloat_telemetry_snapshots_match(&first, &reordered));
        reordered[0].status = Status::Missing;
        assert!(!win11_debloat_telemetry_snapshots_match(&first, &reordered));
    }

    #[derive(Clone)]
    struct FakeScheduler {
        states: Vec<Status>,
        read_errors: BTreeSet<String>,
        set_errors: BTreeSet<(String, bool)>,
        verification_errors: BTreeSet<String>,
        mutations: Vec<(String, bool)>,
    }

    impl FakeScheduler {
        fn all_enabled() -> Self {
            Self {
                states: vec![Status::Enabled; WIN11_DEBLOAT_TELEMETRY_TASKS.len()],
                read_errors: BTreeSet::new(),
                set_errors: BTreeSet::new(),
                verification_errors: BTreeSet::new(),
                mutations: Vec::new(),
            }
        }

        fn index(&self, task_path: &str, task_name: &str) -> Option<usize> {
            WIN11_DEBLOAT_TELEMETRY_TASKS.iter().position(|task| {
                task.task_path.eq_ignore_ascii_case(task_path)
                    && task.task_name.eq_ignore_ascii_case(task_name)
            })
        }
    }

    impl Win11DebloatTelemetryTaskAccess for FakeScheduler {
        fn read_status(&mut self, task_path: &str, task_name: &str) -> Result<Status, String> {
            if self.read_errors.contains(task_name) {
                return Err("simulated read failure".to_owned());
            }
            if self.verification_errors.contains(task_name)
                && self
                    .mutations
                    .iter()
                    .any(|(mutated_task, enabled)| mutated_task == task_name && *enabled)
            {
                return Err("simulated post-enable verification failure".to_owned());
            }
            let index = self
                .index(task_path, task_name)
                .ok_or_else(|| "outside allowlist".to_owned())?;
            Ok(self.states[index])
        }

        fn set_enabled(
            &mut self,
            task_path: &str,
            task_name: &str,
            enabled: bool,
        ) -> Result<(), String> {
            if self.set_errors.contains(&(task_name.to_owned(), enabled)) {
                return Err("simulated set failure".to_owned());
            }
            let index = self
                .index(task_path, task_name)
                .ok_or_else(|| "outside allowlist".to_owned())?;
            self.states[index] = if enabled {
                Status::Enabled
            } else {
                Status::Disabled
            };
            self.mutations.push((task_name.to_owned(), enabled));
            Ok(())
        }
    }

    #[test]
    fn capture_query_failure_prevents_any_mutation() {
        let mut scheduler = FakeScheduler::all_enabled();
        scheduler.read_errors.insert("StartupAppTask".to_owned());
        assert!(capture_win11_debloat_telemetry_task_snapshot(&mut scheduler).is_err());
        assert!(scheduler.mutations.is_empty());
    }

    #[test]
    fn stale_snapshot_rejects_disable_before_mutation() {
        let expected = snapshot(&[Status::Enabled; 8]);
        let mut scheduler = FakeScheduler::all_enabled();
        scheduler.states[0] = Status::Disabled;
        assert!(disable_win11_debloat_telemetry_tasks(&mut scheduler, &expected).is_err());
        assert!(scheduler.mutations.is_empty());
    }

    #[test]
    fn disable_failure_rolls_back_attempted_tasks_and_reports_rollback_errors() {
        let expected = snapshot(&[Status::Enabled; 8]);
        let mut scheduler = FakeScheduler::all_enabled();
        scheduler
            .set_errors
            .insert(("Microsoft Compatibility Appraiser Exp".to_owned(), false));
        let error = disable_win11_debloat_telemetry_tasks(&mut scheduler, &expected)
            .expect_err("second task should fail");
        assert_eq!(scheduler.states, vec![Status::Enabled; 8]);
        assert_eq!(
            scheduler.mutations,
            [
                ("Microsoft Compatibility Appraiser".to_owned(), false),
                ("Microsoft Compatibility Appraiser".to_owned(), true),
            ]
        );
        assert!(error.to_string().contains("已回滚"));

        let mut rollback_failure = FakeScheduler::all_enabled();
        rollback_failure
            .set_errors
            .insert(("Microsoft Compatibility Appraiser Exp".to_owned(), false));
        rollback_failure
            .set_errors
            .insert(("Microsoft Compatibility Appraiser".to_owned(), true));
        let error = disable_win11_debloat_telemetry_tasks(&mut rollback_failure, &expected)
            .expect_err("rollback should fail");
        assert!(error.to_string().contains("任务回滚也未能完全完成"));
    }

    #[test]
    fn restore_only_enables_originally_enabled_tasks_that_are_now_disabled() {
        let original = snapshot(&[
            Status::Enabled,
            Status::Disabled,
            Status::Missing,
            Status::Enabled,
            Status::Missing,
            Status::Disabled,
            Status::Enabled,
            Status::Missing,
        ]);
        let mut scheduler = FakeScheduler::all_enabled();
        scheduler.states = vec![
            Status::Disabled,
            Status::Disabled,
            Status::Enabled,
            Status::Enabled,
            Status::Missing,
            Status::Disabled,
            Status::Disabled,
            Status::Missing,
        ];
        let current = snapshot(&scheduler.states);
        let restored =
            restore_win11_debloat_telemetry_tasks(&mut scheduler, &original, &current).unwrap();
        assert_eq!(restored, 2);
        assert_eq!(
            scheduler.mutations,
            [
                ("Microsoft Compatibility Appraiser".to_owned(), true),
                (
                    "Microsoft-Windows-DiskDiagnosticDataCollector".to_owned(),
                    true
                ),
            ]
        );
        assert_eq!(scheduler.states[1], Status::Disabled);
        assert_eq!(scheduler.states[2], Status::Enabled);
        assert_eq!(scheduler.states[4], Status::Missing);
    }

    #[test]
    fn restore_reports_a_task_that_disappears_after_the_snapshot() {
        let original = snapshot(&[Status::Enabled; 8]);
        let current = snapshot(&[Status::Disabled; 8]);
        let mut scheduler = FakeScheduler::all_enabled();
        scheduler.states[0] = Status::Missing;

        let error = restore_win11_debloat_telemetry_tasks(&mut scheduler, &original, &current)
            .expect_err("a disappeared task cannot be reported as restored");

        assert!(error.to_string().contains("待恢复的任务已不存在"));
        assert!(scheduler.mutations.is_empty());
    }

    #[test]
    fn restore_reports_enable_failure_without_claiming_success() {
        let original = snapshot(&[
            Status::Enabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
        ]);
        let current = snapshot(&[Status::Disabled; 8]);
        let mut scheduler = FakeScheduler::all_enabled();
        scheduler.states = vec![Status::Disabled; 8];
        scheduler
            .set_errors
            .insert(("Microsoft Compatibility Appraiser".to_owned(), true));

        let error = restore_win11_debloat_telemetry_tasks(&mut scheduler, &original, &current)
            .expect_err("failed enable must be reported");

        assert!(error.to_string().contains("遥测任务恢复部分失败"));
        assert!(error.to_string().contains("启用"));
        assert!(scheduler.mutations.is_empty());
    }

    #[test]
    fn restore_reports_post_enable_verification_failure() {
        let original = snapshot(&[
            Status::Enabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
            Status::Disabled,
        ]);
        let current = snapshot(&[Status::Disabled; 8]);
        let mut scheduler = FakeScheduler::all_enabled();
        scheduler.states = vec![Status::Disabled; 8];
        scheduler
            .verification_errors
            .insert("Microsoft Compatibility Appraiser".to_owned());

        let error = restore_win11_debloat_telemetry_tasks(&mut scheduler, &original, &current)
            .expect_err("post-enable verification failure must be reported");

        assert!(error.to_string().contains("遥测任务恢复部分失败"));
        assert!(error.to_string().contains("验证"));
        assert_eq!(scheduler.states[0], Status::Enabled);
        assert_eq!(scheduler.mutations.len(), 1);
    }
}
