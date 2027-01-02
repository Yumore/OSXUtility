use app_core::kudu_config::{resolve_settings_for_locale, KuduSettingsProvider};
use app_core::kudu_schedule::{
    due_schedule_occurrence, parse_rfc3339_epoch_millis, schedule_waiting_reason,
    validate_schedule_list, KuduLocalDateTime, KuduScheduleAuthorization,
    KuduScheduleCompletionStatus, KuduScheduleConditions, KuduScheduleEntry,
    KuduScheduleEnvironment, KuduScheduleMissedRunPolicy, KuduScheduleRunStatus,
    KuduScheduleRunTrigger, KuduScheduleRuntime, KuduScheduleRuntimeProvider, KuduScheduleStore,
    KuduScheduleWaitingReason,
};
use serde_json::{from_value, to_value, Value};
use std::collections::{BTreeMap, VecDeque};
#[cfg(windows)]
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Kudu schedules are persisted in Kudu's local settings, not registered as Windows tasks.
pub struct WindowsKuduScheduleStore {
    settings: Arc<dyn KuduSettingsProvider>,
}

impl WindowsKuduScheduleStore {
    pub fn new(settings: Arc<dyn KuduSettingsProvider>) -> Self {
        Self { settings }
    }

    fn read_current(&self) -> Result<Vec<KuduScheduleEntry>, String> {
        load_schedules(self.settings.as_ref())
    }
}

impl KuduScheduleStore for WindowsKuduScheduleStore {
    fn list(&self) -> Result<Vec<KuduScheduleEntry>, String> {
        let _guard = schedule_store_lock()
            .lock()
            .map_err(|_| "Kudu 计划存储锁已损坏。".to_owned())?;
        self.read_current()
    }

    fn save(&self, entries: &[KuduScheduleEntry]) -> Result<Vec<KuduScheduleEntry>, String> {
        validate_schedule_list(entries)?;
        let _guard = schedule_store_lock()
            .lock()
            .map_err(|_| "Kudu 计划存储锁已损坏。".to_owned())?;
        let current = self.read_current()?;
        let normalized = normalize_user_save(&current, entries, utc_now_iso());
        validate_schedule_list(&normalized)?;
        self.write_schedules(&normalized)
    }

    fn update_entry(
        &self,
        schedule_id: &str,
        expected_definition: &str,
        update: &mut dyn FnMut(&mut KuduScheduleEntry) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let _guard = schedule_store_lock()
            .lock()
            .map_err(|_| "Kudu 计划存储锁已损坏。".to_owned())?;
        let mut entries = self.read_current()?;
        let Some(entry) = entries.iter_mut().find(|entry| entry.id == schedule_id) else {
            return Ok(false);
        };
        if entry.definition()? != expected_definition || !update(entry)? {
            return Ok(false);
        }
        validate_schedule_list(&entries)?;
        self.write_schedules(&entries)?;
        Ok(true)
    }
}

impl WindowsKuduScheduleStore {
    fn write_schedules(
        &self,
        entries: &[KuduScheduleEntry],
    ) -> Result<Vec<KuduScheduleEntry>, String> {
        let serialized =
            to_value(entries).map_err(|error| format!("序列化 Kudu 计划失败：{error}"))?;
        let updated = self.settings.update_setting("schedules", serialized)?;
        let persisted =
            schedules_from_config(Some(updated), self.settings.system_locale().as_deref())?;
        if persisted.as_slice() != entries {
            return Err("Kudu 计划写入后与请求内容不一致。".to_owned());
        }
        Ok(persisted)
    }
}

fn schedule_store_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn normalize_user_save(
    current: &[KuduScheduleEntry],
    requested: &[KuduScheduleEntry],
    now: String,
) -> Vec<KuduScheduleEntry> {
    requested
        .iter()
        .cloned()
        .map(|mut entry| {
            if let Some(previous) = current.iter().find(|item| item.id == entry.id) {
                let changed = previous.definition().ok() != entry.definition().ok();
                entry.last_run_at = previous.last_run_at.clone();
                entry.last_run_status = previous.last_run_status;
                entry.last_due_at = if changed {
                    Some(now.clone())
                } else {
                    previous.last_due_at.clone()
                };
            }
            entry
        })
        .collect()
}

fn load_schedules(settings: &dyn KuduSettingsProvider) -> Result<Vec<KuduScheduleEntry>, String> {
    schedules_from_config(settings.read_config()?, settings.system_locale().as_deref())
}

fn schedules_from_config(
    config: Option<Value>,
    locale: Option<&str>,
) -> Result<Vec<KuduScheduleEntry>, String> {
    let settings = resolve_settings_for_locale(config, locale)?;
    let value = settings
        .get("schedules")
        .cloned()
        .ok_or_else(|| "Kudu 计划列表字段缺失。".to_owned())?;
    let entries: Vec<KuduScheduleEntry> =
        from_value(value).map_err(|error| format!("解析 Kudu 计划列表失败：{error}"))?;
    validate_schedule_list(&entries)?;
    Ok(entries)
}

const SCHEDULER_INTERVAL: Duration = Duration::from_secs(60);
const INITIAL_CHECK_DELAY: Duration = Duration::from_secs(5);
const ACK_TIMEOUT: Duration = Duration::from_secs(15);
const ORPHAN_GRACE: Duration = Duration::from_secs(10 * 60);

pub trait KuduScheduleClock: Send + Sync {
    fn local_now(&self) -> KuduLocalDateTime;
    fn utc_now_epoch_millis(&self) -> i64;
    fn local_to_utc_epoch_millis(&self, value: KuduLocalDateTime) -> Option<i64>;
    fn utc_to_local(&self, epoch_millis: i64) -> Option<KuduLocalDateTime>;
    fn format_utc(&self, epoch_millis: i64) -> String;
}

pub trait KuduScheduleEnvironmentProvider: Send + Sync {
    fn sample(&self, conditions: &KuduScheduleConditions) -> KuduScheduleEnvironment;
    fn main_work_in_flight(&self) -> bool;
    fn main_work_generation(&self) -> u64;
}

#[derive(Clone, Debug)]
struct ActiveScheduleRun {
    schedule_id: String,
    run_id: String,
    definition: String,
    acked: bool,
    authorized: bool,
    ack_deadline: Instant,
    previous_due_at: Option<String>,
    orphaned_at: Option<Instant>,
    orphaned_work_generation: u64,
}

#[derive(Default)]
struct RuntimeState {
    values: BTreeMap<String, KuduScheduleRuntime>,
    active: Option<ActiveScheduleRun>,
    pending: BTreeMap<String, String>,
    manual: BTreeMap<String, String>,
    triggers: VecDeque<KuduScheduleRunTrigger>,
    last_error: Option<String>,
}

struct WorkerControl {
    stopped: Mutex<bool>,
    generation: AtomicU64,
    wake: Condvar,
}

impl Default for WorkerControl {
    fn default() -> Self {
        Self {
            stopped: Mutex::new(true),
            generation: AtomicU64::new(0),
            wake: Condvar::new(),
        }
    }
}

/// In-process scheduler matching Kudu's background scheduler. It stores the claimed occurrence
/// before publishing a trigger, so restarting the app cannot replay a destructive run.
pub struct WindowsKuduScheduleRuntimeProvider {
    store: Arc<dyn KuduScheduleStore>,
    clock: Arc<dyn KuduScheduleClock>,
    environment: Arc<dyn KuduScheduleEnvironmentProvider>,
    state: Mutex<RuntimeState>,
    evaluating: Mutex<()>,
    lifecycle: Mutex<()>,
    worker: Arc<WorkerControl>,
}

/// Reads the same Windows conditions as Kudu's main-process scheduler. The two callbacks bridge
/// the UI's task runner so schedules serialize with manual and non-schedule maintenance work.
pub struct WindowsKuduScheduleEnvironment {
    game_mode: Arc<dyn app_core::kudu_game_mode::KuduGameModeProvider>,
    main_work_in_flight: Arc<dyn Fn() -> bool + Send + Sync>,
    main_work_generation: Arc<dyn Fn() -> u64 + Send + Sync>,
}

impl WindowsKuduScheduleEnvironment {
    pub fn new(
        game_mode: Arc<dyn app_core::kudu_game_mode::KuduGameModeProvider>,
        main_work_in_flight: Arc<dyn Fn() -> bool + Send + Sync>,
        main_work_generation: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> Self {
        Self {
            game_mode,
            main_work_in_flight,
            main_work_generation,
        }
    }
}

impl KuduScheduleEnvironmentProvider for WindowsKuduScheduleEnvironment {
    fn sample(&self, conditions: &KuduScheduleConditions) -> KuduScheduleEnvironment {
        let game_mode = if conditions.pause_for_game_mode != Some(false) {
            self.game_mode
                .status()
                .ok()
                .map(|status| status.active || status.pending_restore)
        } else {
            Some(false)
        };
        KuduScheduleEnvironment {
            idle_seconds: conditions
                .idle_minutes
                .filter(|minutes| *minutes > 0)
                .and_then(|_| system_idle_seconds()),
            on_battery: (conditions.ac_only == Some(true))
                .then(get_on_battery)
                .flatten(),
            game_mode,
            free_percent: conditions
                .free_below_percent
                .filter(|percent| *percent > 0)
                .and_then(|_| home_volume_free_percent()),
        }
    }

    fn main_work_in_flight(&self) -> bool {
        (self.main_work_in_flight)()
    }

    fn main_work_generation(&self) -> u64 {
        (self.main_work_generation)()
    }
}

#[cfg(windows)]
fn system_idle_seconds() -> Option<u64> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    unsafe {
        let mut last_input = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            ..Default::default()
        };
        if !GetLastInputInfo(&mut last_input).as_bool() {
            return None;
        }
        Some(u64::from(GetTickCount().wrapping_sub(last_input.dwTime)) / 1000)
    }
}

#[cfg(not(windows))]
fn system_idle_seconds() -> Option<u64> {
    None
}

#[cfg(windows)]
fn get_on_battery() -> Option<bool> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    unsafe {
        let mut power = SYSTEM_POWER_STATUS::default();
        if !GetSystemPowerStatus(&mut power).as_bool() {
            return None;
        }
        match power.ACLineStatus {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }
}

#[cfg(not(windows))]
fn get_on_battery() -> Option<bool> {
    None
}

#[cfg(windows)]
fn home_volume_free_percent() -> Option<u8> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let home = std::env::var_os("USERPROFILE")?;
    let wide = std::path::PathBuf::from(home)
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut available = 0_u64;
    let mut total = 0_u64;
    let mut free = 0_u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR::from_raw(wide.as_ptr()),
            Some(&mut available),
            Some(&mut total),
            Some(&mut free),
        )
    };
    if !ok.as_bool() || total == 0 || available > total {
        return None;
    }
    Some((available.saturating_mul(100) / total).min(100) as u8)
}

#[cfg(not(windows))]
fn home_volume_free_percent() -> Option<u8> {
    None
}

impl WindowsKuduScheduleRuntimeProvider {
    pub fn new(
        store: Arc<dyn KuduScheduleStore>,
        clock: Arc<dyn KuduScheduleClock>,
        environment: Arc<dyn KuduScheduleEnvironmentProvider>,
    ) -> Self {
        Self {
            store,
            clock,
            environment,
            state: Mutex::new(RuntimeState::default()),
            evaluating: Mutex::new(()),
            lifecycle: Mutex::new(()),
            worker: Arc::new(WorkerControl::default()),
        }
    }

    /// Keeps other UI operations serialized while a scheduled run is dispatched or orphaned.
    /// A poisoned state lock fails closed so the host cannot start overlapping maintenance.
    pub fn has_active_run(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.active.is_some())
            .unwrap_or(true)
    }

    /// Starts the persistent one-minute scheduler loop. Call once from the application host;
    /// `stop` wakes the worker because scheduling is entirely in this process.
    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        let generation = {
            let mut stopped = self
                .worker
                .stopped
                .lock()
                .map_err(|_| "Kudu 调度线程状态锁已损坏。".to_owned())?;
            if !*stopped {
                return Ok(());
            }
            *stopped = false;
            self.worker.generation.fetch_add(1, Ordering::SeqCst) + 1
        };
        let provider = Arc::downgrade(self);
        let worker = Arc::clone(&self.worker);
        thread::Builder::new()
            .name("kudu-schedule-runtime".to_owned())
            .spawn(move || {
                if wait_for_stop(&worker, generation, INITIAL_CHECK_DELAY) {
                    return;
                }
                loop {
                    if worker.generation.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    let Some(provider) = provider.upgrade() else {
                        return;
                    };
                    if let Err(error) = provider.check_now() {
                        if let Ok(mut state) = provider.state.lock() {
                            state.last_error = Some(error);
                        }
                    }
                    let next_delay = provider.worker_interval();
                    drop(provider);
                    if wait_for_stop(&worker, generation, next_delay) {
                        return;
                    }
                }
            })
            .map_err(|error| {
                if self.worker.generation.load(Ordering::SeqCst) == generation {
                    if let Ok(mut stopped) = self.worker.stopped.lock() {
                        *stopped = true;
                    }
                }
                format!("启动 Kudu 计划调度器失败：{error}")
            })?;
        Ok(())
    }

    /// Runs one scheduler pass synchronously; exposed for host wake-up and deterministic tests.
    pub fn check_now(&self) -> Result<(), String> {
        let _evaluation = self
            .evaluating
            .lock()
            .map_err(|_| "Kudu 计划评估锁已损坏。".to_owned())?;
        let now_local = self.clock.local_now();
        let now_epoch = self.clock.utc_now_epoch_millis();
        let now_utc = self.clock.format_utc(now_epoch);
        self.settle_or_ack_timeout()?;
        let entries = self.store.list()?;

        let known_ids = entries
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            state.values.retain(|id, _| known_ids.contains(id.as_str()));
            state
                .pending
                .retain(|id, _| known_ids.contains(id.as_str()));
            state.manual.retain(|id, _| known_ids.contains(id.as_str()));
            state.last_error = None;
        }

        for entry in entries {
            if !entry.enabled {
                if let Ok(mut state) = self.state.lock() {
                    state.manual.remove(&entry.id);
                    state.pending.remove(&entry.id);
                }
                self.set_runtime(&entry, Some(KuduScheduleWaitingReason::Disabled), false)?;
                continue;
            }
            if self.is_active_id(&entry.id)? {
                continue;
            }
            if self.has_active_run() {
                self.set_runtime(&entry, Some(KuduScheduleWaitingReason::Busy), false)?;
                let definition = entry.definition()?;
                self.state
                    .lock()
                    .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
                    .pending
                    .insert(entry.id.clone(), definition);
                continue;
            }

            let definition = entry.definition()?;
            if let Ok(mut state) = self.state.lock() {
                if state
                    .manual
                    .get(&entry.id)
                    .is_some_and(|queued| queued != &definition)
                {
                    state.manual.remove(&entry.id);
                }
            }
            let is_manual = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
                .manual
                .get(&entry.id)
                .is_some_and(|queued| queued == &definition);
            let waiting_for_run =
                self.runtime_reason(&entry.id)? == Some(KuduScheduleWaitingReason::Busy);
            let occurrence = if is_manual {
                None
            } else {
                self.due_occurrence(&entry, now_local, now_epoch, waiting_for_run)?
            };
            if occurrence.is_none() && !is_manual {
                self.finish_expired_pending(&entry, &definition, now_utc.clone())?;
                self.state
                    .lock()
                    .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
                    .pending
                    .remove(&entry.id);
                self.set_runtime(&entry, None, false)?;
                continue;
            }

            let reason = self.condition_reason(&entry, false, now_local);
            if let Some(reason) = reason {
                self.set_runtime(&entry, Some(reason), false)?;
                if occurrence.is_some() {
                    self.state
                        .lock()
                        .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
                        .pending
                        .insert(entry.id.clone(), definition);
                }
                continue;
            }

            let due_epoch = match occurrence {
                Some(due) => self.clock.local_to_utc_epoch_millis(due),
                None => Some(now_epoch),
            }
            .ok_or_else(|| "无法将计划本地时间转换为系统时间。".to_owned())?;
            let due_iso = self.clock.format_utc(due_epoch);
            let run_id = new_run_id()?;
            if !self.store.claim_occurrence(&entry, &due_iso)? {
                continue;
            }
            self.dispatch(entry, run_id, !is_manual)?;
        }
        Ok(())
    }

    /// The UI host calls this on its event loop and executes the returned work items.
    pub fn take_pending_triggers(&self) -> Result<Vec<KuduScheduleRunTrigger>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
        Ok(state.triggers.drain(..).collect())
    }

    /// Called when the UI host or its workflow runner disappears. Unacknowledged work is rolled
    /// back for retry; acknowledged work is marked failed and held until tracked work settles.
    pub fn interrupt_run(&self, schedule_id: &str, run_id: &str) -> Result<(), String> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "Kudu 计划生命周期锁已损坏。".to_owned())?;
        let active = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            let Some(active) = state.active.as_mut() else {
                return Ok(());
            };
            if active.schedule_id != schedule_id
                || active.run_id != run_id
                || active.orphaned_at.is_some()
            {
                return Ok(());
            }
            if !active.acked {
                let active = state.active.take().expect("active run was checked");
                state.triggers.retain(|trigger| {
                    trigger.schedule_id != active.schedule_id || trigger.run_id != active.run_id
                });
                Some((active, false))
            } else {
                active.orphaned_at = Some(Instant::now());
                active.orphaned_work_generation = self.environment.main_work_generation();
                Some((active.clone(), true))
            }
        };
        let Some((active, acknowledged)) = active else {
            return Ok(());
        };
        let entries = self.store.list()?;
        let Some(entry) = entries.iter().find(|entry| entry.id == schedule_id) else {
            return Ok(());
        };
        if acknowledged {
            self.update_run_history(
                entry,
                KuduScheduleRunStatus::Failed,
                self.clock.utc_now_epoch_millis(),
            )?;
            self.set_runtime(entry, Some(KuduScheduleWaitingReason::Interrupted), false)?;
        } else {
            self.restore_occurrence(entry, &active.previous_due_at, &active.definition)?;
            self.set_runtime(entry, Some(KuduScheduleWaitingReason::Unavailable), false)?;
        }
        Ok(())
    }

    /// Stop admitting new occurrences without interrupting an acknowledged worker.
    pub fn pause_dispatch(&self) -> Result<(), String> {
        {
            let mut stopped = self
                .worker
                .stopped
                .lock()
                .map_err(|_| "Kudu 调度线程状态锁已损坏。".to_owned())?;
            *stopped = true;
            self.worker.generation.fetch_add(1, Ordering::SeqCst);
            self.worker.wake.notify_all();
        }
        Ok(())
    }

    pub fn stop(&self) -> Result<(), String> {
        self.pause_dispatch()?;
        let _evaluation = self
            .evaluating
            .lock()
            .map_err(|_| "Kudu 计划评估锁已损坏。".to_owned())?;
        let active = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
            .active
            .as_ref()
            .map(|active| (active.schedule_id.clone(), active.run_id.clone()));
        if let Some((schedule_id, run_id)) = active {
            self.interrupt_run(&schedule_id, &run_id)?;
        }
        Ok(())
    }

    fn due_occurrence(
        &self,
        entry: &KuduScheduleEntry,
        now_local: KuduLocalDateTime,
        now_epoch: i64,
        waiting_for_run: bool,
    ) -> Result<Option<KuduLocalDateTime>, String> {
        let Some(due) = due_schedule_occurrence(entry, now_local, None, None, waiting_for_run)
        else {
            return Ok(None);
        };
        let Some(due_epoch) = self.clock.local_to_utc_epoch_millis(due) else {
            return Err("无法转换计划执行时间。".to_owned());
        };
        if let Some(created) = parse_rfc3339_epoch_millis(&entry.created_at) {
            if due_epoch < created {
                return Ok(None);
            }
        }
        let consumed = entry
            .last_due_at
            .as_deref()
            .and_then(parse_rfc3339_epoch_millis)
            .into_iter()
            .chain(
                entry
                    .last_run_at
                    .as_deref()
                    .and_then(parse_rfc3339_epoch_millis),
            )
            .max();
        if consumed.is_some_and(|consumed| due_epoch <= consumed) {
            return Ok(None);
        }
        if entry.missed_run.unwrap_or_default() != KuduScheduleMissedRunPolicy::Once
            && !waiting_for_run
            && now_epoch.saturating_sub(due_epoch) > 2 * 60_000
        {
            return Ok(None);
        }
        Ok(Some(due))
    }

    fn condition_reason(
        &self,
        entry: &KuduScheduleEntry,
        between_steps: bool,
        now_local: KuduLocalDateTime,
    ) -> Option<KuduScheduleWaitingReason> {
        let mut conditions = entry.conditions.clone().unwrap_or_default();
        if between_steps {
            conditions.free_below_percent = None;
            conditions.window_start = None;
            conditions.window_end = None;
        }
        if !between_steps && self.environment.main_work_in_flight() {
            return Some(KuduScheduleWaitingReason::Busy);
        }
        let environment = self.environment.sample(&conditions);
        schedule_waiting_reason(
            &conditions,
            environment,
            u16::from(now_local.hour) * 60 + u16::from(now_local.minute),
        )
    }

    fn dispatch(
        &self,
        entry: KuduScheduleEntry,
        run_id: String,
        scheduled: bool,
    ) -> Result<(), String> {
        let trigger = KuduScheduleRunTrigger {
            schedule_id: entry.id.clone(),
            run_id: run_id.clone(),
            schedule_name: entry.name.clone(),
            scheduled,
            tasks: entry.tasks.clone(),
            auto_apply: entry.auto_apply,
            cleaner_subcategories: entry.cleaner_subcategories.clone(),
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
        if state.active.is_some() {
            return Err("另一个 Kudu 计划正在运行。".to_owned());
        }
        state.active = Some(ActiveScheduleRun {
            schedule_id: entry.id.clone(),
            run_id,
            definition: entry.definition()?,
            acked: false,
            authorized: false,
            ack_deadline: Instant::now() + ACK_TIMEOUT,
            previous_due_at: entry.last_due_at.clone(),
            orphaned_at: None,
            orphaned_work_generation: 0,
        });
        state.triggers.push_back(trigger);
        state.pending.remove(&entry.id);
        // Manual intent is retained until the first authorized step, matching Kudu's retry rule.
        state.values.insert(
            entry.id.clone(),
            runtime_value(
                &entry.id,
                None,
                true,
                self.clock.utc_now_epoch_millis(),
                self.clock.as_ref(),
            ),
        );
        Ok(())
    }

    fn settle_or_ack_timeout(&self) -> Result<(), String> {
        let active = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
            .active
            .clone();
        let Some(active) = active else {
            return Ok(());
        };
        if let Some(orphaned_at) = active.orphaned_at {
            let work_in_flight = self.environment.main_work_in_flight();
            let work_completed =
                self.environment.main_work_generation() != active.orphaned_work_generation;
            if !work_in_flight && (work_completed || orphaned_at.elapsed() >= ORPHAN_GRACE) {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
                if state.active.as_ref().is_some_and(|current| {
                    current.schedule_id == active.schedule_id && current.run_id == active.run_id
                }) {
                    state.active = None;
                }
            }
            return Ok(());
        }
        if active.acked || Instant::now() < active.ack_deadline {
            return Ok(());
        }
        let active = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            let timed_out = state.active.as_ref().is_some_and(|current| {
                current.schedule_id == active.schedule_id
                    && current.run_id == active.run_id
                    && !current.acked
                    && Instant::now() >= current.ack_deadline
            });
            if !timed_out {
                return Ok(());
            }
            let timed_out = state.active.take().expect("timed-out run was checked");
            state.triggers.retain(|trigger| {
                trigger.schedule_id != timed_out.schedule_id || trigger.run_id != timed_out.run_id
            });
            timed_out
        };
        let entries = self.store.list()?;
        let Some(entry) = entries.iter().find(|entry| entry.id == active.schedule_id) else {
            return Ok(());
        };
        self.restore_occurrence(entry, &active.previous_due_at, &active.definition)?;
        self.set_runtime(entry, Some(KuduScheduleWaitingReason::Unavailable), false)?;
        Ok(())
    }

    fn restore_occurrence(
        &self,
        entry: &KuduScheduleEntry,
        previous_due_at: &Option<String>,
        definition: &str,
    ) -> Result<(), String> {
        let previous_due_at = previous_due_at.clone();
        let mut update = move |current: &mut KuduScheduleEntry| {
            current.last_due_at = previous_due_at.clone();
            Ok(true)
        };
        self.store
            .update_entry(&entry.id, definition, &mut update)
            .map(|_| ())
    }

    fn update_run_history(
        &self,
        entry: &KuduScheduleEntry,
        status: KuduScheduleRunStatus,
        now_epoch: i64,
    ) -> Result<(), String> {
        let definition = entry.definition()?;
        let timestamp = self.clock.format_utc(now_epoch);
        let mut update = move |current: &mut KuduScheduleEntry| {
            current.last_run_at = Some(timestamp.clone());
            current.last_run_status = status;
            Ok(true)
        };
        self.store
            .update_entry(&entry.id, &definition, &mut update)
            .map(|_| ())
    }

    fn finish_expired_pending(
        &self,
        entry: &KuduScheduleEntry,
        definition: &str,
        now_utc: String,
    ) -> Result<(), String> {
        let pending = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
            .pending
            .get(&entry.id)
            .is_some_and(|queued| queued == definition);
        if pending && entry.missed_run.unwrap_or_default() == KuduScheduleMissedRunPolicy::Skip {
            let definition = definition.to_owned();
            let mut update = move |current: &mut KuduScheduleEntry| {
                current.last_run_at = Some(now_utc.clone());
                current.last_run_status = KuduScheduleRunStatus::Skipped;
                Ok(true)
            };
            self.store
                .update_entry(&entry.id, &definition, &mut update)?;
        }
        Ok(())
    }

    fn set_runtime(
        &self,
        entry: &KuduScheduleEntry,
        reason: Option<KuduScheduleWaitingReason>,
        running: bool,
    ) -> Result<(), String> {
        self.state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
            .values
            .insert(
                entry.id.clone(),
                runtime_value(
                    &entry.id,
                    reason,
                    running,
                    self.clock.utc_now_epoch_millis(),
                    self.clock.as_ref(),
                ),
            );
        Ok(())
    }

    fn runtime_reason(
        &self,
        schedule_id: &str,
    ) -> Result<Option<KuduScheduleWaitingReason>, String> {
        Ok(self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
            .values
            .get(schedule_id)
            .and_then(|runtime| runtime.reason))
    }

    fn is_active_id(&self, schedule_id: &str) -> Result<bool, String> {
        Ok(self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
            .active
            .as_ref()
            .is_some_and(|active| active.schedule_id == schedule_id))
    }

    fn worker_interval(&self) -> Duration {
        let awaiting_ack = self
            .state
            .lock()
            .ok()
            .and_then(|state| state.active.as_ref().map(|active| !active.acked))
            .unwrap_or(false);
        if awaiting_ack {
            Duration::from_secs(1)
        } else {
            SCHEDULER_INTERVAL
        }
    }
}

impl KuduScheduleRuntimeProvider for WindowsKuduScheduleRuntimeProvider {
    fn runtime(&self) -> Result<Vec<KuduScheduleRuntime>, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
        if let Some(error) = &state.last_error {
            return Err(error.clone());
        }
        Ok(state.values.values().cloned().collect())
    }

    fn run_now(&self, schedule_id: &str) -> Result<Option<KuduScheduleRuntime>, String> {
        let entry = self
            .store
            .list()?
            .into_iter()
            .find(|entry| entry.id == schedule_id && entry.enabled)
            .ok_or_else(|| "请先启用此计划，再请求立即运行。".to_owned())?;
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            if state.active.is_some() {
                return Err("另一个计划任务正在运行。".to_owned());
            }
            let definition = entry.definition()?;
            if state.manual.get(schedule_id) == Some(&definition) {
                state.manual.remove(schedule_id);
                return Ok(state.values.get(schedule_id).cloned());
            }
            state.manual.insert(schedule_id.to_owned(), definition);
        }
        self.check_now()?;
        Ok(self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
            .values
            .get(schedule_id)
            .cloned())
    }

    fn take_pending_triggers(&self) -> Result<Vec<KuduScheduleRunTrigger>, String> {
        WindowsKuduScheduleRuntimeProvider::take_pending_triggers(self)
    }

    fn acknowledge(&self, schedule_id: &str, run_id: &str) -> Result<bool, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
        let Some(active) = state.active.as_mut() else {
            return Ok(false);
        };
        if active.schedule_id != schedule_id
            || active.run_id != run_id
            || active.orphaned_at.is_some()
        {
            return Ok(false);
        }
        active.acked = true;
        Ok(true)
    }

    fn authorize_step(
        &self,
        schedule_id: &str,
        run_id: &str,
    ) -> Result<KuduScheduleAuthorization, String> {
        let (snapshot, active_definition, between_steps) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            let Some(active) = state.active.as_mut() else {
                return Ok(KuduScheduleAuthorization {
                    allowed: false,
                    reason: Some(KuduScheduleWaitingReason::Unavailable),
                });
            };
            if active.schedule_id != schedule_id
                || active.run_id != run_id
                || active.orphaned_at.is_some()
            {
                return Ok(KuduScheduleAuthorization {
                    allowed: false,
                    reason: Some(KuduScheduleWaitingReason::Unavailable),
                });
            }
            active.acked = true;
            let between_steps = active.authorized;
            active.authorized = true;
            (
                active.schedule_id.clone(),
                active.definition.clone(),
                between_steps,
            )
        };
        let entry = self
            .store
            .list()?
            .into_iter()
            .find(|entry| entry.id == snapshot);
        let reason = match entry.as_ref() {
            None => Some(KuduScheduleWaitingReason::Disabled),
            Some(entry) if !entry.enabled => Some(KuduScheduleWaitingReason::Disabled),
            Some(entry) => {
                if entry.definition()? != active_definition {
                    Some(KuduScheduleWaitingReason::Changed)
                } else if self.environment.main_work_in_flight() && !between_steps {
                    Some(KuduScheduleWaitingReason::Busy)
                } else {
                    self.condition_reason(entry, between_steps, self.clock.local_now())
                }
            }
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
        if state.active.as_ref().map_or(true, |active| {
            active.run_id != run_id || active.orphaned_at.is_some()
        }) {
            return Ok(KuduScheduleAuthorization {
                allowed: false,
                reason: Some(KuduScheduleWaitingReason::Unavailable),
            });
        }
        if reason.is_none() {
            state.manual.remove(schedule_id);
        }
        if entry.is_some() {
            state.values.insert(
                schedule_id.to_owned(),
                runtime_value(
                    schedule_id,
                    reason,
                    reason.is_none(),
                    self.clock.utc_now_epoch_millis(),
                    self.clock.as_ref(),
                ),
            );
        }
        Ok(KuduScheduleAuthorization {
            allowed: reason.is_none(),
            reason,
        })
    }

    fn complete(
        &self,
        schedule_id: &str,
        run_id: &str,
        status: KuduScheduleCompletionStatus,
    ) -> Result<(), String> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "Kudu 计划生命周期锁已损坏。".to_owned())?;
        let active = {
            let state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            state
                .active
                .as_ref()
                .filter(|active| {
                    active.schedule_id == schedule_id
                        && active.run_id == run_id
                        && active.orphaned_at.is_none()
                })
                .cloned()
        };
        let Some(active) = active else {
            return Ok(());
        };
        let Some(entry) = self
            .store
            .list()?
            .into_iter()
            .find(|entry| entry.id == schedule_id)
        else {
            self.state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
                .active = None;
            return Ok(());
        };
        let definition = entry.definition()?;
        if definition != active.definition {
            self.release_active_run(run_id)?;
            self.set_runtime(&entry, Some(KuduScheduleWaitingReason::Changed), false)?;
            return Ok(());
        }
        let reason = self.runtime_reason(schedule_id)?;
        let now = self.clock.utc_now_epoch_millis();
        let restore_due = status == KuduScheduleCompletionStatus::Deferred
            && entry.missed_run.unwrap_or_default() == KuduScheduleMissedRunPolicy::Once
            && active.definition == definition;
        let previous_due_at = active.previous_due_at.clone();
        let current_definition = definition.clone();
        let completed_at = self.clock.format_utc(now);
        let mut update = move |current: &mut KuduScheduleEntry| {
            if restore_due {
                current.last_due_at = previous_due_at.clone();
            } else {
                current.last_run_at = Some(completed_at.clone());
                current.last_run_status = match status {
                    KuduScheduleCompletionStatus::Success => KuduScheduleRunStatus::Success,
                    KuduScheduleCompletionStatus::Partial => KuduScheduleRunStatus::Partial,
                    KuduScheduleCompletionStatus::Failed => KuduScheduleRunStatus::Failed,
                    KuduScheduleCompletionStatus::Skipped
                    | KuduScheduleCompletionStatus::Deferred => KuduScheduleRunStatus::Skipped,
                };
            }
            Ok(true)
        };
        if !self
            .store
            .update_entry(schedule_id, &current_definition, &mut update)?
        {
            self.release_active_run(run_id)?;
            if let Some(current) = self
                .store
                .list()?
                .into_iter()
                .find(|entry| entry.id == schedule_id)
            {
                self.set_runtime(&current, Some(KuduScheduleWaitingReason::Changed), false)?;
            }
            return Ok(());
        }
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            if status != KuduScheduleCompletionStatus::Deferred {
                state.manual.remove(schedule_id);
            }
            if state
                .active
                .as_ref()
                .is_some_and(|current| current.run_id == run_id)
            {
                state.active = None;
            }
        }
        self.set_runtime(&entry, reason, false)
    }
}

impl WindowsKuduScheduleRuntimeProvider {
    fn release_active_run(&self, run_id: &str) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
        if state
            .active
            .as_ref()
            .is_some_and(|active| active.run_id == run_id)
        {
            state.active = None;
        }
        Ok(())
    }
}

fn wait_for_stop(control: &WorkerControl, generation: u64, duration: Duration) -> bool {
    let Ok(stopped) = control.stopped.lock() else {
        return true;
    };
    if *stopped || control.generation.load(Ordering::SeqCst) != generation {
        return true;
    }
    control
        .wake
        .wait_timeout(stopped, duration)
        .map(|(stopped, _)| *stopped || control.generation.load(Ordering::SeqCst) != generation)
        .unwrap_or(true)
}

fn runtime_value(
    id: &str,
    reason: Option<KuduScheduleWaitingReason>,
    running: bool,
    now_epoch: i64,
    clock: &dyn KuduScheduleClock,
) -> KuduScheduleRuntime {
    KuduScheduleRuntime {
        id: id.to_owned(),
        reason,
        running,
        evaluated_at: clock.format_utc(now_epoch),
        next_evaluation_at: clock.format_utc(now_epoch.saturating_add(60_000)),
    }
}

fn new_run_id() -> Result<String, String> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|error| format!("生成计划运行编号失败：{error}"))?;
    let random = random
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    Ok(format!(
        "schedule-run-{}-{}-{random}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

fn utc_now_iso() -> String {
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    format_epoch_iso(epoch)
}

fn format_epoch_iso(epoch_millis: i64) -> String {
    let seconds = epoch_millis.div_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        second_of_day / 3_600,
        second_of_day % 3_600 / 60,
        second_of_day % 60,
        epoch_millis.rem_euclid(1000)
    )
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduScheduleClock;

impl KuduScheduleClock for WindowsKuduScheduleClock {
    fn local_now(&self) -> KuduLocalDateTime {
        #[cfg(windows)]
        {
            let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            KuduLocalDateTime {
                year: i32::from(now.wYear),
                month: now.wMonth as u8,
                day: now.wDay as u8,
                hour: now.wHour as u8,
                minute: now.wMinute as u8,
            }
        }
        #[cfg(not(windows))]
        {
            self.utc_to_local(self.utc_now_epoch_millis())
                .unwrap_or(KuduLocalDateTime {
                    year: 1970,
                    month: 1,
                    day: 1,
                    hour: 0,
                    minute: 0,
                })
        }
    }

    fn utc_now_epoch_millis(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    }

    fn local_to_utc_epoch_millis(&self, value: KuduLocalDateTime) -> Option<i64> {
        #[cfg(windows)]
        {
            if value.validate().is_err() || !(1601..=u16::MAX as i32).contains(&value.year) {
                return None;
            }
            let local = WindowsSystemTime::from_local(value);
            let mut utc = WindowsSystemTime::default();
            if unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) } == 0 {
                return None;
            }
            system_time_to_epoch_millis(utc)
        }
        #[cfg(not(windows))]
        {
            Some(value.minute_index().saturating_mul(60_000))
        }
    }

    fn utc_to_local(&self, epoch_millis: i64) -> Option<KuduLocalDateTime> {
        #[cfg(windows)]
        {
            let utc = WindowsSystemTime::from_epoch_millis(epoch_millis)?;
            let mut local = WindowsSystemTime::default();
            if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } == 0 {
                return None;
            }
            local.to_local()
        }
        #[cfg(not(windows))]
        {
            let minute = epoch_millis.div_euclid(60_000);
            let (year, month, day, hour, minute) = civil_from_minute(minute);
            Some(KuduLocalDateTime {
                year,
                month,
                day,
                hour,
                minute,
            })
        }
    }

    fn format_utc(&self, epoch_millis: i64) -> String {
        format_epoch_iso(epoch_millis)
    }
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WindowsSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[cfg(windows)]
impl WindowsSystemTime {
    fn from_local(value: KuduLocalDateTime) -> Self {
        Self {
            year: value.year as u16,
            month: u16::from(value.month),
            day: u16::from(value.day),
            hour: u16::from(value.hour),
            minute: u16::from(value.minute),
            ..Default::default()
        }
    }

    fn from_epoch_millis(epoch_millis: i64) -> Option<Self> {
        let seconds = epoch_millis.div_euclid(1000);
        let days = seconds.div_euclid(86_400);
        let second_of_day = seconds.rem_euclid(86_400);
        let (year, month, day) = windows_civil_from_days(days);
        if !(1601..=u16::MAX as i32).contains(&year) {
            return None;
        }
        Some(Self {
            year: year as u16,
            month: u16::from(month),
            day: u16::from(day),
            hour: (second_of_day / 3_600) as u16,
            minute: (second_of_day % 3_600 / 60) as u16,
            second: (second_of_day % 60) as u16,
            milliseconds: epoch_millis.rem_euclid(1000) as u16,
            ..Default::default()
        })
    }

    fn to_local(self) -> Option<KuduLocalDateTime> {
        let value = KuduLocalDateTime {
            year: i32::from(self.year),
            month: self.month as u8,
            day: self.day as u8,
            hour: self.hour as u8,
            minute: self.minute as u8,
        };
        value.validate().ok().map(|_| value)
    }
}

#[cfg(windows)]
fn system_time_to_epoch_millis(value: WindowsSystemTime) -> Option<i64> {
    let local = KuduLocalDateTime {
        year: i32::from(value.year),
        month: value.month as u8,
        day: value.day as u8,
        hour: value.hour as u8,
        minute: value.minute as u8,
    };
    local.validate().ok()?;
    if value.second > 59 || value.milliseconds > 999 {
        return None;
    }
    Some(
        windows_days_from_civil(local.year, local.month, local.day) * 86_400_000
            + i64::from(local.hour) * 3_600_000
            + i64::from(local.minute) * 60_000
            + i64::from(value.second) * 1000
            + i64::from(value.milliseconds),
    )
}

#[cfg(windows)]
fn windows_days_from_civil(year: i32, month: u8, day: u8) -> i64 {
    let year = year - (month <= 2) as i32;
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i32::from(month);
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + i32::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    i64::from(era * 146_097 + day_of_era - 719_468)
}

#[cfg(windows)]
fn windows_civil_from_days(days: i64) -> (i32, u8, u8) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (year as i32, month as u8, day as u8)
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn TzSpecificLocalTimeToSystemTime(
        time_zone_information: *const c_void,
        local_time: *const WindowsSystemTime,
        universal_time: *mut WindowsSystemTime,
    ) -> i32;
    fn SystemTimeToTzSpecificLocalTime(
        time_zone_information: *const c_void,
        universal_time: *const WindowsSystemTime,
        local_time: *mut WindowsSystemTime,
    ) -> i32;
}

#[cfg(not(windows))]
fn civil_from_minute(value: i64) -> (i32, u8, u8, u8, u8) {
    let days = value.div_euclid(1440);
    let minute = value.rem_euclid(1440);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (
        year as i32,
        month as u8,
        day as u8,
        (minute / 60) as u8,
        (minute % 60) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::{
        schedules_from_config, KuduScheduleClock, KuduScheduleEnvironmentProvider,
        WindowsKuduScheduleRuntimeProvider, WindowsKuduScheduleStore,
    };
    use app_core::kudu_config::KuduSettingsProvider;
    use app_core::kudu_schedule::{
        parse_rfc3339_epoch_millis, validate_schedule_list, KuduLocalDateTime,
        KuduScheduleCompletionStatus, KuduScheduleConditions, KuduScheduleEntry,
        KuduScheduleEnvironment, KuduScheduleFrequency, KuduScheduleMissedRunPolicy,
        KuduScheduleRunStatus, KuduScheduleRuntimeProvider, KuduScheduleStore,
        KuduScheduleTaskType, KuduScheduleWaitingReason,
    };
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct MemorySettingsStore {
        config: Mutex<Option<Value>>,
    }

    impl KuduSettingsProvider for MemorySettingsStore {
        fn system_locale(&self) -> Option<String> {
            Some("zh-CN".to_owned())
        }

        fn read_config(&self) -> Result<Option<Value>, String> {
            Ok(self.config.lock().unwrap().clone())
        }

        fn write_config(&self, config: &Value) -> Result<(), String> {
            *self.config.lock().unwrap() = Some(config.clone());
            Ok(())
        }
    }

    fn sample() -> KuduScheduleEntry {
        KuduScheduleEntry {
            id: "schedule-1".to_owned(),
            name: "每周清理".to_owned(),
            enabled: true,
            frequency: KuduScheduleFrequency::Weekly,
            day: 1,
            hour: 9,
            minute: 30,
            tasks: vec![KuduScheduleTaskType::CleanerSystem],
            auto_apply: false,
            last_run_at: None,
            last_run_status: KuduScheduleRunStatus::Never,
            created_at: "2026-01-01T00:00:00.000Z".to_owned(),
            conditions: None,
            missed_run: None,
            cleaner_subcategories: None,
            last_due_at: None,
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn saves_and_reads_schedule_definitions_in_kudu_settings_without_touching_other_fields() {
        let settings = Arc::new(MemorySettingsStore {
            config: Mutex::new(Some(json!({
                "machineId": "machine-1",
                "onboardingComplete": true,
                "windowState": null,
                "settings": {
                    "cloud": { "apiKey": "v1:enc:opaque" },
                    "unknown": { "keep": true },
                    "schedules": []
                }
            }))),
        });
        let store = WindowsKuduScheduleStore::new(settings.clone());
        assert!(store.list().unwrap().is_empty());
        let saved = store.save(&[sample()]).unwrap();
        assert_eq!(saved, [sample()]);
        assert_eq!(store.list().unwrap(), [sample()]);
        let config = settings.read_config().unwrap().unwrap();
        assert_eq!(config["machineId"], "machine-1");
        assert_eq!(config["settings"]["cloud"]["apiKey"], "v1:enc:opaque");
        assert_eq!(config["settings"]["unknown"]["keep"], true);
        assert_eq!(
            config["settings"]["schedules"][0]["tasks"][0],
            "cleaner:system"
        );
    }

    #[test]
    fn rejects_malformed_schedule_data_without_replacing_it_with_defaults() {
        assert!(schedules_from_config(
            Some(json!({
                "settings": { "schedules": [{ "id": "bad" }] }
            })),
            None
        )
        .is_err());
        assert!(schedules_from_config(
            Some(json!({
                "settings": { "schedules": "invalid" }
            })),
            None
        )
        .is_err());
    }

    #[test]
    fn refuses_invalid_schedule_save_before_mutating_settings() {
        let settings = Arc::new(MemorySettingsStore {
            config: Mutex::new(Some(json!({ "settings": { "schedules": [] } }))),
        });
        let store = WindowsKuduScheduleStore::new(settings.clone());
        let mut invalid = sample();
        invalid.hour = 24;
        assert!(store.save(&[invalid]).is_err());
        assert_eq!(
            settings.read_config().unwrap().unwrap()["settings"]["schedules"],
            json!([])
        );
    }

    #[test]
    fn definition_edits_reset_the_consumed_occurrence_without_erasing_run_history() {
        let settings = Arc::new(MemorySettingsStore {
            config: Mutex::new(Some(json!({ "settings": { "schedules": [] } }))),
        });
        let store = WindowsKuduScheduleStore::new(settings);
        let mut original = sample();
        original.last_run_at = Some("2026-10-23T08:00:00.000Z".to_owned());
        original.last_run_status = KuduScheduleRunStatus::Partial;
        original.last_due_at = Some("2026-10-22T09:30:00.000Z".to_owned());
        store.save(std::slice::from_ref(&original)).unwrap();

        let mut edited = original.clone();
        edited.name = "计划已调整".to_owned();
        edited.last_run_at = None;
        edited.last_run_status = KuduScheduleRunStatus::Never;
        edited.last_due_at = None;
        let saved = store.save(&[edited]).unwrap();

        assert_eq!(saved[0].last_run_at, original.last_run_at);
        assert_eq!(saved[0].last_run_status, original.last_run_status);
        assert!(parse_rfc3339_epoch_millis(saved[0].last_due_at.as_deref().unwrap()).is_some());
        assert_ne!(saved[0].last_due_at, original.last_due_at);
    }

    #[test]
    fn atomic_runtime_update_rejects_a_schedule_edited_after_dispatch_snapshot() {
        let settings = Arc::new(MemorySettingsStore {
            config: Mutex::new(Some(json!({ "settings": { "schedules": [] } }))),
        });
        let store = WindowsKuduScheduleStore::new(settings);
        let original = sample();
        store.save(std::slice::from_ref(&original)).unwrap();
        let mut edited = original.clone();
        edited.name = "新定义".to_owned();
        store.save(std::slice::from_ref(&edited)).unwrap();
        let mut update = |entry: &mut KuduScheduleEntry| {
            entry.last_due_at = Some("2026-10-23T09:30:00.000Z".to_owned());
            Ok(true)
        };
        assert!(!store
            .update_entry(&original.id, &original.definition().unwrap(), &mut update)
            .unwrap());
        assert_eq!(store.list().unwrap()[0].name, "新定义");
        assert_ne!(
            store.list().unwrap()[0].last_due_at.as_deref(),
            Some("2026-10-23T09:30:00.000Z")
        );
    }

    #[derive(Default)]
    struct MemoryScheduleStore {
        entries: Mutex<Vec<KuduScheduleEntry>>,
    }

    impl KuduScheduleStore for MemoryScheduleStore {
        fn list(&self) -> Result<Vec<KuduScheduleEntry>, String> {
            Ok(self.entries.lock().unwrap().clone())
        }

        fn save(&self, entries: &[KuduScheduleEntry]) -> Result<Vec<KuduScheduleEntry>, String> {
            validate_schedule_list(entries)?;
            *self.entries.lock().unwrap() = entries.to_vec();
            Ok(entries.to_vec())
        }
    }

    struct TestClock {
        local: Mutex<KuduLocalDateTime>,
    }

    impl KuduScheduleClock for TestClock {
        fn local_now(&self) -> KuduLocalDateTime {
            *self.local.lock().unwrap()
        }

        fn utc_now_epoch_millis(&self) -> i64 {
            self.local_now().minute_index() * 60_000
        }

        fn local_to_utc_epoch_millis(&self, local: KuduLocalDateTime) -> Option<i64> {
            Some(local.minute_index() * 60_000)
        }

        fn utc_to_local(&self, epoch_millis: i64) -> Option<KuduLocalDateTime> {
            let minute = epoch_millis.div_euclid(60_000);
            let days = minute.div_euclid(1440);
            let minute_of_day = minute.rem_euclid(1440);
            let (year, month, day) = civil_date(days);
            Some(KuduLocalDateTime {
                year,
                month,
                day,
                hour: (minute_of_day / 60) as u8,
                minute: (minute_of_day % 60) as u8,
            })
        }

        fn format_utc(&self, epoch_millis: i64) -> String {
            super::format_epoch_iso(epoch_millis)
        }
    }

    struct TestEnvironment {
        environment: Mutex<KuduScheduleEnvironment>,
        busy: Mutex<bool>,
        generation: AtomicU64,
    }

    impl Default for TestEnvironment {
        fn default() -> Self {
            Self {
                environment: Mutex::new(KuduScheduleEnvironment {
                    idle_seconds: None,
                    on_battery: None,
                    game_mode: None,
                    free_percent: None,
                }),
                busy: Mutex::new(false),
                generation: AtomicU64::new(0),
            }
        }
    }

    impl KuduScheduleEnvironmentProvider for TestEnvironment {
        fn sample(&self, _conditions: &KuduScheduleConditions) -> KuduScheduleEnvironment {
            *self.environment.lock().unwrap()
        }

        fn main_work_in_flight(&self) -> bool {
            *self.busy.lock().unwrap()
        }

        fn main_work_generation(&self) -> u64 {
            self.generation.load(Ordering::SeqCst)
        }
    }

    fn daily_schedule(id: &str, policy: KuduScheduleMissedRunPolicy) -> KuduScheduleEntry {
        KuduScheduleEntry {
            id: id.to_owned(),
            name: format!("计划 {id}"),
            enabled: true,
            frequency: KuduScheduleFrequency::Daily,
            day: 0,
            hour: 9,
            minute: 0,
            tasks: vec![KuduScheduleTaskType::CleanerSystem],
            auto_apply: false,
            last_run_at: None,
            last_run_status: KuduScheduleRunStatus::Never,
            created_at: "2026-10-22T00:00:00.000Z".to_owned(),
            conditions: None,
            missed_run: Some(policy),
            cleaner_subcategories: None,
            last_due_at: None,
            extra: BTreeMap::new(),
        }
    }

    fn scheduler(
        entries: Vec<KuduScheduleEntry>,
        now: KuduLocalDateTime,
        environment: KuduScheduleEnvironment,
    ) -> (
        Arc<WindowsKuduScheduleRuntimeProvider>,
        Arc<MemoryScheduleStore>,
        Arc<TestEnvironment>,
    ) {
        let store = Arc::new(MemoryScheduleStore {
            entries: Mutex::new(entries),
        });
        let clock = Arc::new(TestClock {
            local: Mutex::new(now),
        });
        let environment = Arc::new(TestEnvironment {
            environment: Mutex::new(environment),
            ..Default::default()
        });
        let provider = Arc::new(WindowsKuduScheduleRuntimeProvider::new(
            store.clone(),
            clock,
            environment.clone(),
        ));
        (provider, store, environment)
    }

    fn now(hour: u8, minute: u8) -> KuduLocalDateTime {
        KuduLocalDateTime {
            year: 2026,
            month: 10,
            day: 24,
            hour,
            minute,
        }
    }

    fn clear_environment() -> KuduScheduleEnvironment {
        KuduScheduleEnvironment {
            idle_seconds: Some(600),
            on_battery: Some(false),
            game_mode: Some(false),
            free_percent: Some(50),
        }
    }

    #[test]
    fn failed_conditions_keep_occurrence_waiting_and_dispatch_when_condition_clears() {
        let mut entry = daily_schedule("power", KuduScheduleMissedRunPolicy::Once);
        entry.conditions = Some(KuduScheduleConditions {
            ac_only: Some(true),
            pause_for_game_mode: Some(false),
            ..Default::default()
        });
        let mut environment = clear_environment();
        environment.on_battery = Some(true);
        let (provider, store, env) = scheduler(vec![entry.clone()], now(9, 1), environment);

        provider.check_now().unwrap();
        assert_eq!(
            provider.runtime().unwrap()[0].reason,
            Some(KuduScheduleWaitingReason::Power)
        );
        assert!(provider.take_pending_triggers().unwrap().is_empty());
        assert!(store.list().unwrap()[0].last_due_at.is_none());

        *env.environment.lock().unwrap() = clear_environment();
        provider.check_now().unwrap();
        assert_eq!(provider.take_pending_triggers().unwrap().len(), 1);
    }

    #[test]
    fn missed_skip_and_once_policies_match_the_two_minute_cutoff() {
        let (skip_provider, _, _) = scheduler(
            vec![daily_schedule("skip", KuduScheduleMissedRunPolicy::Skip)],
            now(12, 0),
            clear_environment(),
        );
        skip_provider.check_now().unwrap();
        assert!(skip_provider.take_pending_triggers().unwrap().is_empty());

        let (once_provider, _, _) = scheduler(
            vec![daily_schedule("once", KuduScheduleMissedRunPolicy::Once)],
            now(12, 0),
            clear_environment(),
        );
        once_provider.check_now().unwrap();
        let triggers = once_provider.take_pending_triggers().unwrap();
        assert_eq!(triggers.len(), 1);
        assert_eq!(triggers[0].schedule_id, "once");
    }

    #[test]
    fn only_one_due_run_is_active_and_repeated_checks_do_not_duplicate_dispatch() {
        let (provider, _, _) = scheduler(
            vec![
                daily_schedule("first", KuduScheduleMissedRunPolicy::Once),
                daily_schedule("second", KuduScheduleMissedRunPolicy::Once),
            ],
            now(9, 1),
            clear_environment(),
        );
        provider.check_now().unwrap();
        let first = provider.take_pending_triggers().unwrap();
        assert_eq!(first.len(), 1);
        assert!(provider.run_now("second").is_err());
        provider.check_now().unwrap();
        assert!(provider.take_pending_triggers().unwrap().is_empty());
        assert_eq!(
            provider
                .runtime()
                .unwrap()
                .iter()
                .find(|state| state.id == "second")
                .unwrap()
                .reason,
            Some(KuduScheduleWaitingReason::Busy)
        );
    }

    #[test]
    fn shutdown_waits_for_acknowledged_completion_without_replay() {
        let entry = daily_schedule("exit", KuduScheduleMissedRunPolicy::Once);
        let (provider, store, _) = scheduler(vec![entry], now(9, 1), clear_environment());
        provider.check_now().unwrap();
        let trigger = provider.take_pending_triggers().unwrap().remove(0);
        assert!(provider
            .acknowledge(&trigger.schedule_id, &trigger.run_id)
            .unwrap());
        provider.pause_dispatch().unwrap();
        assert!(provider.has_active_run());
        provider
            .complete(
                &trigger.schedule_id,
                &trigger.run_id,
                KuduScheduleCompletionStatus::Partial,
            )
            .unwrap();
        provider.stop().unwrap();
        assert_eq!(
            store.list().unwrap()[0].last_run_status,
            KuduScheduleRunStatus::Partial
        );
        assert!(!provider.has_active_run());
        provider.check_now().unwrap();
        assert!(provider.take_pending_triggers().unwrap().is_empty());
    }

    #[test]
    fn unacknowledged_interruption_rolls_back_but_acknowledged_work_is_not_replayed() {
        let (provider, store, env) = scheduler(
            vec![daily_schedule(
                "interrupt",
                KuduScheduleMissedRunPolicy::Once,
            )],
            now(9, 1),
            clear_environment(),
        );
        provider.check_now().unwrap();
        let first_run_id = provider
            .state
            .lock()
            .unwrap()
            .active
            .as_ref()
            .unwrap()
            .run_id
            .clone();
        provider.interrupt_run("interrupt", &first_run_id).unwrap();
        assert!(provider.take_pending_triggers().unwrap().is_empty());
        assert!(store.list().unwrap()[0].last_due_at.is_none());
        provider.check_now().unwrap();
        let retried = provider.take_pending_triggers().unwrap().remove(0);
        assert_ne!(retried.run_id, first_run_id);

        provider
            .acknowledge(&retried.schedule_id, &retried.run_id)
            .unwrap();
        *env.busy.lock().unwrap() = true;
        provider
            .interrupt_run(&retried.schedule_id, &retried.run_id)
            .unwrap();
        assert_eq!(
            store.list().unwrap()[0].last_run_status,
            KuduScheduleRunStatus::Failed
        );
        provider.check_now().unwrap();
        assert!(provider.take_pending_triggers().unwrap().is_empty());
        assert!(provider.run_now("interrupt").is_err());

        *env.busy.lock().unwrap() = false;
        env.generation.fetch_add(1, Ordering::SeqCst);
        provider.check_now().unwrap();
        assert!(provider.take_pending_triggers().unwrap().is_empty());
    }

    #[test]
    fn acknowledgement_timeout_retries_without_leaving_a_stale_trigger_queued() {
        let (provider, store, _) = scheduler(
            vec![daily_schedule(
                "ack-timeout",
                KuduScheduleMissedRunPolicy::Once,
            )],
            now(9, 1),
            clear_environment(),
        );
        provider.check_now().unwrap();
        let first_run_id = provider
            .state
            .lock()
            .unwrap()
            .active
            .as_ref()
            .unwrap()
            .run_id
            .clone();
        provider
            .state
            .lock()
            .unwrap()
            .active
            .as_mut()
            .unwrap()
            .ack_deadline = std::time::Instant::now() - std::time::Duration::from_secs(1);

        provider.check_now().unwrap();
        let triggers = provider.take_pending_triggers().unwrap();
        assert_eq!(triggers.len(), 1);
        assert_ne!(triggers[0].run_id, first_run_id);
        assert_eq!(
            store.list().unwrap()[0].last_due_at.as_deref(),
            Some("2026-10-24T09:00:00.000Z")
        );
    }

    #[test]
    fn completion_does_not_write_run_history_into_an_edited_definition() {
        let entry = daily_schedule("edited-during-run", KuduScheduleMissedRunPolicy::Once);
        let (provider, store, _) = scheduler(vec![entry], now(9, 1), clear_environment());
        provider.check_now().unwrap();
        let trigger = provider.take_pending_triggers().unwrap().remove(0);
        assert!(provider
            .acknowledge(&trigger.schedule_id, &trigger.run_id)
            .unwrap());

        {
            let mut entries = store.entries.lock().unwrap();
            entries[0].name = "由用户修改".to_owned();
            entries[0].last_run_at = Some("2026-10-20T12:00:00.000Z".to_owned());
            entries[0].last_run_status = KuduScheduleRunStatus::Partial;
        }

        provider
            .complete(
                &trigger.schedule_id,
                &trigger.run_id,
                KuduScheduleCompletionStatus::Success,
            )
            .unwrap();

        let saved = store.list().unwrap();
        assert_eq!(saved[0].name, "由用户修改");
        assert_eq!(
            saved[0].last_run_at.as_deref(),
            Some("2026-10-20T12:00:00.000Z")
        );
        assert_eq!(saved[0].last_run_status, KuduScheduleRunStatus::Partial);
        assert!(!provider.has_active_run());
        assert_eq!(
            provider.runtime().unwrap()[0].reason,
            Some(KuduScheduleWaitingReason::Changed)
        );
    }

    fn civil_date(days: i64) -> (i32, u8, u8) {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let mut year = year_of_era + era * 400;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month_prime = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
        let month = month_prime + if month_prime < 10 { 3 } else { -9 };
        year += i64::from(month <= 2);
        (year as i32, month as u8, day as u8)
    }
}
