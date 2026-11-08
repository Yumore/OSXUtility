use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const TASK_SCHEDULER_CLSID: windows::core::GUID =
    windows::core::GUID::from_u128(0x0f87369f_a4e5_4cfc_bd3e_73e6154572dd);

const TASK_ENUMERATION_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_TASK_ENUMERATION_DEPTH: usize = 32;
const MAX_TASK_ENUMERATION_FOLDERS: usize = 10_000;
const MAX_TASK_ENUMERATION_TASKS: usize = 100_000;
const MAX_TASK_ACTIONS_PER_TASK: usize = 1_000;
const MAX_TASK_ENUMERATION_ACTIONS: usize = 200_000;
const MAX_TASK_PATH_BYTES: usize = 32 * 1024;
const MAX_TASK_ARGUMENT_BYTES: usize = 1024 * 1024;
const MAX_TASK_ENUMERATION_TEXT_BYTES: usize = 32 * 1024 * 1024;

pub(super) struct ScheduledTaskExecActions {
    pub(super) task_path: String,
    pub(super) actions: Vec<ScheduledTaskExecAction>,
}

pub(super) struct ScheduledTaskExecAction {
    pub(super) executable_path: String,
    pub(super) arguments: String,
}

pub(super) struct ScheduledTaskListEntry {
    pub(super) path: String,
    pub(super) state: String,
    pub(super) next_run: String,
    pub(super) last_run: String,
    pub(super) last_result: String,
    pub(super) schedule: String,
    // Present only when the registered definition has exactly one Exec action.
    pub(super) single_exec_action: Option<ScheduledTaskExecAction>,
}

struct TaskEnumerationState {
    started: Instant,
    folder_count: usize,
    task_count: usize,
    action_count: usize,
    text_bytes: usize,
}

pub(super) fn enumerate_local_exec_actions(
    cancel: &AtomicBool,
) -> Result<Vec<ScheduledTaskExecActions>, String> {
    let started = Instant::now();
    let session = connect_to_local_service_with_deadline(cancel, Some(started))?;
    let root = checked_com_call(cancel, Some(started), "打开计划任务根目录", || unsafe {
        session.service.GetFolder(&windows::core::BSTR::from("\\"))
    })?;
    let mut state = TaskEnumerationState {
        started,
        folder_count: 0,
        task_count: 0,
        action_count: 0,
        text_bytes: 0,
    };
    let mut result = Vec::new();
    enumerate_task_folder(&root, 0, cancel, &mut state, &mut result)?;
    Ok(result)
}

pub(super) fn enumerate_root_scheduled_tasks(
    task_name_prefix: &str,
) -> Result<Vec<ScheduledTaskListEntry>, String> {
    use windows::core::ComInterface;
    use windows::Win32::System::TaskScheduler::{
        IExecAction, TASK_ACTION_EXEC, TASK_ENUM_HIDDEN, TASK_STATE_DISABLED, TASK_STATE_QUEUED,
        TASK_STATE_READY, TASK_STATE_RUNNING,
    };

    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let session = connect_to_local_service_with_deadline(&cancel, Some(started))?;
    let root = checked_com_call(
        &cancel,
        Some(started),
        "打开计划任务根目录",
        || unsafe { session.service.GetFolder(&windows::core::BSTR::from("\\")) },
    )?;
    let tasks = checked_com_call(
        &cancel,
        Some(started),
        "读取根目录计划任务集合",
        || unsafe { root.GetTasks(TASK_ENUM_HIDDEN.0) },
    )?;
    let task_count = checked_com_call(
        &cancel,
        Some(started),
        "读取根目录计划任务数量",
        || unsafe { tasks.Count() },
    )?;
    let task_count = usize::try_from(task_count)
        .map_err(|_| "根目录计划任务集合返回无效数量，列表不完整。".to_owned())?;
    if task_count > MAX_TASK_ENUMERATION_TASKS {
        return Err(format!(
            "根目录计划任务超过 {MAX_TASK_ENUMERATION_TASKS} 项上限，列表不完整。"
        ));
    }

    let normalized_prefix = task_name_prefix.to_lowercase();
    let mut seen_paths = HashSet::new();
    let mut total_action_count = 0usize;
    let mut total_text_bytes = 0usize;
    let mut result = Vec::new();
    for index in 1..=task_count {
        check_task_enumeration_state(&cancel, started)?;
        let index = i32::try_from(index)
            .map_err(|_| "根目录计划任务索引超出支持范围，列表不完整。".to_owned())?;
        let task = checked_com_call(
            &cancel,
            Some(started),
            "读取根目录计划任务",
            || unsafe { tasks.get_Item(task_index_variant(index)) },
        )?;
        let task_path = checked_com_call(
            &cancel,
            Some(started),
            "读取计划任务完整路径",
            || unsafe { task.Path() },
        )?;
        if task_path.len().saturating_mul(2) > MAX_TASK_PATH_BYTES {
            return Err("计划任务完整路径超过扫描上限，列表不完整。".to_owned());
        }
        let task_path = task_path.to_string();
        if !task_path.starts_with('\\') || task_path.len() > MAX_TASK_PATH_BYTES {
            return Err("计划任务完整路径无效或超过扫描上限，列表不完整。".to_owned());
        }
        let Some(task_name) = task_path.strip_prefix('\\') else {
            return Err("计划任务完整路径格式无效，列表不完整。".to_owned());
        };
        if task_name.is_empty()
            || task_name.contains('\\')
            || task_name.chars().any(char::is_control)
        {
            return Err("根目录计划任务返回了无效任务路径，列表不完整。".to_owned());
        }
        total_text_bytes = total_text_bytes.saturating_add(task_path.len());
        if total_text_bytes > MAX_TASK_ENUMERATION_TEXT_BYTES {
            return Err("计划任务路径文本超过扫描内存上限，列表不完整。".to_owned());
        }
        if task_name.to_lowercase().starts_with(&normalized_prefix)
            && !seen_paths.insert(task_path.to_lowercase())
        {
            return Err(format!(
                "发现重复的计划任务完整路径 {task_path}，列表不完整。"
            ));
        }
        if !task_name.to_lowercase().starts_with(&normalized_prefix) {
            continue;
        }

        let state = checked_com_call(&cancel, Some(started), "读取计划任务状态", || unsafe {
            task.State()
        })?;
        let state = match state {
            TASK_STATE_DISABLED => "Disabled",
            TASK_STATE_QUEUED => "Queued",
            TASK_STATE_READY => "Ready",
            TASK_STATE_RUNNING => "Running",
            _ => {
                return Err(format!(
                    "计划任务 {task_path} 返回未知状态，拒绝返回不完整列表。"
                ));
            }
        }
        .to_owned();
        let last_task_result = checked_com_call(
            &cancel,
            Some(started),
            "读取计划任务上次结果",
            || unsafe { task.LastTaskResult() },
        )?;
        let last_result = if last_task_result < 0 {
            format!("0x{:08X}", last_task_result as u32)
        } else {
            last_task_result.to_string()
        };
        let next_run_date = checked_com_call(
            &cancel,
            Some(started),
            "读取计划任务下次运行时间",
            || unsafe { task.NextRunTime() },
        )?;
        let last_run_date = checked_com_call(
            &cancel,
            Some(started),
            "读取计划任务上次运行时间",
            || unsafe { task.LastRunTime() },
        )?;
        let next_run = format_task_scheduler_date(next_run_date)?;
        let last_run = format_task_scheduler_date(last_run_date)?;
        total_text_bytes = total_text_bytes
            .saturating_add(next_run.len())
            .saturating_add(last_run.len());
        if total_text_bytes > MAX_TASK_ENUMERATION_TEXT_BYTES {
            return Err("计划任务路径和状态文本超过扫描内存上限，列表不完整。".to_owned());
        }

        let definition =
            checked_com_call(&cancel, Some(started), "读取计划任务定义", || unsafe {
                task.Definition()
            })?;
        let schedule = describe_task_triggers(&definition, &cancel, started)?;
        total_text_bytes = total_text_bytes.saturating_add(schedule.len());
        if total_text_bytes > MAX_TASK_ENUMERATION_TEXT_BYTES {
            return Err("计划任务路径、状态和触发器文本超过扫描内存上限，列表不完整。".to_owned());
        }
        let actions = checked_com_call(
            &cancel,
            Some(started),
            "读取计划任务操作集合",
            || unsafe { definition.Actions() },
        )?;
        let action_count = checked_com_call(
            &cancel,
            Some(started),
            "读取计划任务操作数量",
            || unsafe {
                let mut count = 0;
                actions.Count(&mut count).map(|()| count)
            },
        )?;
        let action_count = usize::try_from(action_count)
            .map_err(|_| format!("计划任务 {task_path} 返回无效操作数量，列表不完整。"))?;
        if action_count > MAX_TASK_ACTIONS_PER_TASK {
            return Err(format!(
                "计划任务 {task_path} 的操作数超过 {MAX_TASK_ACTIONS_PER_TASK} 项上限，列表不完整。"
            ));
        }
        total_action_count = total_action_count.saturating_add(action_count);
        if total_action_count > MAX_TASK_ENUMERATION_ACTIONS {
            return Err(format!(
                "计划清理任务操作数超过 {MAX_TASK_ENUMERATION_ACTIONS} 项上限，列表不完整。"
            ));
        }

        let single_exec_action = if action_count == 1 {
            check_task_enumeration_state(&cancel, started)?;
            let action = checked_com_call(
                &cancel,
                Some(started),
                "读取唯一计划任务操作",
                || unsafe { actions.get_Item(1) },
            )?;
            let action_type = checked_com_call(
                &cancel,
                Some(started),
                "读取计划任务操作类型",
                || unsafe {
                    let mut action_type = Default::default();
                    action.Type(&mut action_type).map(|()| action_type)
                },
            )?;
            if action_type == TASK_ACTION_EXEC {
                let exec: IExecAction = action
                    .cast()
                    .map_err(|error| format!("读取计划任务执行操作失败：{error}"))?;
                let mut executable_path = windows::core::BSTR::new();
                checked_com_call(
                    &cancel,
                    Some(started),
                    "读取计划任务程序路径",
                    || unsafe { exec.Path(&mut executable_path) },
                )?;
                if executable_path.len().saturating_mul(2) > MAX_TASK_PATH_BYTES {
                    return Err(format!(
                        "计划任务 {task_path} 的程序路径超过扫描上限，列表不完整。"
                    ));
                }
                let executable_path = executable_path.to_string();
                if executable_path.len() > MAX_TASK_PATH_BYTES
                    || executable_path.chars().any(char::is_control)
                {
                    return Err(format!(
                        "计划任务 {task_path} 的程序路径包含无效字符或超过扫描上限，列表不完整。"
                    ));
                }
                let mut arguments = windows::core::BSTR::new();
                checked_com_call(&cancel, Some(started), "读取计划任务参数", || unsafe {
                    exec.Arguments(&mut arguments)
                })?;
                if arguments.len().saturating_mul(2) > MAX_TASK_ARGUMENT_BYTES {
                    return Err(format!(
                        "计划任务 {task_path} 的参数超过扫描上限，列表不完整。"
                    ));
                }
                let arguments = arguments.to_string();
                if arguments.len() > MAX_TASK_ARGUMENT_BYTES
                    || arguments.chars().any(char::is_control)
                {
                    return Err(format!(
                        "计划任务 {task_path} 的参数包含无效字符或超过扫描上限，列表不完整。"
                    ));
                }
                total_text_bytes = total_text_bytes
                    .saturating_add(executable_path.len())
                    .saturating_add(arguments.len());
                if total_text_bytes > MAX_TASK_ENUMERATION_TEXT_BYTES {
                    return Err("计划任务路径和操作文本超过扫描内存上限，列表不完整。".to_owned());
                }
                Some(ScheduledTaskExecAction {
                    executable_path,
                    arguments,
                })
            } else {
                None
            }
        } else {
            None
        };

        result.push(ScheduledTaskListEntry {
            path: task_path,
            state,
            next_run,
            last_run,
            last_result,
            schedule,
            single_exec_action,
        });
    }
    check_task_enumeration_state(&cancel, started)?;
    Ok(result)
}

fn format_task_scheduler_date(value: f64) -> Result<String, String> {
    use windows::Win32::System::Ole::VariantTimeToSystemTime;

    if !value.is_finite() {
        return Err("计划任务运行时间返回非有限日期值，列表不完整。".to_owned());
    }
    if value == 0.0 {
        return Ok("N/A".to_owned());
    }
    let mut system_time = windows::Win32::Foundation::SYSTEMTIME::default();
    if unsafe { VariantTimeToSystemTime(value, &mut system_time) } == 0 {
        return Err("计划任务运行时间无法转换为系统日期，列表不完整。".to_owned());
    }
    Ok(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        system_time.wYear,
        system_time.wMonth,
        system_time.wDay,
        system_time.wHour,
        system_time.wMinute,
        system_time.wSecond
    ))
}

fn describe_task_triggers(
    definition: &windows::Win32::System::TaskScheduler::ITaskDefinition,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<String, String> {
    use windows::core::ComInterface;
    use windows::Win32::System::TaskScheduler::{
        TASK_TRIGGER_BOOT, TASK_TRIGGER_DAILY, TASK_TRIGGER_EVENT, TASK_TRIGGER_IDLE,
        TASK_TRIGGER_LOGON, TASK_TRIGGER_MONTHLY, TASK_TRIGGER_MONTHLYDOW,
        TASK_TRIGGER_REGISTRATION, TASK_TRIGGER_SESSION_STATE_CHANGE, TASK_TRIGGER_TIME,
        TASK_TRIGGER_WEEKLY,
    };

    const MAX_TASK_TRIGGERS: usize = 48;

    let triggers = checked_com_call(
        cancel,
        Some(started),
        "读取计划任务触发器集合",
        || unsafe { definition.Triggers() },
    )?;
    let mut raw_count = 0;
    checked_com_call(
        cancel,
        Some(started),
        "读取计划任务触发器数量",
        || unsafe { triggers.Count(&mut raw_count) },
    )?;
    let count = raw_count;
    let count = usize::try_from(count)
        .map_err(|_| "计划任务触发器集合返回无效数量，列表不完整。".to_owned())?;
    if count > MAX_TASK_TRIGGERS {
        return Err(format!(
            "计划任务触发器超过 {MAX_TASK_TRIGGERS} 项上限，列表不完整。"
        ));
    }
    if count == 0 {
        return Ok("无触发器".to_owned());
    }

    let mut summaries = Vec::with_capacity(count);
    for index in 1..=count {
        check_task_enumeration_state(cancel, started)?;
        let index = i32::try_from(index)
            .map_err(|_| "计划任务触发器索引超出支持范围，列表不完整。".to_owned())?;
        let trigger =
            checked_com_call(cancel, Some(started), "读取计划任务触发器", || unsafe {
                triggers.get_Item(index)
            })?;
        let mut trigger_type = Default::default();
        checked_com_call(
            cancel,
            Some(started),
            "读取计划任务触发器类型",
            || unsafe { trigger.Type(&mut trigger_type) },
        )?;
        let mut summary = match trigger_type {
            TASK_TRIGGER_TIME => "一次性".to_owned(),
            TASK_TRIGGER_DAILY => {
                let daily: windows::Win32::System::TaskScheduler::IDailyTrigger = trigger
                    .cast()
                    .map_err(|error| format!("读取每日触发器失败：{error}"))?;
                let mut interval = 0i16;
                checked_com_call(cancel, Some(started), "读取每日触发间隔", || unsafe {
                    daily.DaysInterval(&mut interval)
                })?;
                if interval <= 0 {
                    return Err("每日触发器间隔无效，列表不完整。".to_owned());
                }
                format!("每 {interval} 天")
            }
            TASK_TRIGGER_WEEKLY => {
                let weekly: windows::Win32::System::TaskScheduler::IWeeklyTrigger = trigger
                    .cast()
                    .map_err(|error| format!("读取每周触发器失败：{error}"))?;
                let mut interval = 0i16;
                checked_com_call(cancel, Some(started), "读取每周触发间隔", || unsafe {
                    weekly.WeeksInterval(&mut interval)
                })?;
                let mut days_mask = 0i16;
                checked_com_call(cancel, Some(started), "读取每周触发日期", || unsafe {
                    weekly.DaysOfWeek(&mut days_mask)
                })?;
                if interval <= 0 || days_mask <= 0 {
                    return Err("每周触发器间隔或星期配置无效，列表不完整。".to_owned());
                }
                let days = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"]
                    .iter()
                    .enumerate()
                    .filter_map(|(day, name)| (days_mask & (1 << day) != 0).then_some(*name))
                    .collect::<Vec<_>>()
                    .join("、");
                format!("每 {interval} 周 · {days}")
            }
            TASK_TRIGGER_MONTHLY => "每月（日期规则未展开）".to_owned(),
            TASK_TRIGGER_MONTHLYDOW => "每月按星期（周次规则未展开）".to_owned(),
            TASK_TRIGGER_IDLE => "系统空闲时".to_owned(),
            TASK_TRIGGER_REGISTRATION => "任务注册时".to_owned(),
            TASK_TRIGGER_BOOT => "系统启动时".to_owned(),
            TASK_TRIGGER_LOGON => "用户登录时".to_owned(),
            TASK_TRIGGER_EVENT => "系统事件触发（筛选规则未展开）".to_owned(),
            TASK_TRIGGER_SESSION_STATE_CHANGE => "会话状态变化（类型未展开）".to_owned(),
            _ => format!("未知触发器类型 ({})", trigger_type.0),
        };

        let mut start_boundary = windows::core::BSTR::new();
        checked_com_call(
            cancel,
            Some(started),
            "读取计划任务触发开始时间",
            || unsafe { trigger.StartBoundary(&mut start_boundary) },
        )?;
        if start_boundary.len().saturating_mul(2) > 8 * 1024 {
            return Err("计划任务触发开始时间超过 8 KiB，列表不完整。".to_owned());
        }
        let start_boundary = start_boundary.to_string();
        if start_boundary.chars().any(char::is_control) {
            return Err("计划任务触发开始时间包含无效字符，列表不完整。".to_owned());
        }
        if !start_boundary.trim().is_empty() {
            summary.push_str(" · ");
            summary.push_str(&start_boundary);
        }

        let repetition = checked_com_call(
            cancel,
            Some(started),
            "读取计划任务重复模式",
            || unsafe { trigger.Repetition() },
        )?;
        let mut repetition_interval = windows::core::BSTR::new();
        checked_com_call(
            cancel,
            Some(started),
            "读取计划任务重复间隔",
            || unsafe { repetition.Interval(&mut repetition_interval) },
        )?;
        if repetition_interval.len().saturating_mul(2) > 8 * 1024 {
            return Err("计划任务重复间隔超过 8 KiB，列表不完整。".to_owned());
        }
        let repetition_interval = repetition_interval.to_string();
        if repetition_interval.chars().any(char::is_control) {
            return Err("计划任务重复间隔包含无效字符，列表不完整。".to_owned());
        }
        if !repetition_interval.trim().is_empty() {
            summary.push_str(" · 重复间隔 ");
            summary.push_str(&repetition_interval);
        }
        summaries.push(summary);
    }
    Ok(summaries.join("；"))
}

fn enumerate_task_folder(
    folder: &windows::Win32::System::TaskScheduler::ITaskFolder,
    depth: usize,
    cancel: &AtomicBool,
    state: &mut TaskEnumerationState,
    result: &mut Vec<ScheduledTaskExecActions>,
) -> Result<(), String> {
    use windows::core::{ComInterface, BSTR};
    use windows::Win32::System::TaskScheduler::{IExecAction, TASK_ACTION_EXEC, TASK_ENUM_HIDDEN};

    check_task_enumeration_state(cancel, state.started)?;
    if depth > MAX_TASK_ENUMERATION_DEPTH {
        return Err(format!(
            "计划任务目录嵌套超过 {MAX_TASK_ENUMERATION_DEPTH} 层，扫描不完整。"
        ));
    }
    state.folder_count += 1;
    if state.folder_count > MAX_TASK_ENUMERATION_FOLDERS {
        return Err(format!(
            "计划任务目录超过 {MAX_TASK_ENUMERATION_FOLDERS} 个扫描上限，扫描不完整。"
        ));
    }

    let tasks = checked_com_call(
        cancel,
        Some(state.started),
        "读取计划任务集合",
        || unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0) },
    )?;
    let task_count = checked_com_call(
        cancel,
        Some(state.started),
        "读取计划任务数量",
        || unsafe { tasks.Count() },
    )?;
    let task_count = usize::try_from(task_count)
        .map_err(|_| "计划任务集合返回无效数量，扫描不完整。".to_owned())?;
    if task_count > MAX_TASK_ENUMERATION_TASKS.saturating_sub(state.task_count) {
        return Err(format!(
            "计划任务超过 {MAX_TASK_ENUMERATION_TASKS} 个扫描上限，扫描不完整。"
        ));
    }

    for index in 1..=task_count {
        check_task_enumeration_state(cancel, state.started)?;
        state.task_count += 1;
        let index = i32::try_from(index)
            .map_err(|_| "计划任务索引超出支持范围，扫描不完整。".to_owned())?;
        let task = checked_com_call(
            cancel,
            Some(state.started),
            "读取计划任务条目",
            || unsafe { tasks.get_Item(task_index_variant(index)) },
        )?;
        let task_path = checked_com_call(
            cancel,
            Some(state.started),
            "读取计划任务完整路径",
            || unsafe { task.Path() },
        )?;
        if task_path.len().saturating_mul(2) > MAX_TASK_PATH_BYTES {
            return Err("计划任务完整路径为空或超过扫描上限，扫描不完整。".to_owned());
        }
        let task_path = task_path.to_string();
        if !task_path.starts_with('\\') || task_path.len() > MAX_TASK_PATH_BYTES {
            return Err("计划任务完整路径为空或超过扫描上限，扫描不完整。".to_owned());
        }
        state.text_bytes = state.text_bytes.saturating_add(task_path.len());
        if state.text_bytes > MAX_TASK_ENUMERATION_TEXT_BYTES {
            return Err("计划任务路径和操作文本超过扫描内存上限，扫描不完整。".to_owned());
        }

        let definition = checked_com_call(
            cancel,
            Some(state.started),
            "读取计划任务定义",
            || unsafe { task.Definition() },
        )?;
        let actions = checked_com_call(
            cancel,
            Some(state.started),
            "读取计划任务操作集合",
            || unsafe { definition.Actions() },
        )?;
        let mut action_count = 0;
        checked_com_call(
            cancel,
            Some(state.started),
            "读取计划任务操作数量",
            || unsafe { actions.Count(&mut action_count) },
        )?;
        let action_count = usize::try_from(action_count)
            .map_err(|_| "计划任务操作集合返回无效数量，扫描不完整。".to_owned())?;
        if action_count > MAX_TASK_ACTIONS_PER_TASK {
            return Err(format!(
                "计划任务 {task_path} 的操作数超过 {MAX_TASK_ACTIONS_PER_TASK} 项上限，扫描不完整。"
            ));
        }

        let mut exec_actions = Vec::new();
        for action_index in 1..=action_count {
            check_task_enumeration_state(cancel, state.started)?;
            let action_index = i32::try_from(action_index)
                .map_err(|_| "计划任务操作索引超出支持范围，扫描不完整。".to_owned())?;
            let action = checked_com_call(
                cancel,
                Some(state.started),
                "读取计划任务操作",
                || unsafe { actions.get_Item(action_index) },
            )?;
            let mut action_type = Default::default();
            checked_com_call(
                cancel,
                Some(state.started),
                "读取计划任务操作类型",
                || unsafe { action.Type(&mut action_type) },
            )?;
            if action_type != TASK_ACTION_EXEC {
                continue;
            }
            let exec: IExecAction = action
                .cast()
                .map_err(|error| format!("读取计划任务执行操作失败：{error}"))?;
            check_task_enumeration_state(cancel, state.started)?;
            let mut executable_path = BSTR::new();
            checked_com_call(
                cancel,
                Some(state.started),
                "读取计划任务程序路径",
                || unsafe { exec.Path(&mut executable_path) },
            )?;
            if executable_path.len().saturating_mul(2) > MAX_TASK_PATH_BYTES {
                return Err(format!(
                    "计划任务 {task_path} 的程序路径超过扫描上限，扫描不完整。"
                ));
            }
            let executable_path = executable_path.to_string();
            if executable_path.len() > MAX_TASK_PATH_BYTES {
                return Err(format!(
                    "计划任务 {task_path} 的程序路径超过扫描上限，扫描不完整。"
                ));
            }

            let mut arguments = BSTR::new();
            checked_com_call(
                cancel,
                Some(state.started),
                "读取计划任务参数",
                || unsafe { exec.Arguments(&mut arguments) },
            )?;
            if arguments.len().saturating_mul(2) > MAX_TASK_ARGUMENT_BYTES {
                return Err(format!(
                    "计划任务 {task_path} 的操作参数超过扫描上限，扫描不完整。"
                ));
            }
            let arguments = arguments.to_string();
            if arguments.len() > MAX_TASK_ARGUMENT_BYTES {
                return Err(format!(
                    "计划任务 {task_path} 的操作参数超过扫描上限，扫描不完整。"
                ));
            }
            state.action_count += 1;
            if state.action_count > MAX_TASK_ENUMERATION_ACTIONS {
                return Err(format!(
                    "计划任务执行操作超过 {MAX_TASK_ENUMERATION_ACTIONS} 项扫描上限，扫描不完整。"
                ));
            }
            state.text_bytes = state
                .text_bytes
                .saturating_add(executable_path.len())
                .saturating_add(arguments.len());
            if state.text_bytes > MAX_TASK_ENUMERATION_TEXT_BYTES {
                return Err("计划任务路径和操作文本超过扫描内存上限，扫描不完整。".to_owned());
            }
            exec_actions.push(ScheduledTaskExecAction {
                executable_path,
                arguments,
            });
        }
        if !exec_actions.is_empty() {
            result.push(ScheduledTaskExecActions {
                task_path,
                actions: exec_actions,
            });
        }
    }

    let folders = checked_com_call(
        cancel,
        Some(state.started),
        "读取计划任务子目录集合",
        || unsafe { folder.GetFolders(TASK_ENUM_HIDDEN.0) },
    )?;
    let folder_count = checked_com_call(
        cancel,
        Some(state.started),
        "读取计划任务子目录数量",
        || unsafe { folders.Count() },
    )?;
    let folder_count = usize::try_from(folder_count)
        .map_err(|_| "计划任务子目录集合返回无效数量，扫描不完整。".to_owned())?;
    if folder_count > MAX_TASK_ENUMERATION_FOLDERS.saturating_sub(state.folder_count) {
        return Err(format!(
            "计划任务子目录超过 {MAX_TASK_ENUMERATION_FOLDERS} 个扫描上限，扫描不完整。"
        ));
    }
    for index in 1..=folder_count {
        check_task_enumeration_state(cancel, state.started)?;
        let index = i32::try_from(index)
            .map_err(|_| "计划任务目录索引超出支持范围，扫描不完整。".to_owned())?;
        let child = checked_com_call(
            cancel,
            Some(state.started),
            "读取计划任务子目录",
            || unsafe { folders.get_Item(task_index_variant(index)) },
        )?;
        enumerate_task_folder(&child, depth + 1, cancel, state, result)?;
    }
    Ok(())
}

fn task_index_variant(index: i32) -> windows::Win32::System::Com::VARIANT {
    use windows::Win32::System::Com::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { lVal: index },
            }),
        },
    }
}

fn check_task_enumeration_state(cancel: &AtomicBool, started: Instant) -> Result<(), String> {
    check_task_scheduler_state(cancel, Some(started))
}

fn check_task_scheduler_state(
    cancel: &AtomicBool,
    deadline: Option<Instant>,
) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err(if deadline.is_some() {
            "计划任务读取已取消；结果不完整。".to_owned()
        } else {
            "计划任务操作已取消；未修改任务。".to_owned()
        });
    }
    if deadline.is_some_and(|started| started.elapsed() >= TASK_ENUMERATION_TIMEOUT) {
        return Err("读取计划任务超过 20 秒软时限；结果不完整。".to_owned());
    }
    Ok(())
}

fn checked_com_call<T>(
    cancel: &AtomicBool,
    deadline: Option<Instant>,
    description: &str,
    call: impl FnOnce() -> windows::core::Result<T>,
) -> Result<T, String> {
    check_task_scheduler_state(cancel, deadline)?;
    let value = call().map_err(|error| format!("{description}失败：{error}"))?;
    check_task_scheduler_state(cancel, deadline)?;
    Ok(value)
}

pub(super) fn disable_task(
    folder_path: &str,
    task_name: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let session = connect_to_local_service(cancel)?;
    let folder = get_task_folder(&session.service, folder_path)?;
    let task_name = windows::core::BSTR::from(task_name);
    let task = unsafe { folder.GetTask(&task_name) }
        .map_err(|error| format!("打开计划任务失败：{error}"))?;
    if cancel.load(Ordering::Acquire) {
        return Err("计划任务操作已取消；未修改任务。".to_owned());
    }
    unsafe { task.SetEnabled(windows::Win32::Foundation::VARIANT_FALSE) }
        .map_err(|error| format!("禁用计划任务失败：{error}"))?;
    let enabled = unsafe { task.Enabled() }
        .map_err(|error| format!("禁用请求已提交，但复读任务状态失败；当前状态未知：{error}"))?;
    if enabled != windows::Win32::Foundation::VARIANT_FALSE {
        return Err("任务计划程序未确认任务已禁用。".to_owned());
    }
    Ok(())
}

pub(super) fn task_exists(path: &str) -> Result<bool, String> {
    use windows::Win32::System::TaskScheduler::TASK_ENUM_HIDDEN;

    let (folder_path, _task_name) = split_task_path(path)?;
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let session = connect_to_local_service(&cancel)?;
    let folder = get_task_folder(&session.service, &folder_path)?;
    let tasks = checked_com_call(
        &cancel,
        Some(started),
        "枚举目标目录计划任务",
        || unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0) },
    )
    .map_err(|error| format!("无法确认 {path} 是否存在：{error}"))?;
    let count = checked_com_call(
        &cancel,
        Some(started),
        "读取目标目录计划任务数量",
        || unsafe { tasks.Count() },
    )
    .map_err(|error| format!("无法确认 {path} 是否存在：{error}"))?;
    let count = usize::try_from(count)
        .map_err(|_| format!("计划任务集合返回无效数量；无法确认 {path} 是否存在。"))?;
    if count > MAX_TASK_ENUMERATION_TASKS {
        return Err(format!(
            "任务目录超过 {MAX_TASK_ENUMERATION_TASKS} 项扫描上限；无法确认 {path} 是否存在。"
        ));
    }

    for index in 1..=count {
        check_task_enumeration_state(&cancel, started)
            .map_err(|error| format!("无法确认 {path} 是否存在：{error}"))?;
        let index = i32::try_from(index)
            .map_err(|_| format!("计划任务索引超出支持范围；无法确认 {path} 是否存在。"))?;
        let task = checked_com_call(
            &cancel,
            Some(started),
            "读取目标目录计划任务项",
            || unsafe { tasks.get_Item(task_index_variant(index)) },
        )
        .map_err(|error| format!("无法确认 {path} 是否存在：{error}"))?;
        let candidate =
            checked_com_call(&cancel, Some(started), "读取计划任务路径", || unsafe {
                task.Path()
            })
            .map_err(|error| format!("无法确认 {path} 是否存在：{error}"))?;
        if candidate.to_string().eq_ignore_ascii_case(path) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn read_task_enabled(path: &str) -> Result<bool, String> {
    use windows::Win32::System::TaskScheduler::IRegisteredTask;

    let (folder_path, task_name) = split_task_path(path)?;
    let cancel = AtomicBool::new(false);
    let session = connect_to_local_service(&cancel)?;
    let folder = get_task_folder(&session.service, &folder_path)?;
    let task_name = windows::core::BSTR::from(task_name);
    let task: IRegisteredTask = checked_com_call(&cancel, None, "打开计划任务", || unsafe {
        folder.GetTask(&task_name)
    })
    .map_err(|error| format!("读取计划任务 {path} 失败：{error}"))?;
    let enabled = checked_com_call(&cancel, None, "读取计划任务启用状态", || unsafe {
        task.Enabled()
    })
    .map_err(|error| format!("读取计划任务 {path} 的启用状态失败：{error}"))?;
    Ok(enabled != windows::Win32::Foundation::VARIANT_FALSE)
}

pub(super) fn read_task_xml(
    path: &str,
    cancel: &AtomicBool,
    maximum_bytes: usize,
) -> Result<Vec<u8>, String> {
    let (folder_path, task_name) = split_uninstall_task_path(path)?;
    let started = Instant::now();
    let session = connect_to_local_service_with_deadline(cancel, Some(started))?;
    let folder = checked_com_call(
        cancel,
        Some(started),
        "打开计划任务备份目录",
        || unsafe {
            session
                .service
                .GetFolder(&windows::core::BSTR::from(folder_path.as_str()))
        },
    )?;
    let task_name = windows::core::BSTR::from(task_name);
    let task = checked_com_call(
        cancel,
        Some(started),
        "打开计划任务备份目标",
        || unsafe { folder.GetTask(&task_name) },
    )?;
    let xml = checked_com_call(cancel, Some(started), "读取计划任务 XML", || unsafe {
        task.Xml()
    })?;
    if xml.is_empty() {
        return Err("计划任务 XML 为空，拒绝生成备份。".to_owned());
    }
    let byte_length = xml
        .len()
        .checked_mul(2)
        .and_then(|length| length.checked_add(2))
        .ok_or_else(|| "计划任务 XML 大小溢出。".to_owned())?;
    if byte_length > maximum_bytes {
        return Err(format!(
            "计划任务 XML 超过 {} MiB 备份上限。",
            maximum_bytes / (1024 * 1024)
        ));
    }
    let mut bytes = Vec::with_capacity(byte_length);
    bytes.extend_from_slice(&[0xff, 0xfe]);
    for unit in xml.as_wide() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    Ok(bytes)
}

pub(super) fn register_system_task_xml(path: &str, xml: &str) -> Result<(), String> {
    use windows::Win32::System::TaskScheduler::{
        TASK_CREATE_OR_UPDATE, TASK_LOGON_SERVICE_ACCOUNT,
    };

    register_task_xml_with_flags(
        path,
        xml,
        TASK_LOGON_SERVICE_ACCOUNT,
        TASK_CREATE_OR_UPDATE.0,
        true,
    )
}

pub(super) fn register_task_xml(
    path: &str,
    xml: &str,
    logon_type: windows::Win32::System::TaskScheduler::TASK_LOGON_TYPE,
) -> Result<(), String> {
    use windows::Win32::System::TaskScheduler::TASK_CREATE;

    register_task_xml_with_flags(path, xml, logon_type, TASK_CREATE.0, false)
}

fn register_task_xml_with_flags(
    path: &str,
    xml: &str,
    logon_type: windows::Win32::System::TaskScheduler::TASK_LOGON_TYPE,
    creation_flags: i32,
    expect_enabled_system_task: bool,
) -> Result<(), String> {
    use windows::Win32::System::TaskScheduler::TASK_LOGON_SERVICE_ACCOUNT;

    if xml.is_empty() || xml.len() > 4 * 1024 * 1024 {
        return Err("计划任务定义为空或超过 4 MiB 注册上限。".to_owned());
    }
    let (folder_path, task_name) = split_uninstall_task_path(path)?;
    let cancel = AtomicBool::new(false);
    let session = connect_to_local_service(&cancel)?;
    let folder = get_task_folder(&session.service, &folder_path)?;
    let task_name = windows::core::BSTR::from(task_name);
    let xml = windows::core::BSTR::from(xml);
    let empty = windows::Win32::System::Com::VARIANT::default();
    let description = if expect_enabled_system_task {
        "注册 SYSTEM 计划任务"
    } else {
        "还原计划任务"
    };
    let task = checked_com_call(&cancel, None, description, || unsafe {
        folder.RegisterTask(
            &task_name,
            &xml,
            creation_flags,
            empty.clone(),
            empty.clone(),
            logon_type,
            empty,
        )
    })?;

    let registered_path = checked_com_call(&cancel, None, "复读已注册任务路径", || unsafe {
        task.Path()
    })?;
    if !registered_path.to_string().eq_ignore_ascii_case(path) {
        return Err(format!(
            "计划任务已提交，但复读路径 {} 与目标 {path} 不一致；请检查任务状态。",
            registered_path
        ));
    }
    let definition = checked_com_call(&cancel, None, "复读已注册任务定义", || unsafe {
        task.Definition()
    })?;
    let principal = checked_com_call(&cancel, None, "复读已注册任务主体", || unsafe {
        definition.Principal()
    })?;
    let mut actual_logon_type = Default::default();
    checked_com_call(&cancel, None, "复读已注册任务登录类型", || unsafe {
        principal.LogonType(&mut actual_logon_type)
    })?;
    if actual_logon_type != logon_type {
        return Err(format!(
            "计划任务 {path} 已提交，但复读登录类型与快照不一致；请检查任务状态。"
        ));
    }

    if expect_enabled_system_task {
        if logon_type != TASK_LOGON_SERVICE_ACCOUNT {
            return Err(format!("计划任务 {path} 的登录类型不是服务账户。"));
        }
        let enabled = checked_com_call(&cancel, None, "复读已注册任务状态", || unsafe {
            task.Enabled()
        })?;
        if enabled == windows::Win32::Foundation::VARIANT_FALSE {
            return Err(format!(
                "计划任务 {path} 已注册，但复读结果显示任务处于禁用状态。"
            ));
        }
        let mut user_id = windows::core::BSTR::new();
        checked_com_call(&cancel, None, "复读已注册任务账户", || unsafe {
            principal.UserId(&mut user_id)
        })?;
        let normalized_user_id = user_id.to_string();
        if !["S-1-5-18", "SYSTEM", "NT AUTHORITY\\SYSTEM"]
            .iter()
            .any(|expected| normalized_user_id.eq_ignore_ascii_case(expected))
        {
            return Err(format!(
                "计划任务 {path} 已注册，但复读账户为 {normalized_user_id:?}，不是 Local System。"
            ));
        }
    }
    Ok(())
}

pub(super) fn set_task_enabled(path: &str, enabled: bool) -> Result<(), String> {
    use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
    use windows::Win32::System::TaskScheduler::IRegisteredTask;

    let (folder_path, task_name) = split_task_path(path)?;
    let cancel = AtomicBool::new(false);
    let session = connect_to_local_service(&cancel)?;
    let folder = get_task_folder(&session.service, &folder_path)?;
    let task_name = windows::core::BSTR::from(task_name);
    let task: IRegisteredTask = unsafe { folder.GetTask(&task_name) }
        .map_err(|error| format!("打开待修改计划任务 {path} 失败：{error}"))?;
    if cancel.load(Ordering::Acquire) {
        return Err("计划任务操作已取消；未修改任务。".to_owned());
    }
    let requested = if enabled { VARIANT_TRUE } else { VARIANT_FALSE };
    unsafe { task.SetEnabled(requested) }
        .map_err(|error| format!("设置计划任务 {path} 启用状态失败：{error}"))?;
    let actual = unsafe { task.Enabled() }.map_err(|error| {
        format!("计划任务 {path} 的启用请求已提交，但复读失败；当前状态未知：{error}")
    })?;
    if actual != requested {
        return Err(format!(
            "计划任务 {path} 的启用请求已提交，但复读状态与目标不一致；当前状态未知。"
        ));
    }
    Ok(())
}

pub(super) fn run_validated_scheduled_cleanup_task(
    path: &str,
    expected_command: &str,
) -> Result<(), String> {
    use windows::core::{ComInterface, BSTR};
    use windows::Win32::Foundation::VARIANT_TRUE;
    use windows::Win32::System::Com::VARIANT;
    use windows::Win32::System::TaskScheduler::{
        IExecAction, TASK_ACTION_EXEC, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_HIGHEST,
    };

    if expected_command.trim().is_empty() {
        return Err("计划清理任务缺少已验证的 Rust 命令。".to_owned());
    }
    let (folder_path, task_name) = split_uninstall_task_path(path)?;
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let session = connect_to_local_service_with_deadline(&cancel, Some(started))?;
    let folder = checked_com_call(
        &cancel,
        Some(started),
        "打开计划清理任务目录",
        || unsafe { session.service.GetFolder(&BSTR::from(folder_path.as_str())) },
    )?;
    let task = checked_com_call(
        &cancel,
        Some(started),
        "重新打开计划清理任务",
        || unsafe { folder.GetTask(&BSTR::from(task_name.as_str())) },
    )?;
    let actual_path = checked_com_call(
        &cancel,
        Some(started),
        "复核计划清理任务路径",
        || unsafe { task.Path() },
    )?;
    if !actual_path.to_string().eq_ignore_ascii_case(path) {
        return Err("计划清理任务路径在复核期间发生变化，拒绝运行。".to_owned());
    }

    let enabled = checked_com_call(
        &cancel,
        Some(started),
        "复核计划清理任务启用状态",
        || unsafe { task.Enabled() },
    )?;
    if enabled != VARIANT_TRUE {
        return Err("计划清理任务当前未启用，拒绝立即运行。".to_owned());
    }

    let definition = checked_com_call(
        &cancel,
        Some(started),
        "复核计划清理任务定义",
        || unsafe { task.Definition() },
    )?;
    let actions = checked_com_call(
        &cancel,
        Some(started),
        "复核计划清理任务操作集合",
        || unsafe { definition.Actions() },
    )?;
    let action_count = checked_com_call(
        &cancel,
        Some(started),
        "复核计划清理任务操作数量",
        || unsafe {
            let mut count = 0;
            actions.Count(&mut count).map(|()| count)
        },
    )?;
    if action_count != 1 {
        return Err("计划清理任务必须恰好包含一个操作，拒绝运行。".to_owned());
    }
    let action = checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务操作",
        || unsafe { actions.get_Item(1) },
    )?;
    let action_type = checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务操作类型",
        || unsafe {
            let mut action_type = Default::default();
            action.Type(&mut action_type).map(|()| action_type)
        },
    )?;
    if action_type != TASK_ACTION_EXEC {
        return Err("计划清理任务包含非 Exec 操作，拒绝运行。".to_owned());
    }
    let exec: IExecAction = action
        .cast()
        .map_err(|error| format!("无法确认计划清理任务 Exec 操作：{error}"))?;
    let mut executable_path = BSTR::new();
    checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务程序路径",
        || unsafe { exec.Path(&mut executable_path) },
    )?;
    if executable_path.is_empty() || executable_path.len().saturating_mul(2) > MAX_TASK_PATH_BYTES {
        return Err("计划清理任务程序路径为空或超过验证上限，拒绝运行。".to_owned());
    }
    let executable_path = executable_path.to_string();
    if executable_path.len() > MAX_TASK_PATH_BYTES {
        return Err("计划清理任务程序路径超过验证上限，拒绝运行。".to_owned());
    }
    let mut arguments = BSTR::new();
    checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务参数",
        || unsafe { exec.Arguments(&mut arguments) },
    )?;
    if arguments.len().saturating_mul(2) > MAX_TASK_ARGUMENT_BYTES {
        return Err("计划清理任务参数超过验证上限，拒绝运行。".to_owned());
    }
    let arguments = arguments.to_string();
    if arguments.len() > MAX_TASK_ARGUMENT_BYTES {
        return Err("计划清理任务参数超过验证上限，拒绝运行。".to_owned());
    }
    let mut working_directory = BSTR::new();
    checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务工作目录",
        || unsafe { exec.WorkingDirectory(&mut working_directory) },
    )?;
    if !working_directory.is_empty() {
        return Err("计划清理任务工作目录不是空值，拒绝运行。".to_owned());
    }
    let mut actual_command =
        super::scheduled_cleanup_task::quote_windows_argument(&executable_path);
    if !arguments.is_empty() {
        actual_command.push(' ');
        actual_command.push_str(&arguments);
    }
    if !actual_command.eq_ignore_ascii_case(expected_command.trim()) {
        return Err("计划清理任务命令在复核期间发生变化，拒绝运行。".to_owned());
    }

    let principal = checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务主体",
        || unsafe { definition.Principal() },
    )?;
    let mut user_id = BSTR::new();
    checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务账户",
        || unsafe { principal.UserId(&mut user_id) },
    )?;
    let user_id = user_id.to_string();
    let current_user_sid = current_process_user_sid()?;
    let task_user_sid = resolve_account_sid(&user_id)?;
    if !task_user_sid.eq_ignore_ascii_case(&current_user_sid) {
        return Err("计划清理任务账户与当前进程用户 SID 不匹配，拒绝运行。".to_owned());
    }
    let mut logon_type = Default::default();
    checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务登录类型",
        || unsafe { principal.LogonType(&mut logon_type) },
    )?;
    if logon_type != TASK_LOGON_INTERACTIVE_TOKEN {
        return Err("计划清理任务登录类型不是 InteractiveToken，拒绝运行。".to_owned());
    }
    let mut run_level = Default::default();
    checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务运行级别",
        || unsafe { principal.RunLevel(&mut run_level) },
    )?;
    if run_level != TASK_RUNLEVEL_HIGHEST {
        return Err("计划清理任务运行级别不是 HighestAvailable，拒绝运行。".to_owned());
    }

    let settings = checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务设置",
        || unsafe { definition.Settings() },
    )?;
    let allow_demand_start = checked_com_call(
        &cancel,
        Some(started),
        "读取计划清理任务手动启动设置",
        || unsafe {
            let mut value = Default::default();
            settings.AllowDemandStart(&mut value).map(|()| value)
        },
    )?;
    if allow_demand_start != VARIANT_TRUE {
        return Err("计划清理任务不允许手动启动，拒绝运行。".to_owned());
    }

    // Check the soft deadline before the side effect. Do not reinterpret a
    // successful Run response as a timeout afterward: the task may already be
    // running, and reporting failure could prompt a duplicate invocation.
    check_task_scheduler_state(&cancel, Some(started))?;
    let _running_task = unsafe { task.Run(VARIANT::default()) }
        .map_err(|error| format!("立即运行计划清理任务失败：{error}"))?;
    Ok(())
}

fn current_process_user_sid() -> Result<String, String> {
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = windows::Win32::Foundation::HANDLE::default();
    if !unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.as_bool() {
        return Err("读取当前进程用户令牌失败。".to_owned());
    }
    let _token = TaskSchedulerToken(token);
    let mut required_bytes = 0u32;
    unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut required_bytes) };
    if required_bytes == 0 || required_bytes > 64 * 1024 {
        return Err("当前进程用户令牌信息无效。".to_owned());
    }
    let word_count = (required_bytes as usize).div_ceil(std::mem::size_of::<usize>());
    let mut buffer = vec![0usize; word_count];
    let mut returned_bytes = required_bytes;
    if !unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            required_bytes,
            &mut returned_bytes,
        )
    }
    .as_bool()
    {
        return Err("读取当前进程用户 SID 失败。".to_owned());
    }
    if returned_bytes < std::mem::size_of::<TOKEN_USER>() as u32 {
        return Err("当前进程用户令牌数据不完整。".to_owned());
    }
    let token_user = unsafe { &*(buffer.as_ptr().cast::<TOKEN_USER>()) };
    if token_user.User.Sid.0.is_null() {
        return Err("当前进程令牌未提供用户 SID。".to_owned());
    }
    sid_pointer_to_string(token_user.User.Sid)
}

fn resolve_account_sid(user_id: &str) -> Result<String, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER, PSID};
    use windows::Win32::Security::Authorization::ConvertStringSidToSidW;
    use windows::Win32::Security::{LookupAccountNameW, SID_NAME_USE};

    if user_id.is_empty() || user_id.encode_utf16().count() > 32_768 {
        return Err("计划清理任务主体缺少有效 UserId。".to_owned());
    }
    let user_id_wide = user_id.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    if user_id.to_ascii_uppercase().starts_with("S-") {
        let mut sid = PSID::default();
        if !unsafe { ConvertStringSidToSidW(PCWSTR::from_raw(user_id_wide.as_ptr()), &mut sid) }
            .as_bool()
            || sid.0.is_null()
        {
            return Err("计划清理任务 UserId 不是有效 SID。".to_owned());
        }
        let _sid = TaskSchedulerLocalSid(sid);
        return sid_pointer_to_string(sid);
    }

    let mut sid_bytes = 0u32;
    let mut domain_chars = 0u32;
    let mut account_type = SID_NAME_USE::default();
    let first_result = unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            PCWSTR::from_raw(user_id_wide.as_ptr()),
            PSID::default(),
            &mut sid_bytes,
            PWSTR::null(),
            &mut domain_chars,
            &mut account_type,
        )
    };
    if first_result.as_bool() || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return Err("无法解析计划清理任务 UserId 的 SID。".to_owned());
    }
    if sid_bytes == 0 || sid_bytes > 4096 || domain_chars > 32_768 {
        return Err("计划清理任务 UserId 的 SID 信息超过解析上限。".to_owned());
    }
    let word_count = (sid_bytes as usize).div_ceil(std::mem::size_of::<usize>());
    let mut sid_buffer = vec![0usize; word_count];
    let mut domain_buffer = vec![0u16; domain_chars.max(1) as usize];
    let resolved = unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            PCWSTR::from_raw(user_id_wide.as_ptr()),
            PSID(sid_buffer.as_mut_ptr().cast()),
            &mut sid_bytes,
            PWSTR::from_raw(domain_buffer.as_mut_ptr()),
            &mut domain_chars,
            &mut account_type,
        )
    };
    if !resolved.as_bool() {
        return Err("解析计划清理任务 UserId 的 SID 失败。".to_owned());
    }
    sid_pointer_to_string(PSID(sid_buffer.as_mut_ptr().cast()))
}

fn sid_pointer_to_string(sid: windows::Win32::Foundation::PSID) -> Result<String, String> {
    use windows::core::PWSTR;
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;

    if sid.0.is_null() {
        return Err("SID 指针为空。".to_owned());
    }
    let mut sid_string = PWSTR::null();
    if !unsafe { ConvertSidToStringSidW(sid, &mut sid_string) }.as_bool() || sid_string.is_null() {
        return Err("将用户 SID 转为规范字符串失败。".to_owned());
    }
    let _sid_string = TaskSchedulerLocalString(sid_string);
    unsafe { sid_string.to_string() }.map_err(|_| "用户 SID 字符串编码无效。".to_owned())
}

struct TaskSchedulerToken(windows::Win32::Foundation::HANDLE);

impl Drop for TaskSchedulerToken {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

struct TaskSchedulerLocalString(windows::core::PWSTR);

impl Drop for TaskSchedulerLocalString {
    fn drop(&mut self) {
        use windows::Win32::Foundation::HLOCAL;
        let _ = unsafe { windows::Win32::System::Memory::LocalFree(HLOCAL(self.0 .0 as isize)) };
    }
}

struct TaskSchedulerLocalSid(windows::Win32::Foundation::PSID);

impl Drop for TaskSchedulerLocalSid {
    fn drop(&mut self) {
        use windows::Win32::Foundation::HLOCAL;
        let _ = unsafe { windows::Win32::System::Memory::LocalFree(HLOCAL(self.0 .0 as isize)) };
    }
}

pub(super) fn delete_task_path(path: &str) -> Result<(), String> {
    let (folder_path, task_name) = split_uninstall_task_path(path)?;
    let cancel = AtomicBool::new(false);
    delete_task(&folder_path, &task_name, &cancel)
}

fn split_uninstall_task_path(path: &str) -> Result<(String, String), String> {
    if !path.starts_with('\\') || path.len() < 2 || path.len() > 1024 {
        return Err("计划任务路径格式无效。".to_owned());
    }
    let mut segments = path[1..].split('\\').collect::<Vec<_>>();
    if segments.iter().any(|segment| {
        segment.is_empty()
            || *segment == "."
            || *segment == ".."
            || segment.chars().any(char::is_control)
    }) {
        return Err("计划任务路径包含无效目录段。".to_owned());
    }
    let task_name = segments
        .pop()
        .ok_or_else(|| "计划任务路径缺少任务名称。".to_owned())?;
    let folder_path = if segments.is_empty() {
        "\\".to_owned()
    } else {
        format!("\\{}", segments.join("\\"))
    };
    Ok((folder_path, task_name.to_owned()))
}

fn split_task_path(path: &str) -> Result<(String, String), String> {
    if !path.starts_with('\\')
        || path.len() < 2
        || path.len() > 513
        || !path[1..].bytes().all(is_task_path_byte)
    {
        return Err("计划任务路径格式无效。".to_owned());
    }
    let mut segments = path[1..].split('\\').collect::<Vec<_>>();
    if segments.iter().any(|segment| {
        segment.is_empty() || *segment == "." || *segment == ".." || segment.trim().is_empty()
    }) {
        return Err("计划任务路径包含无效目录段。".to_owned());
    }
    let task_name = segments
        .pop()
        .ok_or_else(|| "计划任务路径缺少任务名称。".to_owned())?;
    let folder_path = if segments.is_empty() {
        "\\".to_owned()
    } else {
        format!("\\{}", segments.join("\\"))
    };
    Ok((folder_path, task_name.to_owned()))
}

fn is_task_path_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_ .()-\\".contains(&byte)
}

pub(super) fn delete_task(
    folder_path: &str,
    task_name: &str,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let session = connect_to_local_service(cancel)?;
    let folder = get_task_folder(&session.service, folder_path)?;
    // Re-open the exact task immediately before deletion so a stale scan result
    // cannot silently turn into a successful no-op.
    let task_name = windows::core::BSTR::from(task_name);
    let task = unsafe { folder.GetTask(&task_name) }
        .map_err(|error| format!("打开待删除计划任务失败：{error}"))?;
    drop(task);
    if cancel.load(Ordering::Acquire) {
        return Err("计划任务操作已取消；未修改任务。".to_owned());
    }
    unsafe { folder.DeleteTask(&task_name, 0) }
        .map_err(|error| format!("删除计划任务失败：{error}"))
}

fn connect_to_local_service(cancel: &AtomicBool) -> Result<TaskSchedulerSession, String> {
    connect_to_local_service_with_deadline(cancel, None)
}

fn connect_to_local_service_with_deadline(
    cancel: &AtomicBool,
    deadline: Option<Instant>,
) -> Result<TaskSchedulerSession, String> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::TaskScheduler::ITaskService;

    check_task_scheduler_state(cancel, deadline)?;
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化计划任务 COM 环境失败：{error}"))?;
    let apartment = ComApartment;
    check_task_scheduler_state(cancel, deadline)?;
    let service: ITaskService = checked_com_call(
        cancel,
        deadline,
        "创建 Task Scheduler 服务接口",
        || unsafe { CoCreateInstance(&TASK_SCHEDULER_CLSID, None, CLSCTX_INPROC_SERVER) },
    )?;
    let empty = windows::Win32::System::Com::VARIANT::default();
    checked_com_call(
        cancel,
        deadline,
        "连接本机 Task Scheduler 服务",
        || unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) },
    )?;
    Ok(TaskSchedulerSession {
        service,
        _apartment: apartment,
    })
}

fn get_task_folder(
    service: &windows::Win32::System::TaskScheduler::ITaskService,
    path: &str,
) -> Result<windows::Win32::System::TaskScheduler::ITaskFolder, String> {
    let normalized = path.replace('/', "\\");
    let folder_path = if normalized == "\\" {
        normalized
    } else {
        normalized.trim_end_matches('\\').to_owned()
    };
    let folder_path = windows::core::BSTR::from(folder_path);
    unsafe { service.GetFolder(&folder_path) }
        .map_err(|error| format!("打开计划任务目录失败：{error}"))
}

struct ComApartment;

struct TaskSchedulerSession {
    // Keep the COM service before the apartment guard so its interface is
    // released before CoUninitialize runs.
    service: windows::Win32::System::TaskScheduler::ITaskService,
    _apartment: ComApartment,
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}
