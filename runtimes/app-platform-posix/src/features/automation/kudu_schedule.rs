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
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCHEDULER_INTERVAL: Duration = Duration::from_secs(60);
const INITIAL_CHECK_DELAY: Duration = Duration::from_secs(5);
const ACK_TIMEOUT: Duration = Duration::from_secs(15);
const ORPHAN_GRACE: Duration = Duration::from_secs(10 * 60);

/// Persists schedules in the same Kudu settings file as the POSIX host.
/// Pass the host's `PosixKuduSettingsStore` so its bounded, no-follow atomic writer is reused.
pub struct PosixKuduScheduleStore {
    settings: Arc<dyn KuduSettingsProvider>,
}

impl PosixKuduScheduleStore {
    pub fn new(settings: Arc<dyn KuduSettingsProvider>) -> Self {
        Self { settings }
    }

    fn read_current(&self) -> Result<Vec<KuduScheduleEntry>, String> {
        load_schedules(self.settings.as_ref())
    }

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

impl KuduScheduleStore for PosixKuduScheduleStore {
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
        let normalized = normalize_user_save(
            &current,
            entries,
            PosixKuduScheduleClock.format_utc(PosixKuduScheduleClock.utc_now_epoch_millis()),
        );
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

/// POSIX local-time adapter. DST gaps are rejected; folds resolve to the earlier UTC instant.
#[derive(Clone, Copy, Debug, Default)]
pub struct PosixKuduScheduleClock;

impl PosixKuduScheduleClock {
    fn local_to_utc_epoch_millis(&self, value: KuduLocalDateTime) -> Option<i64> {
        value.validate().ok()?;
        let mut candidates = BTreeSet::new();
        for is_dst in [0, 1] {
            let mut local: libc::tm = unsafe { std::mem::zeroed() };
            local.tm_year = value.year.checked_sub(1900)?;
            local.tm_mon = i32::from(value.month) - 1;
            local.tm_mday = i32::from(value.day);
            local.tm_hour = i32::from(value.hour);
            local.tm_min = i32::from(value.minute);
            local.tm_sec = 0;
            local.tm_isdst = is_dst;

            let seconds = unsafe { libc::mktime(&mut local) };
            let round_trip = local_fields_at(seconds)?;
            if round_trip != value {
                continue;
            }
            let millis = i64::try_from(seconds).ok()?.checked_mul(1_000)?;
            candidates.insert(millis);
        }
        candidates.into_iter().next()
    }

    fn utc_to_local(&self, epoch_millis: i64) -> Option<KuduLocalDateTime> {
        let seconds = libc::time_t::try_from(epoch_millis.div_euclid(1_000)).ok()?;
        local_fields_at(seconds)
    }

    pub fn local_now(&self) -> KuduLocalDateTime {
        self.utc_to_local(self.utc_now_epoch_millis())
            .unwrap_or(KuduLocalDateTime {
                year: 0,
                month: 0,
                day: 0,
                hour: 0,
                minute: 0,
            })
    }

    pub fn utc_now_epoch_millis(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    }

    pub fn format_utc(&self, epoch_millis: i64) -> String {
        let seconds = epoch_millis.div_euclid(1_000);
        let days = seconds.div_euclid(86_400);
        let second_of_day = seconds.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
            second_of_day / 3_600,
            second_of_day % 3_600 / 60,
            second_of_day % 60,
            epoch_millis.rem_euclid(1_000)
        )
    }
}

fn local_fields_at(seconds: libc::time_t) -> Option<KuduLocalDateTime> {
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&seconds, &mut local) }.is_null() {
        return None;
    }
    let value = KuduLocalDateTime {
        year: local.tm_year.checked_add(1900)?,
        month: u8::try_from(local.tm_mon.checked_add(1)?).ok()?,
        day: u8::try_from(local.tm_mday).ok()?,
        hour: u8::try_from(local.tm_hour).ok()?,
        minute: u8::try_from(local.tm_min).ok()?,
    };
    value.validate().ok()?;
    Some(value)
}

fn civil_from_days(days: i64) -> (i32, u8, u8) {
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

pub struct PosixKuduScheduleEnvironment {
    main_work_in_flight: Arc<dyn Fn() -> bool + Send + Sync>,
    main_work_generation: Arc<dyn Fn() -> u64 + Send + Sync>,
}

impl PosixKuduScheduleEnvironment {
    pub fn new(
        main_work_in_flight: Arc<dyn Fn() -> bool + Send + Sync>,
        main_work_generation: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> Self {
        Self {
            main_work_in_flight,
            main_work_generation,
        }
    }

    fn sample(&self, conditions: &KuduScheduleConditions) -> KuduScheduleEnvironment {
        KuduScheduleEnvironment {
            // POSIX desktop-idle and power-source probes are not yet implemented. Missing
            // requested data remains unknown so the shared policy fails closed.
            idle_seconds: conditions
                .idle_minutes
                .filter(|minutes| *minutes > 0)
                .and_then(|_| None),
            on_battery: None,
            game_mode: if conditions.pause_for_game_mode == Some(false) {
                Some(false)
            } else {
                None
            },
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

fn home_volume_free_percent() -> Option<u8> {
    let home = std::env::var_os("HOME")?;
    let path = CString::new(Path::new(&home).as_os_str().as_bytes()).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 || stats.f_blocks == 0 {
        return None;
    }
    let available = stats.f_bavail as u128;
    let total = stats.f_blocks as u128;
    Some((available.saturating_mul(100) / total).min(100) as u8)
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

#[derive(Default)]
struct WorkerControl {
    stopped: Mutex<bool>,
    generation: AtomicU64,
    wake: Condvar,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// Runs schedule evaluation in this process. The UI host remains responsible for executing
/// triggers and must stop this provider during application shutdown.
pub struct PosixKuduScheduleRuntimeProvider {
    store: Arc<dyn KuduScheduleStore>,
    clock: PosixKuduScheduleClock,
    environment: Arc<PosixKuduScheduleEnvironment>,
    state: Mutex<RuntimeState>,
    evaluating: Mutex<()>,
    lifecycle: Mutex<()>,
    worker: Arc<WorkerControl>,
}

impl PosixKuduScheduleRuntimeProvider {
    pub fn new(
        store: Arc<dyn KuduScheduleStore>,
        environment: Arc<PosixKuduScheduleEnvironment>,
    ) -> Self {
        Self {
            store,
            clock: PosixKuduScheduleClock,
            environment,
            state: Mutex::new(RuntimeState::default()),
            evaluating: Mutex::new(()),
            lifecycle: Mutex::new(()),
            worker: Arc::new(WorkerControl {
                stopped: Mutex::new(true),
                ..WorkerControl::default()
            }),
        }
    }

    pub fn has_active_run(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.active.is_some())
            .unwrap_or(true)
    }

    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "Kudu 计划生命周期锁已损坏。".to_owned())?;
        let mut thread_slot = self
            .worker
            .thread
            .lock()
            .map_err(|_| "Kudu 调度线程句柄锁已损坏。".to_owned())?;
        let generation = {
            let mut stopped = self
                .worker
                .stopped
                .lock()
                .map_err(|_| "Kudu 调度线程状态锁已损坏。".to_owned())?;
            if !*stopped {
                return Ok(());
            }
            if thread_slot.is_some() {
                return Err("Kudu 调度线程句柄尚未回收。".to_owned());
            }
            *stopped = false;
            self.worker.generation.fetch_add(1, Ordering::SeqCst) + 1
        };
        let provider = Arc::downgrade(self);
        let worker = Arc::clone(&self.worker);
        let handle = thread::Builder::new()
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
                    let delay = provider.worker_interval();
                    drop(provider);
                    if wait_for_stop(&worker, generation, delay) {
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
        *thread_slot = Some(handle);
        Ok(())
    }

    pub fn check_now(&self) -> Result<(), String> {
        let _evaluation = self
            .evaluating
            .lock()
            .map_err(|_| "Kudu 计划评估锁已损坏。".to_owned())?;
        let now_local = self.clock.local_now();
        now_local.validate()?;
        let now_epoch = self.clock.utc_now_epoch_millis();
        let now_utc = self.clock.format_utc(now_epoch);
        self.settle_or_ack_timeout()?;
        let entries = self.store.list()?;
        let known_ids = entries
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<BTreeSet<_>>();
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
                self.state
                    .lock()
                    .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?
                    .pending
                    .insert(entry.id.clone(), entry.definition()?);
                continue;
            }

            let definition = entry.definition()?;
            {
                let mut state = self
                    .state
                    .lock()
                    .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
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

            let due_epoch = occurrence.map_or(now_epoch, |(_, epoch)| epoch);
            let due_iso = self.clock.format_utc(due_epoch);
            let run_id = new_run_id()?;
            if !self.store.claim_occurrence(&entry, &due_iso)? {
                continue;
            }
            if let Err(error) = self.dispatch(entry.clone(), run_id, !is_manual) {
                self.restore_occurrence(&entry, &entry.last_due_at, &definition)?;
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn take_pending_triggers(&self) -> Result<Vec<KuduScheduleRunTrigger>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
        Ok(state.triggers.drain(..).collect())
    }

    pub fn interrupt_run(&self, schedule_id: &str, run_id: &str) -> Result<(), String> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "Kudu 计划生命周期锁已损坏。".to_owned())?;
        self.interrupt_run_inner(schedule_id, run_id)
    }

    /// Complete a scheduled run only if the same active schedule definition still owns it.
    /// Returns `false` when the run was interrupted, removed, or changed before completion.
    pub fn complete_run(
        &self,
        schedule_id: &str,
        run_id: &str,
        status: KuduScheduleCompletionStatus,
    ) -> Result<bool, String> {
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
            return Ok(false);
        };
        let Some(entry) = self
            .store
            .list()?
            .into_iter()
            .find(|entry| entry.id == schedule_id)
        else {
            self.clear_active_run(run_id)?;
            return Ok(false);
        };
        let definition = entry.definition()?;
        if definition != active.definition {
            self.clear_active_run(run_id)?;
            self.set_runtime(&entry, Some(KuduScheduleWaitingReason::Changed), false)?;
            return Ok(false);
        }
        let reason = self.runtime_reason(schedule_id)?;
        let restore_due = status == KuduScheduleCompletionStatus::Deferred
            && entry.missed_run.unwrap_or_default() == KuduScheduleMissedRunPolicy::Once;
        let previous_due_at = active.previous_due_at.clone();
        let completed_at = self.clock.format_utc(self.clock.utc_now_epoch_millis());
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
            .update_entry(schedule_id, &definition, &mut update)?
        {
            self.clear_active_run(run_id)?;
            if let Some(current) = self
                .store
                .list()?
                .into_iter()
                .find(|entry| entry.id == schedule_id)
            {
                self.set_runtime(&current, Some(KuduScheduleWaitingReason::Changed), false)?;
            }
            return Ok(false);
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
        self.set_runtime(&entry, reason, false)?;
        Ok(true)
    }

    fn interrupt_run_inner(&self, schedule_id: &str, run_id: &str) -> Result<(), String> {
        let active = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "Kudu 计划运行状态锁已损坏。".to_owned())?;
            let Some(active) = state.active.as_mut() else {
                return Ok(());
            };
            if active.schedule_id != schedule_id || active.run_id != run_id {
                return Ok(());
            }
            if !active.acked {
                let active = state
                    .active
                    .take()
                    .ok_or_else(|| "Kudu 活动计划状态在中断期间发生变化。".to_owned())?;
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
        let Some(entry) = self
            .store
            .list()?
            .into_iter()
            .find(|entry| entry.id == schedule_id)
        else {
            return Ok(());
        };
        if acknowledged {
            self.update_run_history(&entry, KuduScheduleRunStatus::Failed)?;
            self.set_runtime(&entry, Some(KuduScheduleWaitingReason::Interrupted), false)?;
        } else {
            self.restore_occurrence(&entry, &active.previous_due_at, &active.definition)?;
            self.set_runtime(&entry, Some(KuduScheduleWaitingReason::Unavailable), false)?;
        }
        Ok(())
    }

    pub fn stop(&self) -> Result<(), String> {
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "Kudu 计划生命周期锁已损坏。".to_owned())?;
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
        let handle = self
            .worker
            .thread
            .lock()
            .map_err(|_| "Kudu 调度线程句柄锁已损坏。".to_owned())?
            .take();
        let worker_panicked = handle.is_some_and(|handle| {
            handle.thread().id() != thread::current().id() && handle.join().is_err()
        });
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
            self.interrupt_run_inner(&schedule_id, &run_id)?;
        }
        if worker_panicked {
            Err("Kudu 调度线程异常退出。".to_owned())
        } else {
            Ok(())
        }
    }

    fn due_occurrence(
        &self,
        entry: &KuduScheduleEntry,
        now_local: KuduLocalDateTime,
        now_epoch: i64,
        waiting_for_run: bool,
    ) -> Result<Option<(KuduLocalDateTime, i64)>, String> {
        let Some(due) = due_schedule_occurrence(entry, now_local, None, None, waiting_for_run)
        else {
            return Ok(None);
        };
        // A local time in the spring DST gap is intentionally skipped.
        let Some(due_epoch) = self.clock.local_to_utc_epoch_millis(due) else {
            return Ok(None);
        };
        if due_epoch > now_epoch {
            return Ok(None);
        }
        if parse_rfc3339_epoch_millis(&entry.created_at).is_some_and(|created| due_epoch < created)
        {
            return Ok(None);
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
        Ok(Some((due, due_epoch)))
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
        schedule_waiting_reason(
            &conditions,
            self.environment.sample(&conditions),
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
        state.values.insert(
            entry.id.clone(),
            runtime_value(
                &entry.id,
                None,
                true,
                self.clock.utc_now_epoch_millis(),
                &self.clock,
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
            let timed_out = state
                .active
                .take()
                .ok_or_else(|| "Kudu 活动计划状态在确认超时期间发生变化。".to_owned())?;
            state.triggers.retain(|trigger| {
                trigger.schedule_id != timed_out.schedule_id || trigger.run_id != timed_out.run_id
            });
            timed_out
        };
        if let Some(entry) = self
            .store
            .list()?
            .into_iter()
            .find(|entry| entry.id == active.schedule_id)
        {
            self.restore_occurrence(&entry, &active.previous_due_at, &active.definition)?;
            self.set_runtime(&entry, Some(KuduScheduleWaitingReason::Unavailable), false)?;
        }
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
    ) -> Result<(), String> {
        let definition = entry.definition()?;
        let timestamp = self.clock.format_utc(self.clock.utc_now_epoch_millis());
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
            let mut update = move |current: &mut KuduScheduleEntry| {
                current.last_run_at = Some(now_utc.clone());
                current.last_run_status = KuduScheduleRunStatus::Skipped;
                Ok(true)
            };
            self.store
                .update_entry(&entry.id, definition, &mut update)?;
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
                    &self.clock,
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

impl KuduScheduleRuntimeProvider for PosixKuduScheduleRuntimeProvider {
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
        let _lifecycle = self
            .lifecycle
            .lock()
            .map_err(|_| "Kudu 计划生命周期锁已损坏。".to_owned())?;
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
        PosixKuduScheduleRuntimeProvider::take_pending_triggers(self)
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
                return Ok(denied(KuduScheduleWaitingReason::Unavailable));
            };
            if active.schedule_id != schedule_id
                || active.run_id != run_id
                || active.orphaned_at.is_some()
            {
                return Ok(denied(KuduScheduleWaitingReason::Unavailable));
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
            return Ok(denied(KuduScheduleWaitingReason::Unavailable));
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
                    &self.clock,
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
        self.complete_run(schedule_id, run_id, status).map(|_| ())
    }
}

impl PosixKuduScheduleRuntimeProvider {
    fn clear_active_run(&self, run_id: &str) -> Result<(), String> {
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

fn denied(reason: KuduScheduleWaitingReason) -> KuduScheduleAuthorization {
    KuduScheduleAuthorization {
        allowed: false,
        reason: Some(reason),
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
    clock: &PosixKuduScheduleClock,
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
    let epoch_nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    Ok(format!(
        "posix-schedule-run-{}-{epoch_nanos}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn schedule_edit_keeps_run_history_and_only_resets_due_time_on_change() {
    let current: KuduScheduleEntry = from_value(serde_json::json!({
        "id": "task-1", "name": "Daily scan", "enabled": true, "frequency": "daily",
        "day": 0, "hour": 9, "minute": 0, "tasks": ["cleaner:system"], "autoApply": false,
        "lastRunAt": "2026-12-18T09:01:00.000Z", "lastRunStatus": "failed",
        "createdAt": "2026-12-10T09:00:00.000Z", "lastDueAt": "2026-12-18T09:00:00.000Z"
    })).unwrap();
    let now = "2026-12-19T08:00:00.000Z";
    let mut edited = current.clone();
    edited.last_run_at = None;
    edited.last_run_status = KuduScheduleRunStatus::Never;
    edited.last_due_at = None;
    for hour in [9, 10] {
        edited.hour = hour;
        let saved = normalize_user_save(
            std::slice::from_ref(&current),
            std::slice::from_ref(&edited),
            now.to_owned(),
        );
        assert_eq!(saved[0].last_run_at, current.last_run_at);
        assert_eq!(saved[0].last_run_status, KuduScheduleRunStatus::Failed);
        let expected = if hour == current.hour {
            current.last_due_at.as_deref()
        } else {
            Some(now)
        };
        assert_eq!(saved[0].last_due_at.as_deref(), expected);
    }
}
