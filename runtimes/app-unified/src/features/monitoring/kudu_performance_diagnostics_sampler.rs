use app_core::kudu_performance_diagnostics::{
    DiagnosticPlatform, DiagnosticProcess, DiagnosticRecording, DiagnosticSample,
    DiagnosticSession, DiagnosticSessionState, DiagnosticSystem, DIAGNOSTIC_MAX_DURATION_MS,
    DIAGNOSTIC_MAX_SAMPLES, DIAGNOSTIC_RECORDING_VERSION,
};
#[cfg(windows)]
use app_core::kudu_performance_monitor::KuduPerformanceMonitorProvider;
use app_integration::{DiagnosticRecordingLease, DiagnosticSessionStore};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{
    CpuRefreshKind, Disks, ProcessRefreshKind, ProcessesToUpdate, System,
    MINIMUM_CPU_UPDATE_INTERVAL,
};

const MAX_SAFE_BYTES: f64 = 1_125_899_906_842_624.0;
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const PROCESS_INTERVAL: Duration = Duration::from_secs(10);
const DISK_INTERVAL: Duration = Duration::from_secs(5);
static RECORDING_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Stateful, non-sleeping sampler. Call it from a worker thread; sysinfo process and disk refreshes
/// can take longer than a frame on some machines. Process enumeration is never enabled implicitly.
pub struct KuduPerformanceDiagnosticsSampler {
    record_id: String,
    duration: Duration,
    include_processes: bool,
    system: System,
    system_info: DiagnosticSystem,
    started_at: String,
    samples: Vec<DiagnosticSample>,
    last_sample_ms: Option<u32>,
    last_cpu_at: Option<Duration>,
    previous_processes: HashSet<(u32, u64)>,
    last_process_at: Option<Duration>,
    last_disk_poll_at: Option<Duration>,
    last_disk_totals_at: Option<Duration>,
    disks: Option<Disks>,
    last_disk_totals: Option<(u64, u64)>,
    #[cfg(windows)]
    windows_metrics: app_platform_windows::WindowsKuduPerformanceMonitor,
}

impl KuduPerformanceDiagnosticsSampler {
    fn with_record_id(
        duration_seconds: u32,
        include_processes: bool,
        record_id: String,
    ) -> Result<Self, String> {
        if !matches!(duration_seconds, 120 | 300 | 900) {
            return Err("Choose a supported diagnostic recording duration.".to_owned());
        }
        let duration = Duration::from_secs(u64::from(duration_seconds));
        let mut system = System::new().map_err(|_| "Could not initialize system metrics.")?;
        system.refresh_cpu_list(CpuRefreshKind::everything());
        system.refresh_memory();

        let logical_cores = u32::try_from(system.cpus().len())
            .ok()
            .filter(|count| (1..=1024).contains(count))
            .ok_or_else(|| "Logical processor count is unavailable.".to_owned())?;
        let total_memory_bytes = system.total_memory();
        if total_memory_bytes == 0 || total_memory_bytes as f64 > MAX_SAFE_BYTES {
            return Err(
                "Total system memory is unavailable or outside the supported range.".into(),
            );
        }
        let cpu_model = system
            .cpus()
            .iter()
            .map(|cpu| cpu.brand().trim())
            .find(|brand| !brand.is_empty())
            .map(|brand| bounded_system_text(brand, 160))
            .filter(|brand| !brand.is_empty())
            .unwrap_or_else(|| "Unknown".to_owned());
        let os_version = System::long_os_version()
            .ok()
            .as_deref()
            .map(|version| bounded_system_text(version, 160))
            .filter(|version| !version.is_empty())
            .unwrap_or_else(|| "Unknown".to_owned());
        let system_info = DiagnosticSystem {
            platform: diagnostic_platform()?,
            cpu_model,
            logical_cores,
            total_memory_bytes: total_memory_bytes as f64,
            os_version,
        };
        let disks = Disks::new_with_refreshed_list().ok();
        let last_disk_totals = disks.as_ref().and_then(disk_io_totals);

        Ok(Self {
            record_id,
            duration,
            include_processes,
            system,
            system_info,
            started_at: format_utc_timestamp(SystemTime::now()),
            samples: Vec::with_capacity((duration_seconds as usize).saturating_add(1)),
            last_sample_ms: None,
            last_cpu_at: None,
            previous_processes: HashSet::new(),
            last_process_at: None,
            last_disk_poll_at: None,
            last_disk_totals_at: Some(Duration::ZERO),
            disks,
            last_disk_totals,
            #[cfg(windows)]
            windows_metrics: app_platform_windows::WindowsKuduPerformanceMonitor::default(),
        })
    }

    pub fn sample_at(&mut self, elapsed: Duration) -> Result<Option<DiagnosticSample>, String> {
        if elapsed > self.duration || self.samples.len() >= DIAGNOSTIC_MAX_SAMPLES {
            return Ok(None);
        }
        let t = elapsed
            .as_millis()
            .min(u128::from(DIAGNOSTIC_MAX_DURATION_MS)) as u32;
        if self.last_sample_ms.is_some_and(|previous| t <= previous) {
            return Ok(None);
        }

        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        let cpu_percent = if self
            .last_cpu_at
            .is_some_and(|previous| elapsed.saturating_sub(previous) >= MINIMUM_CPU_UPDATE_INTERVAL)
        {
            measurement(f64::from(self.system.global_cpu_usage()), 100.0)
        } else {
            None
        };
        self.last_cpu_at = Some(elapsed);

        let total_memory = self.system_info.total_memory_bytes;
        let memory_used_bytes = measurement(self.system.used_memory() as f64, total_memory);
        let memory_percent = memory_used_bytes
            .map(|used| 100.0 * used / total_memory)
            .and_then(|value| measurement(value, 100.0));

        let (disk_read_bytes_per_sec, disk_write_bytes_per_sec) = if self
            .last_disk_poll_at
            .is_none_or(|previous| elapsed.saturating_sub(previous) >= DISK_INTERVAL)
        {
            self.last_disk_poll_at = Some(elapsed);
            self.sample_disk_rates(elapsed)
        } else {
            (None, None)
        };

        let processes = if self.include_processes
            && self
                .last_process_at
                .is_none_or(|previous| elapsed.saturating_sub(previous) >= PROCESS_INTERVAL)
        {
            self.last_process_at = Some(elapsed);
            self.sample_processes()
        } else {
            Vec::new()
        };

        let sample = DiagnosticSample {
            t,
            cpu_percent,
            memory_percent,
            memory_used_bytes,
            disk_read_bytes_per_sec,
            disk_write_bytes_per_sec,
            processes,
        };
        self.last_sample_ms = Some(t);
        self.samples.push(sample.clone());
        Ok(Some(sample))
    }

    pub fn recording(&self) -> Result<DiagnosticRecording, String> {
        let duration_ms = self.last_sample_ms.unwrap_or_default();
        self.recording_at(duration_ms)
    }

    fn recording_at(&self, elapsed_ms: u32) -> Result<DiagnosticRecording, String> {
        let latest_sample = self.last_sample_ms.unwrap_or_default();
        let recording = DiagnosticRecording {
            version: DIAGNOSTIC_RECORDING_VERSION,
            record_id: self.record_id.clone(),
            started_at: self.started_at.clone(),
            duration_ms: elapsed_ms
                .min(self.duration.as_millis() as u32)
                .max(latest_sample),
            system: self.system_info.clone(),
            samples: self.samples.clone(),
        };
        recording.validate()?;
        Ok(recording)
    }

    fn sample_disk_rates(&mut self, elapsed: Duration) -> (Option<f64>, Option<f64>) {
        #[cfg(windows)]
        let native = self.windows_metrics.quick_stats().ok().map(|stats| {
            (
                measurement_option(stats.disk_read_bytes_per_sec, MAX_SAFE_BYTES),
                measurement_option(stats.disk_write_bytes_per_sec, MAX_SAFE_BYTES),
            )
        });
        #[cfg(not(windows))]
        let native: Option<(Option<f64>, Option<f64>)> = None;

        let fallback = self.sample_sysinfo_disk_rates(elapsed);
        match native {
            Some((read, write)) => (read.or(fallback.0), write.or(fallback.1)),
            None => fallback,
        }
    }

    fn sample_sysinfo_disk_rates(&mut self, elapsed: Duration) -> (Option<f64>, Option<f64>) {
        if self.disks.is_none() {
            self.disks = Disks::new_with_refreshed_list().ok();
            self.last_disk_totals = self.disks.as_ref().and_then(disk_io_totals);
            self.last_disk_totals_at = Some(elapsed);
            return (None, None);
        }
        let Some(disks) = self.disks.as_mut() else {
            return (None, None);
        };
        disks.refresh(true);
        let Some(current) = disk_io_totals(disks) else {
            self.last_disk_totals = None;
            self.last_disk_totals_at = Some(elapsed);
            return (None, None);
        };
        let previous = self
            .last_disk_totals
            .replace(current)
            .zip(self.last_disk_totals_at.replace(elapsed));
        let Some((previous_totals, previous_at)) = previous else {
            return (None, None);
        };
        let seconds = elapsed.saturating_sub(previous_at).as_secs_f64();
        if seconds <= 0.0 {
            return (None, None);
        }
        let Some(read_delta) = current.0.checked_sub(previous_totals.0) else {
            return (None, None);
        };
        let Some(write_delta) = current.1.checked_sub(previous_totals.1) else {
            return (None, None);
        };
        let read = read_delta as f64 / seconds;
        let write = write_delta as f64 / seconds;
        (
            measurement(read, MAX_SAFE_BYTES),
            measurement(write, MAX_SAFE_BYTES),
        )
    }

    fn sample_processes(&mut self) -> Vec<DiagnosticProcess> {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        let mut current_processes = HashSet::new();
        let mut processes = self
            .system
            .processes()
            .iter()
            .filter_map(|(pid, process)| {
                let process_id = pid.as_u32();
                if process_id == 0 || process_id > 2_147_483_647 {
                    return None;
                }
                let start_time = process.start_time();
                current_processes.insert((process_id, start_time));
                let name = process_name(&process.name().to_string_lossy());
                let memory_bytes = measurement(process.memory() as f64, MAX_SAFE_BYTES);
                Some(DiagnosticProcess {
                    pid: process_id,
                    name,
                    started_at: timestamp_from_unix_seconds(start_time),
                    cpu_percent: (start_time > 0
                        && self.previous_processes.contains(&(process_id, start_time)))
                    .then(|| measurement(f64::from(process.cpu_usage()), 100.0))
                    .flatten(),
                    memory_bytes,
                })
            })
            .collect::<Vec<_>>();
        self.previous_processes = current_processes;
        processes.sort_by(|left, right| {
            right
                .cpu_percent
                .unwrap_or_default()
                .total_cmp(&left.cpu_percent.unwrap_or_default())
                .then_with(|| {
                    right
                        .memory_bytes
                        .unwrap_or_default()
                        .total_cmp(&left.memory_bytes.unwrap_or_default())
                })
                .then_with(|| left.pid.cmp(&right.pid))
        });
        processes.truncate(5);
        processes
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KuduPerformanceDiagnosticsUpdate {
    Started {
        record_id: String,
    },
    Progress {
        record_id: String,
        duration_ms: u32,
        samples: u32,
    },
    Saved {
        record_id: String,
        duration_ms: u32,
        samples: u32,
    },
    Cancelled {
        record_id: String,
    },
    Failed {
        record_id: String,
        message: String,
    },
}

/// Handle for the background recorder. The caller must authorize recording before invoking the
/// supplied closure; authorization runs on the worker and must not access egui state.
pub struct KuduPerformanceDiagnosticsTask {
    stop: Sender<()>,
    updates: Receiver<KuduPerformanceDiagnosticsUpdate>,
}

impl KuduPerformanceDiagnosticsTask {
    pub fn request_stop(&self) {
        let _ = self.stop.send(());
    }

    pub fn try_update(&self) -> Result<KuduPerformanceDiagnosticsUpdate, TryRecvError> {
        self.updates.try_recv()
    }
}

/// Starts a persisted recording without doing measurement or file I/O on the caller's thread.
/// The authorization callback runs before any session is created or process data is collected.
pub fn start_diagnostic_recording(
    store: Arc<DiagnosticSessionStore>,
    duration_seconds: u32,
    include_processes: bool,
    title: String,
    authorize: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<KuduPerformanceDiagnosticsTask, String> {
    if !matches!(duration_seconds, 120 | 300 | 900) {
        return Err("Choose a supported diagnostic recording duration.".to_owned());
    }
    RECORDING_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| "A diagnostic recording is already active.".to_owned())?;
    let record_id = match new_record_id() {
        Ok(record_id) => record_id,
        Err(error) => {
            RECORDING_ACTIVE.store(false, Ordering::Release);
            return Err(error);
        }
    };
    let (stop_tx, stop_rx) = mpsc::channel();
    let (update_tx, update_rx) = mpsc::channel();
    let worker_record_id = record_id;
    let spawn = thread::Builder::new()
        .name("kudu-diagnostic-recorder".to_owned())
        .spawn(move || {
            let _active = RecordingActiveGuard;
            let result = run_recording_worker(
                store,
                duration_seconds,
                include_processes,
                title,
                worker_record_id.clone(),
                authorize,
                stop_rx,
                &update_tx,
            );
            if let Err(message) = result {
                let _ = update_tx.send(KuduPerformanceDiagnosticsUpdate::Failed {
                    record_id: worker_record_id,
                    message,
                });
            }
        });
    if let Err(error) = spawn {
        RECORDING_ACTIVE.store(false, Ordering::Release);
        return Err(format!("Could not start diagnostics worker: {error}"));
    }
    Ok(KuduPerformanceDiagnosticsTask {
        stop: stop_tx,
        updates: update_rx,
    })
}

fn run_recording_worker(
    store: Arc<DiagnosticSessionStore>,
    duration_seconds: u32,
    include_processes: bool,
    title: String,
    record_id: String,
    authorize: impl FnOnce() -> Result<(), String>,
    stop: Receiver<()>,
    updates: &Sender<KuduPerformanceDiagnosticsUpdate>,
) -> Result<(), String> {
    authorize()?;
    if !matches!(stop.try_recv(), Err(TryRecvError::Empty)) {
        let _ = updates.send(KuduPerformanceDiagnosticsUpdate::Cancelled { record_id });
        return Ok(());
    }
    let mut sampler = KuduPerformanceDiagnosticsSampler::with_record_id(
        duration_seconds,
        include_processes,
        record_id.clone(),
    )?;
    let mut session = DiagnosticSession {
        recording: sampler.recording()?,
        title,
        notes: String::new(),
        pinned: false,
        state: DiagnosticSessionState::Recording,
        cloud: None,
        upload: None,
    };
    let mut lease = store.begin_recording(&session)?;
    let _ = updates.send(KuduPerformanceDiagnosticsUpdate::Started {
        record_id: record_id.clone(),
    });

    let start = Instant::now();
    let initial_sample = sampler
        .sample_at(Duration::ZERO)?
        .ok_or_else(|| "Initial diagnostic sample was unavailable.".to_owned())?;
    append_worker_sample(&store, &lease, &mut session, initial_sample, updates)?;

    let duration = Duration::from_secs(u64::from(duration_seconds));
    let mut next_tick = start + SAMPLE_INTERVAL;
    loop {
        let now = Instant::now();
        if now.duration_since(start) >= duration {
            if let Some(sample) = sampler.sample_at(duration)? {
                append_worker_sample(&store, &lease, &mut session, sample, updates)?;
            }
            break;
        }
        let wait = next_tick.saturating_duration_since(now);
        match stop.recv_timeout(wait) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let elapsed = start.elapsed().min(duration);
        if let Some(sample) = sampler.sample_at(elapsed)? {
            append_worker_sample(&store, &lease, &mut session, sample, updates)?;
        }
        if elapsed >= duration {
            break;
        }
        next_tick += SAMPLE_INTERVAL;
        while next_tick <= Instant::now() {
            next_tick += SAMPLE_INTERVAL;
        }
    }

    let elapsed_ms = start
        .elapsed()
        .min(duration)
        .as_millis()
        .min(u128::from(DIAGNOSTIC_MAX_DURATION_MS)) as u32;
    session.recording = sampler.recording_at(elapsed_ms)?;
    session.state = DiagnosticSessionState::Saved;
    store.finish_recording(&mut lease, &session)?;
    let _ = updates.send(KuduPerformanceDiagnosticsUpdate::Saved {
        record_id,
        duration_ms: session.recording.duration_ms,
        samples: session.recording.samples.len().min(u32::MAX as usize) as u32,
    });
    Ok(())
}

fn append_worker_sample(
    store: &DiagnosticSessionStore,
    lease: &DiagnosticRecordingLease,
    session: &mut DiagnosticSession,
    sample: DiagnosticSample,
    updates: &Sender<KuduPerformanceDiagnosticsUpdate>,
) -> Result<(), String> {
    session.recording.duration_ms = sample.t;
    session.recording.samples.push(sample);
    let samples = session.recording.samples.len();
    let _ = updates.send(KuduPerformanceDiagnosticsUpdate::Progress {
        record_id: session.recording.record_id.clone(),
        duration_ms: session.recording.duration_ms,
        samples: samples.min(u32::MAX as usize) as u32,
    });
    if samples % 10 == 0 {
        store.save_recording_progress(lease, session)?;
    }
    Ok(())
}

struct RecordingActiveGuard;

impl Drop for RecordingActiveGuard {
    fn drop(&mut self) {
        RECORDING_ACTIVE.store(false, Ordering::Release);
    }
}

fn new_record_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Could not create a diagnostic recording ID.")?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let first = u32::from_be_bytes(bytes[0..4].try_into().expect("UUID field length"));
    let second = u16::from_be_bytes(bytes[4..6].try_into().expect("UUID field length"));
    let third = u16::from_be_bytes(bytes[6..8].try_into().expect("UUID field length"));
    let fourth = u16::from_be_bytes(bytes[8..10].try_into().expect("UUID field length"));
    let fifth = u64::from_be_bytes([
        0, 0, bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
    ]);
    Ok(format!(
        "{first:08x}-{second:04x}-{third:04x}-{fourth:04x}-{fifth:012x}"
    ))
}

fn diagnostic_platform() -> Result<DiagnosticPlatform, String> {
    #[cfg(target_os = "windows")]
    return Ok(DiagnosticPlatform::Win32);
    #[cfg(target_os = "macos")]
    return Ok(DiagnosticPlatform::Darwin);
    #[cfg(target_os = "linux")]
    return Ok(DiagnosticPlatform::Linux);
    #[allow(unreachable_code)]
    Err("Diagnostics are unavailable on this platform.".to_owned())
}

fn measurement(value: f64, maximum: f64) -> Option<f64> {
    (value.is_finite() && (0.0..=maximum).contains(&value)).then_some(value)
}

#[cfg(windows)]
fn measurement_option(value: Option<f64>, maximum: f64) -> Option<f64> {
    value.and_then(|value| measurement(value, maximum))
}

fn disk_io_totals(disks: &Disks) -> Option<(u64, u64)> {
    let mut seen = HashSet::new();
    disks
        .iter()
        .try_fold((0u64, 0u64), |(read, written), disk| {
            let identity = disk
                .id()
                .map(|id| format!("id:{id}"))
                .unwrap_or_else(|| format!("mount:{}", disk.mount_point().display()));
            if !seen.insert(identity) {
                return Some((read, written));
            }
            let usage = disk.usage();
            Some((
                read.checked_add(usage.total_read_bytes)?,
                written.checked_add(usage.total_written_bytes)?,
            ))
        })
}

fn process_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let mut name = String::new();
    let mut utf16_len = 0;
    for character in base
        .chars()
        .filter(|character| !character.is_control() && !matches!(character, '/' | '\\'))
    {
        let character_len = character.len_utf16();
        if utf16_len + character_len > 80 {
            break;
        }
        name.push(character);
        utf16_len += character_len;
    }
    if name.trim().is_empty() {
        "Unknown".to_owned()
    } else {
        name
    }
}

fn bounded_system_text(raw: &str, maximum_utf16: usize) -> String {
    let mut text = String::new();
    let mut utf16_len = 0;
    for character in raw.chars().filter(|character| !character.is_control()) {
        let character_len = character.len_utf16();
        if utf16_len + character_len > maximum_utf16 {
            break;
        }
        text.push(character);
        utf16_len += character_len;
    }
    text.trim().to_owned()
}

fn format_utc_timestamp(time: SystemTime) -> String {
    let elapsed = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = elapsed.as_secs();
    let days = (seconds / 86_400) as i64;
    let seconds_in_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_in_day / 3_600;
    let minute = (seconds_in_day % 3_600) / 60;
    let second = seconds_in_day % 60;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z",
        millis = elapsed.subsec_millis()
    )
}

fn timestamp_from_unix_seconds(seconds: u64) -> Option<String> {
    let seconds = i64::try_from(seconds).ok()?;
    if seconds < 0 || seconds >= 253_402_300_800 {
        return None;
    }
    Some(format_utc_timestamp(
        UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64))?,
    ))
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}
