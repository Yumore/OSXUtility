use app_core::kudu_game_mode::{
    KuduGameModeActivationResult, KuduGameModeConfig, KuduGameModeKilledProcess,
    KuduGameModeNagleSnapshot, KuduGameModeOptimization, KuduGameModeProvider,
    KuduGameModeRegistrySnapshot, KuduGameModeRestoreErrorItem, KuduGameModeRestoreResult,
    KuduGameModeServiceSnapshot, KuduGameModeSnapshot, KuduGameModeStatus,
};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_SNAPSHOT_BYTES: u64 = 1024 * 1024;
const REGISTRY_NOT_FOUND: u32 = 2;
const REGISTRY_ACCESS_DENIED: u32 = 5;
const SERVICE_DOES_NOT_EXIST: i32 = 1060;
const SERVICE_TIMEOUT: Duration = Duration::from_secs(30);
const PROCESS_TIMEOUT: Duration = Duration::from_secs(5);
const NAGLE_PREFIX: &str = "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\{";
const HIGH_PERFORMANCE_PLAN: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

pub struct WindowsKuduGameMode;

impl KuduGameModeProvider for WindowsKuduGameMode {
    fn status(&self) -> Result<KuduGameModeStatus, String> {
        let _guard = lock_game_mode()?;
        Ok(read_snapshot()?.map_or(
            KuduGameModeStatus {
                active: false,
                activated_at: None,
                pending_restore: false,
                pending_reason: None,
            },
            |snapshot| snapshot.status(),
        ))
    }

    fn detect_running_game(&self, custom_processes: &[String]) -> Result<Option<String>, String> {
        detect_running_game(custom_processes)
    }

    fn activate(
        &self,
        config: &KuduGameModeConfig,
    ) -> Result<KuduGameModeActivationResult, String> {
        config.validate().map_err(str::to_owned)?;
        let _guard = lock_game_mode()?;
        if let Some(existing) = read_snapshot()? {
            return Err(if existing.active {
                "游戏模式已经启用；请先恢复当前会话。".to_owned()
            } else {
                "存在尚未完成的游戏模式恢复记录；请先在恢复中心完成恢复或明确放弃。".to_owned()
            });
        }
        activate_game_mode(config)
    }

    fn deactivate(&self) -> Result<KuduGameModeRestoreResult, String> {
        let _guard = lock_game_mode()?;
        let Some(snapshot) = read_snapshot()? else {
            return Ok(KuduGameModeRestoreResult {
                restored: 0,
                failed: 0,
                errors: Vec::new(),
            });
        };
        restore_snapshot(snapshot)
    }

    fn discard_pending_restore(&self) -> Result<(), String> {
        let _guard = lock_game_mode()?;
        let Some(snapshot) = read_snapshot()? else {
            return Ok(());
        };
        if snapshot.active {
            return Err("游戏模式仍处于启用状态；请先恢复游戏模式设置。".to_owned());
        }
        remove_snapshot(&snapshot_path()?)
    }
}

#[cfg(windows)]
fn activate_game_mode(config: &KuduGameModeConfig) -> Result<KuduGameModeActivationResult, String> {
    let path = snapshot_path()?;
    let mut snapshot = empty_game_mode_snapshot();
    // Write before the first operating-system change. Each later operation
    // records its original state and rewrites this file before applying it.
    write_snapshot(&path, &snapshot)?;
    let mut result = KuduGameModeActivationResult {
        succeeded: 0,
        failed: 0,
        errors: Vec::new(),
        snapshot: None,
    };
    for optimization in &config.enabled_optimizations {
        let applied = apply_optimization(*optimization, config, &mut snapshot, &path);
        match applied {
            Ok(()) => result.succeeded += 1,
            Err(error) => result.errors.push(KuduGameModeRestoreErrorItem {
                optimization_id: optimization_id(*optimization).to_owned(),
                reason: error,
            }),
        }
    }
    result.failed = result.errors.len();
    if result.succeeded == 0 && snapshot_is_empty(&snapshot) {
        remove_snapshot(&path)?;
    } else {
        write_snapshot(&path, &snapshot)?;
        result.snapshot = Some(snapshot);
    }
    Ok(result)
}

#[cfg(not(windows))]
fn activate_game_mode(
    _config: &KuduGameModeConfig,
) -> Result<KuduGameModeActivationResult, String> {
    Err("游戏模式优化仅支持 Windows。".to_owned())
}

fn empty_game_mode_snapshot() -> KuduGameModeSnapshot {
    KuduGameModeSnapshot {
        activated_at: iso_timestamp(SystemTime::now()),
        active: true,
        services: Vec::new(),
        killed_processes: Vec::new(),
        original_power_plan_guid: None,
        original_focus_assist_state: None,
        power_save_blocker_id: None,
        nagle_interfaces: Vec::new(),
        registry_tweaks: Vec::new(),
        restore_errors: None,
    }
}

fn snapshot_is_empty(snapshot: &KuduGameModeSnapshot) -> bool {
    snapshot.services.is_empty()
        && snapshot.killed_processes.is_empty()
        && snapshot.original_power_plan_guid.is_none()
        && snapshot.original_focus_assist_state.is_none()
        && snapshot.power_save_blocker_id.is_none()
        && snapshot.nagle_interfaces.is_empty()
        && snapshot.registry_tweaks.is_empty()
}

fn iso_timestamp(time: SystemTime) -> String {
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let days = (duration.as_secs() / 86_400) as i64;
    let seconds = duration.as_secs() % 86_400;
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
        seconds / 3_600,
        seconds % 3_600 / 60,
        seconds % 60,
        duration.subsec_millis()
    )
}

#[cfg(windows)]
fn apply_optimization(
    optimization: KuduGameModeOptimization,
    config: &KuduGameModeConfig,
    snapshot: &mut KuduGameModeSnapshot,
    path: &Path,
) -> Result<(), String> {
    use KuduGameModeOptimization as O;
    match optimization {
        O::ServiceWsearch => apply_service("WSearch", snapshot, path),
        O::ServiceSysmain => apply_service("SysMain", snapshot, path),
        O::ServiceWuauserv => apply_service("wuauserv", snapshot, path),
        O::ServiceSpooler => apply_service("Spooler", snapshot, path),
        O::ServiceDiagtrack => apply_service("DiagTrack", snapshot, path),
        O::ProcessKillBrowsers => apply_process_group(BROWSER_PROCESSES, snapshot, path),
        O::ProcessKillChat => apply_process_group(CHAT_PROCESSES, snapshot, path),
        O::ProcessKillUpdaters => apply_process_group(UPDATER_PROCESSES, snapshot, path),
        O::ProcessKillCustom => {
            apply_process_group(&config.custom_process_kill_list, snapshot, path)
        }
        O::MemoryClearStandby => {
            // The upstream implementation only ran .NET GC inside a short-lived
            // PowerShell process. Rust has no managed heap and that operation
            // never purged the system standby list, so the faithful equivalent
            // is a documented no-op rather than a privileged memory purge.
            Ok(())
        }
        O::SystemFocusAssist => apply_focus_assist(snapshot, path),
        O::SystemPowerPlan => apply_power_plan(snapshot, path),
        O::SystemPreventSleep => apply_prevent_sleep(snapshot, path),
        O::SystemDisableGameBar => apply_registry_group(
            &[
                (
                    "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\GameDVR",
                    "AppCaptureEnabled",
                    0,
                ),
                (
                    "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\GameDVR",
                    "GameDVR_Enabled",
                    0,
                ),
            ],
            snapshot,
            path,
        ),
        O::SystemDisableFseOpt => apply_registry_group(
            &[
                (
                    "HKCU:\\System\\GameConfigStore",
                    "GameDVR_FSEBehaviorMode",
                    2,
                ),
                (
                    "HKCU:\\System\\GameConfigStore",
                    "GameDVR_HonorUserFSEBehaviorMode",
                    1,
                ),
                (
                    "HKCU:\\System\\GameConfigStore",
                    "GameDVR_DXGIHonorFSEWindowsCompatible",
                    1,
                ),
                (
                    "HKCU:\\System\\GameConfigStore",
                    "GameDVR_EFSEFeatureFlags",
                    0,
                ),
            ],
            snapshot,
            path,
        ),
        O::SystemDisableTransparency => apply_registry_group(
            &[(
                "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                "EnableTransparency",
                0,
            )],
            snapshot,
            path,
        ),
        O::NetworkFlushDns => {
            run_system_executable("ipconfig.exe", &["/flushdns"], PROCESS_TIMEOUT)
        }
        O::NetworkDisableNagle => apply_nagle(snapshot, path),
    }
}

#[cfg(not(windows))]
fn apply_optimization(
    _optimization: KuduGameModeOptimization,
    _config: &KuduGameModeConfig,
    _snapshot: &mut KuduGameModeSnapshot,
    _path: &Path,
) -> Result<(), String> {
    Err("游戏模式优化仅支持 Windows。".to_owned())
}

fn optimization_id(optimization: KuduGameModeOptimization) -> &'static str {
    match optimization {
        KuduGameModeOptimization::ServiceWsearch => "svc-wsearch",
        KuduGameModeOptimization::ServiceSysmain => "svc-sysmain",
        KuduGameModeOptimization::ServiceWuauserv => "svc-wuauserv",
        KuduGameModeOptimization::ServiceSpooler => "svc-spooler",
        KuduGameModeOptimization::ServiceDiagtrack => "svc-diagtrack",
        KuduGameModeOptimization::ProcessKillBrowsers => "proc-kill-browsers",
        KuduGameModeOptimization::ProcessKillChat => "proc-kill-chat",
        KuduGameModeOptimization::ProcessKillUpdaters => "proc-kill-updaters",
        KuduGameModeOptimization::ProcessKillCustom => "proc-kill-custom",
        KuduGameModeOptimization::MemoryClearStandby => "mem-clear-standby",
        KuduGameModeOptimization::SystemFocusAssist => "sys-focus-assist",
        KuduGameModeOptimization::SystemPowerPlan => "sys-power-plan",
        KuduGameModeOptimization::SystemPreventSleep => "sys-prevent-sleep",
        KuduGameModeOptimization::SystemDisableGameBar => "sys-disable-game-bar",
        KuduGameModeOptimization::SystemDisableFseOpt => "sys-disable-fse-opt",
        KuduGameModeOptimization::SystemDisableTransparency => "sys-disable-transparency",
        KuduGameModeOptimization::NetworkFlushDns => "net-flush-dns",
        KuduGameModeOptimization::NetworkDisableNagle => "net-disable-nagle",
    }
}

const BROWSER_PROCESSES: &[&str] = &["chrome", "firefox", "msedge", "opera", "brave", "vivaldi"];
const CHAT_PROCESSES: &[&str] = &[
    "Discord",
    "Slack",
    "Teams",
    "ms-teams",
    "Telegram",
    "WhatsApp",
    "Signal",
    "Element",
    "Messenger",
    "Skype",
];
const UPDATER_PROCESSES: &[&str] = &[
    "GoogleUpdate",
    "MicrosoftEdgeUpdate",
    "AdobeARM",
    "jusched",
    "BraveUpdate",
    "OperaUpdate",
    "CCleaner",
    "CCUpdate",
    "Dropbox.Update",
    "ZoomUpdateAgent",
];
const KNOWN_GAME_PROCESSES: &[&str] = &[
    "cs2.exe",
    "csgo.exe",
    "dota2.exe",
    "tf_win64.exe",
    "left4dead2.exe",
    "portal2.exe",
    "hl2.exe",
    "rust.exe",
    "deadlock.exe",
    "valorant-win64-shipping.exe",
    "league of legends.exe",
    "overwatch.exe",
    "wow.exe",
    "wowclassic.exe",
    "diablo iv.exe",
    "hearthstone.exe",
    "starcraft ii.exe",
    "fortniteclient-win64-shipping.exe",
    "rocketleague.exe",
    "apex_legends.exe",
    "bf2042.exe",
    "rainbow six.exe",
    "acodyssey.exe",
    "acvalhalla.exe",
    "acmirage.exe",
    "gta5.exe",
    "gtav.exe",
    "rdr2.exe",
    "eldenring.exe",
    "darksoulsiii.exe",
    "sekiro.exe",
    "armoredcore6.exe",
    "cyberpunk2077.exe",
    "witcher3.exe",
    "bg3.exe",
    "bg3_dx11.exe",
    "destiny2.exe",
    "warframe.x64.exe",
    "warframe.exe",
    "pathofexile_x64.exe",
    "pathofexile.exe",
    "pathofexile_x64steam.exe",
    "escapefromtarkov.exe",
    "pubg-win64-shipping.exe",
    "tslgame.exe",
    "callofduty.exe",
    "cod.exe",
    "modernwarfare.exe",
    "palworld-win64-shipping.exe",
    "helldivers2.exe",
    "hogwartslegacy.exe",
    "starfield.exe",
    "satisfactory.exe",
    "lethalcompany.exe",
    "hades2.exe",
    "hades.exe",
    "hollowknight.exe",
    "fallguys_client.exe",
    "amongus.exe",
    "terraria.exe",
    "stardewvalley.exe",
    "factorio.exe",
    "noita.exe",
    "deeprockgalactic-win64-shipping.exe",
    "minecraft.windows.exe",
    "theforest.exe",
    "sonsoftheforest.exe",
];

#[cfg(windows)]
fn detect_running_game(custom_processes: &[String]) -> Result<Option<String>, String> {
    use crate::high_resource_process::WindowsProcessProvider;
    use app_core::process_management::ProcessManagementProvider;
    let running = ProcessManagementProvider::snapshot(&WindowsProcessProvider)
        .map_err(|error| format!("读取进程列表失败：{error}"))?;
    for process in &running {
        if KNOWN_GAME_PROCESSES
            .iter()
            .any(|candidate| process_names_match(&process.name, candidate))
        {
            return Ok(Some(process.name.to_lowercase()));
        }
    }
    for configured in custom_processes {
        if let Some(process) = running
            .iter()
            .find(|process| process_names_match(&process.name, configured))
        {
            return Ok(Some(process.name.to_lowercase()));
        }
    }
    Ok(None)
}

#[cfg(not(windows))]
fn detect_running_game(_custom_processes: &[String]) -> Result<Option<String>, String> {
    Err("游戏进程自动检测仅支持 Windows。".to_owned())
}

fn process_names_match(running: &str, configured: &str) -> bool {
    let running = running.trim().to_ascii_lowercase();
    let configured = configured.trim().to_ascii_lowercase();
    let running = running.strip_suffix(".exe").unwrap_or(&running);
    let configured = configured.strip_suffix(".exe").unwrap_or(&configured);
    running == configured
}

#[cfg(windows)]
fn apply_registry_group(
    changes: &[(&str, &str, u32)],
    snapshot: &mut KuduGameModeSnapshot,
    snapshot_file: &Path,
) -> Result<(), String> {
    for (path, name, target) in changes {
        let (root, key) = split_game_mode_registry_path(path)?;
        let original = read_dword(root, key, name)?;
        snapshot.registry_tweaks.push(KuduGameModeRegistrySnapshot {
            path: (*path).to_owned(),
            name: (*name).to_owned(),
            original_value: original.map(i64::from),
        });
        write_snapshot(snapshot_file, snapshot)?;
        write_dword(root, key, name, Some(i64::from(*target)))?;
    }
    Ok(())
}

#[cfg(windows)]
fn apply_focus_assist(
    snapshot: &mut KuduGameModeSnapshot,
    snapshot_file: &Path,
) -> Result<(), String> {
    let original = read_dword("HKCU", FOCUS_ASSIST_KEY, FOCUS_ASSIST_VALUE)?;
    // Preserve the legacy behavior when the value did not exist: Windows treats
    // notifications as enabled by default, represented by 1 in the snapshot.
    snapshot.original_focus_assist_state = Some(original.unwrap_or(1));
    write_snapshot(snapshot_file, snapshot)?;
    write_dword("HKCU", FOCUS_ASSIST_KEY, FOCUS_ASSIST_VALUE, Some(0))
}

#[cfg(windows)]
fn apply_power_plan(
    snapshot: &mut KuduGameModeSnapshot,
    snapshot_file: &Path,
) -> Result<(), String> {
    let output =
        run_system_executable_capture("powercfg.exe", &["/GETACTIVESCHEME"], PROCESS_TIMEOUT)?;
    let original =
        find_guid(&output).ok_or_else(|| "无法从 powercfg 输出中读取当前电源计划。".to_owned())?;
    snapshot.original_power_plan_guid = Some(original.clone());
    write_snapshot(snapshot_file, snapshot)?;
    if original.eq_ignore_ascii_case(HIGH_PERFORMANCE_PLAN) {
        return Ok(());
    }
    set_power_plan(HIGH_PERFORMANCE_PLAN)
}

#[cfg(windows)]
fn apply_prevent_sleep(
    snapshot: &mut KuduGameModeSnapshot,
    snapshot_file: &Path,
) -> Result<(), String> {
    snapshot.power_save_blocker_id = Some(1);
    write_snapshot(snapshot_file, snapshot)?;
    if let Err(error) = start_sleep_preventer() {
        snapshot.power_save_blocker_id = None;
        write_snapshot(snapshot_file, snapshot)?;
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
struct SleepPreventer {
    stop: mpsc::Sender<()>,
    worker: thread::JoinHandle<()>,
    clear_result: mpsc::Receiver<Result<(), String>>,
}

#[cfg(windows)]
fn sleep_preventer() -> &'static Mutex<Option<SleepPreventer>> {
    static PREVENTER: OnceLock<Mutex<Option<SleepPreventer>>> = OnceLock::new();
    PREVENTER.get_or_init(|| Mutex::new(None))
}

#[cfg(windows)]
fn start_sleep_preventer() -> Result<(), String> {
    use windows::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
    };
    let mut guard = sleep_preventer()
        .lock()
        .map_err(|_| "阻止休眠状态锁已损坏。".to_owned())?;
    if guard.is_some() {
        return Ok(());
    }
    let (stop, stop_receiver) = mpsc::channel();
    let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
    let (clear_sender, clear_result) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("anti-defender-power-request".to_owned())
        .spawn(move || {
            let state = unsafe {
                SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)
            };
            let active = state.0 != 0;
            let _ = ready_sender.send(if active {
                Ok(())
            } else {
                Err(format!(
                    "Windows 拒绝防止休眠请求：{}",
                    windows::core::Error::from_win32()
                ))
            });
            if !active {
                return;
            }
            let _ = stop_receiver.recv();
            let cleared = unsafe { SetThreadExecutionState(ES_CONTINUOUS) }.0 != 0;
            let _ = clear_sender.send(if cleared {
                Ok(())
            } else {
                Err(format!(
                    "清除防止休眠请求失败：{}",
                    windows::core::Error::from_win32()
                ))
            });
        })
        .map_err(|error| format!("启动防止休眠线程失败：{error}"))?;
    match ready_receiver.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => {
            *guard = Some(SleepPreventer {
                stop,
                worker,
                clear_result,
            });
            Ok(())
        }
        Ok(Err(error)) => {
            let _ = worker.join();
            Err(error)
        }
        Err(_) => {
            let _ = worker.join();
            Err("等待防止休眠线程响应超时。".to_owned())
        }
    }
}

#[cfg(windows)]
fn stop_sleep_preventer() -> Result<(), String> {
    let preventer = sleep_preventer()
        .lock()
        .map_err(|_| "阻止休眠状态锁已损坏。".to_owned())?
        .take();
    let Some(preventer) = preventer else {
        // A previous process cannot leave a thread execution-state request
        // behind, so a persisted legacy blocker id is stale after restart.
        return Ok(());
    };
    preventer
        .stop
        .send(())
        .map_err(|_| "防止休眠线程已意外结束。".to_owned())?;
    preventer
        .worker
        .join()
        .map_err(|_| "防止休眠线程意外崩溃。".to_owned())?;
    preventer
        .clear_result
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "等待 Windows 清除防止休眠请求超时。".to_owned())?
}

#[cfg(not(windows))]
fn stop_sleep_preventer() -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn apply_service(
    name: &str,
    snapshot: &mut KuduGameModeSnapshot,
    snapshot_file: &Path,
) -> Result<(), String> {
    let (start_type, was_running) = query_service_state(name)?;
    let saved = KuduGameModeServiceSnapshot {
        name: name.to_owned(),
        original_start_type: start_type,
        was_running,
    };
    snapshot.services.push(saved);
    write_snapshot(snapshot_file, snapshot)?;
    disable_and_stop_service(name)
}

#[cfg(windows)]
fn apply_process_group(
    names: &[impl AsRef<str>],
    snapshot: &mut KuduGameModeSnapshot,
    snapshot_file: &Path,
) -> Result<(), String> {
    use crate::high_resource_process::WindowsProcessProvider;
    use app_core::process_management::{stop_selected_processes, ProcessActionStatus};

    let provider = WindowsProcessProvider;
    let current = app_core::process_management::ProcessManagementProvider::snapshot(&provider)
        .map_err(|error| format!("读取进程列表失败：{error}"))?;
    let selected = current
        .iter()
        .filter(|process| {
            names
                .iter()
                .any(|name| process_names_match(&process.name, name.as_ref()))
        })
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Ok(());
    }
    let result = stop_selected_processes(&provider, &selected)
        .map_err(|error| format!("结束目标进程失败：{error}"))?;
    for action in &result.results {
        if action.status == ProcessActionStatus::Stopped {
            snapshot.killed_processes.push(KuduGameModeKilledProcess {
                pid: action.process_id,
                name: action.name.clone(),
            });
        }
    }
    write_snapshot(snapshot_file, snapshot)?;
    if result.failed_count > 0 {
        let first = result
            .results
            .iter()
            .find(|action| action.status != ProcessActionStatus::Stopped)
            .map(|action| {
                format!(
                    "{} ({}): {}",
                    action.name, action.process_id, action.message
                )
            })
            .unwrap_or_else(|| "部分目标进程未结束。".to_owned());
        return Err(first);
    }
    Ok(())
}

#[cfg(windows)]
fn apply_nagle(snapshot: &mut KuduGameModeSnapshot, snapshot_file: &Path) -> Result<(), String> {
    let interfaces = enumerate_nagle_interfaces()?;
    if interfaces.is_empty() {
        return Ok(());
    }
    snapshot.nagle_interfaces = interfaces;
    write_snapshot(snapshot_file, snapshot)?;
    for interface in &snapshot.nagle_interfaces {
        let suffix = interface
            .path
            .strip_prefix(NAGLE_PREFIX)
            .and_then(|value| value.strip_suffix('}'))
            .filter(|value| is_guid(value))
            .ok_or_else(|| "枚举到的网络接口 GUID 无效。".to_owned())?;
        let key = format!(
            "SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\{{{suffix}}}"
        );
        write_dword("HKLM", &key, "TcpNoDelay", Some(1))?;
        write_dword("HKLM", &key, "TcpAckFrequency", Some(1))?;
    }
    Ok(())
}

#[cfg(windows)]
fn find_guid(value: &str) -> Option<String> {
    value.as_bytes().windows(36).find_map(|window| {
        let candidate = std::str::from_utf8(window).ok()?;
        is_guid(candidate).then(|| candidate.to_owned())
    })
}

fn split_game_mode_registry_path(path: &str) -> Result<(&'static str, &'static str), String> {
    match path {
        "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\GameDVR" => Ok((
            "HKCU",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\GameDVR",
        )),
        "HKCU:\\System\\GameConfigStore" => Ok(("HKCU", "System\\GameConfigStore")),
        "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize" => Ok((
            "HKCU",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        )),
        _ => Err("拒绝使用不支持的游戏模式注册表路径。".to_owned()),
    }
}

#[cfg(windows)]
fn run_system_executable_capture(
    name: &str,
    arguments: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let executable = system_directory()?.join(name);
    let mut child = Command::new(&executable)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|error| format!("启动系统工具 {name} 失败：{error}"))?;
    let started = Instant::now();
    loop {
        match child
            .try_wait()
            .map_err(|error| format!("等待系统工具 {name} 失败：{error}"))?
        {
            Some(status) if status.success() => {
                let mut output = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    stdout
                        .read_to_string(&mut output)
                        .map_err(|error| format!("读取系统工具 {name} 输出失败：{error}"))?;
                }
                return Ok(output);
            }
            Some(status) => return Err(format!("系统工具 {name} 返回退出码 {status}。")),
            None if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("系统工具 {name} 执行超时。"));
            }
            None => thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[cfg(windows)]
fn query_service_state(name: &str) -> Result<(String, bool), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Services::{
        OpenSCManagerW, OpenServiceW, QueryServiceConfigW, QueryServiceStatusEx,
        QUERY_SERVICE_CONFIGW, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_CONFIG,
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS_PROCESS,
    };

    let manager = ServiceHandle(
        unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }
            .map_err(|error| format!("打开服务管理器失败：{error}"))?,
    );
    let wide_name = wide(name);
    let service = ServiceHandle(
        unsafe {
            OpenServiceW(
                manager.0,
                PCWSTR::from_raw(wide_name.as_ptr()),
                SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
            )
        }
        .map_err(|error| format!("打开服务 {name} 失败：{error}"))?,
    );
    let mut required = 0u32;
    let _ = unsafe { QueryServiceConfigW(service.0, None, 0, &mut required) };
    if required < std::mem::size_of::<QUERY_SERVICE_CONFIGW>() as u32 || required > 1024 * 1024 {
        return Err(format!("读取服务 {name} 配置大小失败。"));
    }
    let mut config_buffer = vec![0u8; required as usize];
    if !unsafe {
        QueryServiceConfigW(
            service.0,
            Some(config_buffer.as_mut_ptr().cast()),
            config_buffer.len() as u32,
            &mut required,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取服务 {name} 启动类型失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let config =
        unsafe { std::ptr::read_unaligned(config_buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()) };
    let start_type = match config.dwStartType.0 {
        0 => "Boot",
        1 => "System",
        2 => "Automatic",
        3 => "Manual",
        4 => "Disabled",
        _ => return Err(format!("服务 {name} 的启动类型未知。")),
    }
    .to_owned();
    let mut status_buffer = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
    let mut needed = 0u32;
    if !unsafe {
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut status_buffer),
            &mut needed,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取服务 {name} 运行状态失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let status = unsafe {
        std::ptr::read_unaligned(status_buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>())
    };
    if status.dwCurrentState != SERVICE_RUNNING
        && status.dwCurrentState != windows::Win32::System::Services::SERVICE_STOPPED
    {
        return Err(format!("服务 {name} 正在切换状态，请稍后重试。"));
    }
    Ok((start_type, status.dwCurrentState == SERVICE_RUNNING))
}

#[cfg(windows)]
fn disable_and_stop_service(name: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Services::{
        ChangeServiceConfigW, ControlService, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT,
        SERVICE_CHANGE_CONFIG, SERVICE_CONTROL_STOP, SERVICE_DISABLED, SERVICE_ERROR,
        SERVICE_NO_CHANGE, SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STOP,
    };

    let manager = ServiceHandle(
        unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }
            .map_err(|error| format!("打开服务管理器失败：{error}"))?,
    );
    let service_name = wide(name);
    let service = ServiceHandle(
        unsafe {
            OpenServiceW(
                manager.0,
                PCWSTR::from_raw(service_name.as_ptr()),
                SERVICE_CHANGE_CONFIG | SERVICE_QUERY_STATUS | SERVICE_STOP,
            )
        }
        .map_err(|error| format!("打开服务 {name} 的写入权限失败：{error}"))?,
    );
    if !unsafe {
        ChangeServiceConfigW(
            service.0,
            SERVICE_NO_CHANGE,
            SERVICE_DISABLED,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    }
    .as_bool()
    {
        return Err(format!(
            "禁用服务 {name} 失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let current = query_service_running(service.0, name)?;
    if current {
        let mut status = SERVICE_STATUS::default();
        if !unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) }.as_bool() {
            return Err(format!(
                "停止服务 {name} 失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        wait_service_stopped(service.0, name)?;
    }
    Ok(())
}

#[cfg(windows)]
fn query_service_running(
    handle: windows::Win32::Security::SC_HANDLE,
    name: &str,
) -> Result<bool, String> {
    use windows::Win32::System::Services::{
        QueryServiceStatusEx, SC_STATUS_PROCESS_INFO, SERVICE_RUNNING, SERVICE_STATUS_PROCESS,
        SERVICE_STOPPED,
    };
    let mut bytes = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
    let mut needed = 0u32;
    if !unsafe {
        QueryServiceStatusEx(
            handle,
            SC_STATUS_PROCESS_INFO,
            Some(&mut bytes),
            &mut needed,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取服务 {name} 状态失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let status =
        unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<SERVICE_STATUS_PROCESS>()) };
    if status.dwCurrentState != SERVICE_RUNNING && status.dwCurrentState != SERVICE_STOPPED {
        return Err(format!("服务 {name} 正在切换状态，请稍后重试。"));
    }
    Ok(status.dwCurrentState == SERVICE_RUNNING)
}

#[cfg(windows)]
fn wait_service_stopped(
    handle: windows::Win32::Security::SC_HANDLE,
    name: &str,
) -> Result<(), String> {
    let deadline = Instant::now() + SERVICE_TIMEOUT;
    loop {
        if !query_service_running(handle, name)? {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("等待服务 {name} 停止超时。"));
        }
        thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(windows)]
struct ServiceHandle(windows::Win32::Security::SC_HANDLE);

#[cfg(windows)]
impl Drop for ServiceHandle {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Services::CloseServiceHandle(self.0) };
    }
}

#[cfg(windows)]
fn read_dword(root: &str, path: &str, name: &str) -> Result<Option<u32>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_QUERY_VALUE, KEY_WOW64_64KEY, REG_DWORD,
        REG_VALUE_TYPE,
    };
    let root = registry_root(root)?;
    let path_wide = wide(path);
    let mut key = HKEY(0);
    let opened = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(path_wide.as_ptr()),
            0,
            KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if opened.0 == REGISTRY_NOT_FOUND {
        return Ok(None);
    }
    if opened.0 != 0 {
        return Err(format!("打开注册表键失败：Windows 错误 {}。", opened.0));
    }
    let key = RegistryKey(key);
    let name_wide = wide(name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut bytes = [0u8; 4];
    let mut byte_count = bytes.len() as u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR::from_raw(name_wide.as_ptr()),
            None,
            Some(&mut kind),
            Some(bytes.as_mut_ptr()),
            Some(&mut byte_count),
        )
    };
    if status.0 == REGISTRY_NOT_FOUND {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!("读取注册表值失败：Windows 错误 {}。", status.0));
    }
    if kind.0 != REG_DWORD.0 || byte_count != 4 {
        return Err("游戏模式目标注册表值不是 DWORD，已停止修改。".to_owned());
    }
    Ok(Some(u32::from_le_bytes(bytes)))
}

#[cfg(windows)]
fn enumerate_nagle_interfaces() -> Result<Vec<KuduGameModeNagleSnapshot>, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS,
        KEY_QUERY_VALUE, KEY_WOW64_64KEY,
    };
    let path = wide("SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces");
    let mut handle = HKEY(0);
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(path.as_ptr()),
            0,
            KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut handle,
        )
    };
    if status.0 == REGISTRY_NOT_FOUND {
        return Ok(Vec::new());
    }
    if status.0 != 0 {
        return Err(format!(
            "读取网络接口注册表失败：Windows 错误 {}。",
            status.0
        ));
    }
    let handle = RegistryKey(handle);
    let mut result = Vec::new();
    for index in 0..10_000u32 {
        let mut child = vec![0u16; 256];
        let mut child_len = child.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                handle.0,
                index,
                PWSTR::from_raw(child.as_mut_ptr()),
                &mut child_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if status.0 == ERROR_NO_MORE_ITEMS.0 {
            return Ok(result);
        }
        if status.0 != 0 {
            return Err(format!("枚举网络接口失败：Windows 错误 {}。", status.0));
        }
        let guid = String::from_utf16_lossy(&child[..child_len as usize]);
        if !is_guid(&guid) {
            continue;
        }
        let key_path = format!(
            "SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\{{{guid}}}"
        );
        result.push(KuduGameModeNagleSnapshot {
            path: format!("{NAGLE_PREFIX}{guid}}}"),
            original_tcp_no_delay: read_dword("HKLM", &key_path, "TcpNoDelay")?,
            original_tcp_ack_frequency: read_dword("HKLM", &key_path, "TcpAckFrequency")?,
        });
    }
    Err("网络接口数量超过 10000 项安全上限。".to_owned())
}

#[cfg(windows)]
struct RegistryKey(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
    }
}

#[cfg(not(windows))]
fn read_dword(_root: &str, _path: &str, _name: &str) -> Result<Option<u32>, String> {
    Err("游戏模式优化仅支持 Windows。".to_owned())
}

#[cfg(not(windows))]
fn run_system_executable_capture(
    _name: &str,
    _arguments: &[&str],
    _timeout: Duration,
) -> Result<String, String> {
    Err("游戏模式优化仅支持 Windows。".to_owned())
}

fn lock_game_mode() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| "游戏模式恢复锁已损坏，请重启程序后重试。".to_owned())
}

fn restore_snapshot(snapshot: KuduGameModeSnapshot) -> Result<KuduGameModeRestoreResult, String> {
    snapshot.validate().map_err(str::to_owned)?;
    let mut residual = snapshot.clone();
    let mut result = KuduGameModeRestoreResult {
        restored: 0,
        failed: 0,
        errors: Vec::new(),
    };

    for service in &snapshot.services {
        match restore_service(service) {
            Ok(()) => {
                residual.services.retain(|entry| entry.name != service.name);
                result.restored += 1;
            }
            Err(error) => result.errors.push(KuduGameModeRestoreErrorItem {
                optimization_id: format!("svc-restore-{}", service.name),
                reason: error,
            }),
        }
    }

    if let Some(guid) = &snapshot.original_power_plan_guid {
        match set_power_plan(guid) {
            Ok(()) => {
                residual.original_power_plan_guid = None;
                result.restored += 1;
            }
            Err(error) => result.errors.push(KuduGameModeRestoreErrorItem {
                optimization_id: "sys-power-plan".to_owned(),
                reason: error,
            }),
        }
    }

    if let Some(state) = snapshot.original_focus_assist_state {
        match write_dword(
            "HKCU",
            FOCUS_ASSIST_KEY,
            FOCUS_ASSIST_VALUE,
            Some(i64::from(state)),
        ) {
            Ok(()) => {
                residual.original_focus_assist_state = None;
                result.restored += 1;
            }
            Err(error) => result.errors.push(KuduGameModeRestoreErrorItem {
                optimization_id: "sys-focus-assist".to_owned(),
                reason: error,
            }),
        }
    }

    for interface in &snapshot.nagle_interfaces {
        match restore_nagle_interface(interface) {
            Ok(()) => {
                residual
                    .nagle_interfaces
                    .retain(|entry| entry.path != interface.path);
                result.restored += 1;
            }
            Err(error) => result.errors.push(KuduGameModeRestoreErrorItem {
                optimization_id: "net-disable-nagle".to_owned(),
                reason: error,
            }),
        }
    }

    for tweak in &snapshot.registry_tweaks {
        let value = tweak.original_value;
        match write_game_mode_tweak(&tweak.path, &tweak.name, value) {
            Ok(()) => {
                residual
                    .registry_tweaks
                    .retain(|entry| entry.path != tweak.path || entry.name != tweak.name);
                result.restored += 1;
            }
            Err(error) => result.errors.push(KuduGameModeRestoreErrorItem {
                optimization_id: format!("sys-registry-{}", tweak.name),
                reason: error,
            }),
        }
    }

    // The Electron power-save blocker belonged to a process-local handle and
    // is stale after a restart. Rust owns a worker-thread request while active.
    if snapshot.power_save_blocker_id.is_some() {
        match stop_sleep_preventer() {
            Ok(()) => {
                residual.power_save_blocker_id = None;
                result.restored += 1;
            }
            Err(error) => result.errors.push(KuduGameModeRestoreErrorItem {
                optimization_id: "sys-prevent-sleep".to_owned(),
                reason: error,
            }),
        }
    } else {
        residual.power_save_blocker_id = None;
    }
    residual.active = false;
    result.failed = result.errors.len();
    if result.failed == 0 {
        remove_snapshot(&snapshot_path()?)?;
    } else {
        residual.restore_errors = Some(
            result
                .errors
                .iter()
                .map(|error| app_core::kudu_game_mode::KuduGameModeRestoreError {
                    optimization_id: error.optimization_id.clone(),
                    reason: error.reason.clone(),
                })
                .collect(),
        );
        write_snapshot(&snapshot_path()?, &residual)?;
    }
    Ok(result)
}

#[cfg(windows)]
fn restore_service(
    service: &app_core::kudu_game_mode::KuduGameModeServiceSnapshot,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Services::{
        ChangeServiceConfigW, CloseServiceHandle, OpenSCManagerW, OpenServiceW,
        QueryServiceStatusEx, StartServiceW, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO,
        SERVICE_CHANGE_CONFIG, SERVICE_DISABLED, SERVICE_ERROR, SERVICE_NO_CHANGE,
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS_PROCESS,
        SERVICE_STOPPED,
    };

    let manager = unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }
        .map_err(|error| format!("打开服务管理器失败：{error}"))?;
    let name = wide(&service.name);
    let handle = match unsafe {
        OpenServiceW(
            manager,
            PCWSTR::from_raw(name.as_ptr()),
            SERVICE_CHANGE_CONFIG | SERVICE_QUERY_STATUS | SERVICE_START,
        )
    } {
        Ok(handle) => handle,
        Err(error) if error.code().0 as u32 & 0xffff == SERVICE_DOES_NOT_EXIST as u32 => {
            unsafe { CloseServiceHandle(manager) };
            return Ok(());
        }
        Err(error) => {
            unsafe { CloseServiceHandle(manager) };
            return Err(format!("打开服务 {} 失败：{error}", service.name));
        }
    };
    let target = service_start_type(&service.original_start_type);
    let configured = unsafe {
        ChangeServiceConfigW(
            handle,
            SERVICE_NO_CHANGE,
            target,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    }
    .as_bool();
    if !configured {
        let error = windows::core::Error::from_win32();
        unsafe {
            CloseServiceHandle(handle);
            CloseServiceHandle(manager);
        }
        return Err(format!("恢复服务 {} 启动类型失败：{error}", service.name));
    }

    if service.was_running && target != SERVICE_DISABLED {
        let mut buffer = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
        let mut needed = 0;
        let queried = unsafe {
            QueryServiceStatusEx(
                handle,
                SC_STATUS_PROCESS_INFO,
                Some(&mut buffer),
                &mut needed,
            )
        }
        .as_bool();
        if !queried {
            let error = windows::core::Error::from_win32();
            unsafe {
                CloseServiceHandle(handle);
                CloseServiceHandle(manager);
            }
            return Err(format!("读取服务 {} 运行状态失败：{error}", service.name));
        }
        let status =
            unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>()) };
        if status.dwCurrentState != SERVICE_RUNNING && status.dwCurrentState != SERVICE_STOPPED {
            unsafe {
                CloseServiceHandle(handle);
                CloseServiceHandle(manager);
            }
            return Err(format!("服务 {} 正在切换状态，请稍后重试。", service.name));
        }
        if status.dwCurrentState == SERVICE_STOPPED
            && !unsafe { StartServiceW(handle, None) }.as_bool()
        {
            let error = windows::core::Error::from_win32();
            unsafe {
                CloseServiceHandle(handle);
                CloseServiceHandle(manager);
            }
            return Err(format!("启动服务 {} 失败：{error}", service.name));
        }
        if status.dwCurrentState == SERVICE_STOPPED {
            if let Err(error) = wait_service_running(handle, &service.name) {
                unsafe {
                    CloseServiceHandle(handle);
                    CloseServiceHandle(manager);
                }
                return Err(error);
            }
        }
    }

    unsafe {
        CloseServiceHandle(handle);
        CloseServiceHandle(manager);
    }
    Ok(())
}

#[cfg(not(windows))]
fn restore_service(
    _service: &app_core::kudu_game_mode::KuduGameModeServiceSnapshot,
) -> Result<(), String> {
    Err("游戏模式恢复仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn service_start_type(value: &str) -> windows::Win32::System::Services::SERVICE_START_TYPE {
    use windows::Win32::System::Services::{
        SERVICE_AUTO_START, SERVICE_DEMAND_START, SERVICE_DISABLED,
    };
    match value {
        "Automatic" | "Boot" | "System" | "2" => SERVICE_AUTO_START,
        "Disabled" | "4" => SERVICE_DISABLED,
        "Manual" | "3" => SERVICE_DEMAND_START,
        _ => SERVICE_DEMAND_START,
    }
}

fn legacy_dword(value: i64) -> Result<u32, String> {
    if value < 0 {
        i32::try_from(value)
            .map(|signed| signed as u32)
            .map_err(|_| "恢复的注册表值超出 DWORD 范围。".to_owned())
    } else {
        u32::try_from(value).map_err(|_| "恢复的注册表值超出 DWORD 范围。".to_owned())
    }
}

#[cfg(windows)]
fn wait_service_running(
    handle: windows::Win32::Security::SC_HANDLE,
    name: &str,
) -> Result<(), String> {
    use windows::Win32::System::Services::{
        QueryServiceStatusEx, SC_STATUS_PROCESS_INFO, SERVICE_RUNNING, SERVICE_STATUS_PROCESS,
    };
    let deadline = Instant::now() + SERVICE_TIMEOUT;
    loop {
        let mut buffer = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
        let mut needed = 0;
        let queried = unsafe {
            QueryServiceStatusEx(
                handle,
                SC_STATUS_PROCESS_INFO,
                Some(&mut buffer),
                &mut needed,
            )
        }
        .as_bool();
        if !queried {
            return Err(format!(
                "读取服务 {name} 状态失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        let status =
            unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>()) };
        if status.dwCurrentState == SERVICE_RUNNING {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("等待服务 {name} 启动超时。"));
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn set_power_plan(guid: &str) -> Result<(), String> {
    if !is_guid(guid) {
        return Err("拒绝使用格式无效的电源计划标识。".to_owned());
    }
    run_system_executable("powercfg.exe", &["/SETACTIVE", guid], PROCESS_TIMEOUT)
}

fn restore_nagle_interface(
    interface: &app_core::kudu_game_mode::KuduGameModeNagleSnapshot,
) -> Result<(), String> {
    let suffix = interface
        .path
        .strip_prefix(NAGLE_PREFIX)
        .and_then(|value| value.strip_suffix('}'))
        .filter(|value| is_guid(value))
        .ok_or_else(|| "拒绝使用无效的 Nagle 注册表路径。".to_owned())?;
    let key =
        format!("SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\{{{suffix}}}");
    // An adapter may have been removed since activation. There is then no
    // remaining setting to restore, matching the original Game Mode behavior.
    if !registry_key_exists("HKLM", &key)? {
        return Ok(());
    }
    write_dword(
        "HKLM",
        &key,
        "TcpNoDelay",
        interface.original_tcp_no_delay.map(i64::from),
    )?;
    write_dword(
        "HKLM",
        &key,
        "TcpAckFrequency",
        interface.original_tcp_ack_frequency.map(i64::from),
    )
}

fn write_game_mode_tweak(path: &str, name: &str, value: Option<i64>) -> Result<(), String> {
    let (root, key) = match path {
        "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\GameDVR" => (
            "HKCU",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\GameDVR",
        ),
        "HKCU:\\System\\GameConfigStore" => ("HKCU", "System\\GameConfigStore"),
        "HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize" => (
            "HKCU",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        ),
        _ => return Err("拒绝使用不支持的游戏模式注册表路径。".to_owned()),
    };
    if !matches!(
        name,
        "AppCaptureEnabled"
            | "GameDVR_Enabled"
            | "GameDVR_FSEBehaviorMode"
            | "GameDVR_HonorUserFSEBehaviorMode"
            | "GameDVR_DXGIHonorFSEWindowsCompatible"
            | "GameDVR_EFSEFeatureFlags"
            | "EnableTransparency"
    ) {
        return Err("拒绝使用不支持的游戏模式注册表值。".to_owned());
    }
    write_dword(root, key, name, value)
}

#[cfg(windows)]
fn registry_key_exists(root: &str, path: &str) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, KEY_QUERY_VALUE, KEY_WOW64_64KEY,
    };
    let root = registry_root(root)?;
    let path = wide(path);
    let mut key = HKEY(0);
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(path.as_ptr()),
            0,
            KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    match status.0 {
        0 => {
            unsafe { RegCloseKey(key) };
            Ok(true)
        }
        REGISTRY_NOT_FOUND => Ok(false),
        REGISTRY_ACCESS_DENIED => Err("访问注册表键被拒绝。".to_owned()),
        code => Err(format!("打开注册表键失败：Windows 错误 {code}。")),
    }
}

#[cfg(windows)]
fn write_dword(root: &str, path: &str, name: &str, value: Option<i64>) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
        KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_DWORD, REG_OPEN_CREATE_OPTIONS,
    };
    let root = registry_root(root)?;
    let path_wide = wide(path);
    let name_wide = wide(name);
    let mut key = HKEY(0);
    if let Some(value) = value {
        let dword = legacy_dword(value)?;
        let status = unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR::from_raw(path_wide.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPEN_CREATE_OPTIONS(0),
                KEY_SET_VALUE | KEY_WOW64_64KEY,
                None,
                &mut key,
                None,
            )
        };
        if status.0 != 0 {
            return Err(format!("创建注册表键失败：Windows 错误 {}。", status.0));
        }
        let bytes = dword.to_le_bytes();
        let status = unsafe {
            RegSetValueExW(
                key,
                PCWSTR::from_raw(name_wide.as_ptr()),
                0,
                REG_DWORD,
                Some(&bytes),
            )
        };
        unsafe { RegCloseKey(key) };
        if status.0 != 0 {
            return Err(format!("写入注册表值失败：Windows 错误 {}。", status.0));
        }
        return Ok(());
    }

    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(path_wide.as_ptr()),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if status.0 == REGISTRY_NOT_FOUND {
        return Ok(());
    }
    if status.0 != 0 {
        return Err(format!("打开注册表键失败：Windows 错误 {}。", status.0));
    }
    let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(name_wide.as_ptr())) };
    unsafe { RegCloseKey(key) };
    if status.0 == 0 || status.0 == REGISTRY_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("删除注册表值失败：Windows 错误 {}。", status.0))
    }
}

#[cfg(windows)]
fn registry_root(root: &str) -> Result<windows::Win32::System::Registry::HKEY, String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    match root {
        "HKCU" => Ok(HKEY_CURRENT_USER),
        "HKLM" => Ok(HKEY_LOCAL_MACHINE),
        _ => Err("不支持的注册表根键。".to_owned()),
    }
}

#[cfg(windows)]
fn run_system_executable(name: &str, arguments: &[&str], timeout: Duration) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let executable = system_directory()?.join(name);
    let mut child = Command::new(&executable)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|error| format!("启动系统工具 {name} 失败：{error}"))?;
    let started = Instant::now();
    loop {
        match child
            .try_wait()
            .map_err(|error| format!("等待系统工具 {name} 失败：{error}"))?
        {
            Some(status) if status.success() => return Ok(()),
            Some(status) => return Err(format!("系统工具 {name} 返回退出码 {status}。")),
            None if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("系统工具 {name} 执行超时。"));
            }
            None => thread::sleep(Duration::from_millis(50)),
        }
    }
}

#[cfg(not(windows))]
fn registry_key_exists(_root: &str, _path: &str) -> Result<bool, String> {
    Err("游戏模式恢复仅支持 Windows。".to_owned())
}

#[cfg(not(windows))]
fn write_dword(_root: &str, _path: &str, _name: &str, _value: Option<i64>) -> Result<(), String> {
    Err("游戏模式恢复仅支持 Windows。".to_owned())
}

#[cfg(not(windows))]
fn run_system_executable(
    _name: &str,
    _arguments: &[&str],
    _timeout: Duration,
) -> Result<(), String> {
    Err("游戏模式恢复仅支持 Windows。".to_owned())
}

fn snapshot_path() -> Result<PathBuf, String> {
    let roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 APPDATA，无法读取 Kudu 游戏模式快照。".to_owned())?;
    if !roaming.is_absolute() {
        return Err("APPDATA 必须是绝对路径，无法读取 Kudu 游戏模式快照。".to_owned());
    }
    Ok(snapshot_path_under(&roaming, cfg!(debug_assertions)))
}

fn snapshot_path_under(roaming: &Path, development: bool) -> PathBuf {
    let user_data = roaming.join("Kudu");
    let data_directory = if development {
        user_data.join("Kudu-Dev")
    } else {
        user_data
    };
    data_directory.join("game-mode-snapshot.json")
}

fn read_snapshot() -> Result<Option<KuduGameModeSnapshot>, String> {
    read_snapshot_at(&snapshot_path()?)
}

fn read_snapshot_at(path: &Path) -> Result<Option<KuduGameModeSnapshot>, String> {
    let file = match open_snapshot_read(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("打开 Kudu 游戏模式快照失败：{error}")),
    };
    let metadata = file
        .metadata()
        .map_err(|error| format!("读取 Kudu 游戏模式快照属性失败：{error}"))?;
    if !metadata.is_file() || metadata.len() > MAX_SNAPSHOT_BYTES {
        return Err("Kudu 游戏模式快照不是普通文件或超过 1 MiB。".to_owned());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("Kudu 游戏模式快照不能是链接或重解析点。".to_owned());
        }
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_SNAPSHOT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 Kudu 游戏模式快照失败：{error}"))?;
    if bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
        return Err("Kudu 游戏模式快照超过 1 MiB。".to_owned());
    }
    let snapshot: KuduGameModeSnapshot = serde_json::from_slice(&bytes)
        .map_err(|error| format!("解析 Kudu 游戏模式快照失败：{error}"))?;
    snapshot.validate().map_err(str::to_owned)?;
    Ok(Some(snapshot))
}

#[cfg(windows)]
fn open_snapshot_read(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(not(windows))]
fn open_snapshot_read(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

fn write_snapshot(path: &Path, snapshot: &KuduGameModeSnapshot) -> Result<(), String> {
    snapshot.validate().map_err(str::to_owned)?;
    let parent = path
        .parent()
        .ok_or_else(|| "Kudu 游戏模式快照缺少父目录。".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("创建 Kudu 数据目录失败：{error}"))?;
    let bytes = serde_json::to_vec_pretty(snapshot)
        .map_err(|error| format!("序列化 Kudu 游戏模式快照失败：{error}"))?;
    if bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
        return Err("Kudu 游戏模式快照超过 1 MiB。".to_owned());
    }
    let temp_path = temporary_snapshot_path(path)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)
        .map_err(|error| format!("创建 Kudu 游戏模式临时快照失败：{error}"))?;
    let result = (|| {
        file.write_all(&bytes)
            .map_err(|error| format!("写入 Kudu 游戏模式快照失败：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("同步 Kudu 游戏模式快照失败：{error}"))?;
        drop(file);
        replace_snapshot_file(&temp_path, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

fn temporary_snapshot_path(path: &Path) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Kudu 游戏模式快照缺少父目录。".to_owned())?;
    let name = path
        .file_name()
        .ok_or_else(|| "Kudu 游戏模式快照缺少文件名。".to_owned())?
        .to_string_lossy();
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    Ok(parent.join(format!("{name}.{}.{}.tmp", std::process::id(), nonce)))
}

#[cfg(windows)]
fn replace_snapshot_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let source = wide_os(temporary.as_os_str());
    let target = wide_os(destination.as_os_str());
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(target.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved.as_bool() {
        Ok(())
    } else {
        Err(format!(
            "替换 Kudu 游戏模式快照失败：{}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(not(windows))]
fn replace_snapshot_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    fs::rename(temporary, destination)
        .map_err(|error| format!("替换 Kudu 游戏模式快照失败：{error}"))
}

fn remove_snapshot(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("删除 Kudu 游戏模式快照失败：{error}")),
    }
}

#[cfg(windows)]
fn system_directory() -> Result<PathBuf, String> {
    let mut buffer = vec![0u16; 32_768];
    let length = unsafe {
        windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buffer))
    } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(format!(
            "读取 Windows 系统目录失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    buffer.truncate(length);
    Ok(PathBuf::from(String::from_utf16_lossy(&buffer)))
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

#[cfg(windows)]
fn wide_os(value: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().chain([0]).collect()
}

fn is_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23]
            .into_iter()
            .all(|index| bytes[index] == b'-')
        && bytes.iter().enumerate().all(|(index, byte)| {
            [8, 13, 18, 23].contains(&index)
                || byte.is_ascii_digit()
                || (b'a'..=b'f').contains(byte)
                || (b'A'..=b'F').contains(byte)
        })
}

const FOCUS_ASSIST_KEY: &str =
    "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings";
const FOCUS_ASSIST_VALUE: &str = "NOC_GLOBAL_SETTING_TOASTS_ENABLED";

#[cfg(test)]
mod tests {
    use super::{
        iso_timestamp, process_names_match, read_snapshot_at, remove_snapshot,
        replace_snapshot_file, snapshot_path_under, temporary_snapshot_path, write_snapshot,
        MAX_SNAPSHOT_BYTES,
    };
    use app_core::kudu_game_mode::{KuduGameModeServiceSnapshot, KuduGameModeSnapshot};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("kudu-game-mode-{nonce}"));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_snapshot() -> KuduGameModeSnapshot {
        KuduGameModeSnapshot {
            activated_at: "2026-10-23T12:00:00.000Z".to_owned(),
            active: false,
            services: vec![KuduGameModeServiceSnapshot {
                name: "WSearch".to_owned(),
                original_start_type: "Automatic".to_owned(),
                was_running: true,
            }],
            killed_processes: Vec::new(),
            original_power_plan_guid: None,
            original_focus_assist_state: None,
            power_save_blocker_id: None,
            nagle_interfaces: Vec::new(),
            registry_tweaks: Vec::new(),
            restore_errors: None,
        }
    }

    #[test]
    fn snapshot_path_matches_kudu_user_data_for_packaged_and_development_builds() {
        let roaming = PathBuf::from(r"C:\Users\Test\AppData\Roaming");
        assert_eq!(
            snapshot_path_under(&roaming, false),
            roaming.join("Kudu").join("game-mode-snapshot.json")
        );
        assert_eq!(
            snapshot_path_under(&roaming, true),
            roaming
                .join("Kudu")
                .join("Kudu-Dev")
                .join("game-mode-snapshot.json")
        );
    }

    #[test]
    fn snapshot_read_and_write_round_trip_legacy_camel_case_fields() {
        let temp = TempDir::new();
        let path = temp.0.join("game-mode-snapshot.json");
        write_snapshot(&path, &sample_snapshot()).unwrap();
        let loaded = read_snapshot_at(&path).unwrap().unwrap();
        assert_eq!(loaded, sample_snapshot());
        assert!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap()
                ["activatedAt"]
                .is_string()
        );
    }

    #[test]
    fn snapshot_read_refuses_malformed_and_oversized_files() {
        let temp = TempDir::new();
        let path = temp.0.join("game-mode-snapshot.json");
        fs::write(&path, b"not json").unwrap();
        assert!(read_snapshot_at(&path).is_err());
        fs::write(&path, vec![b' '; MAX_SNAPSHOT_BYTES as usize + 1]).unwrap();
        assert!(read_snapshot_at(&path).unwrap_err().contains("超过 1 MiB"));
    }

    #[test]
    fn snapshot_replace_and_remove_are_atomic_file_operations() {
        let temp = TempDir::new();
        let path = temp.0.join("game-mode-snapshot.json");
        let temporary = temporary_snapshot_path(&path).unwrap();
        fs::write(&temporary, b"new snapshot").unwrap();
        replace_snapshot_file(&temporary, &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new snapshot");
        remove_snapshot(&path).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn legacy_signed_dword_values_keep_their_registry_bit_pattern() {
        assert_eq!(super::legacy_dword(-1).unwrap(), u32::MAX);
        assert_eq!(super::legacy_dword(i32::MIN as i64).unwrap(), 0x8000_0000);
        assert_eq!(
            super::legacy_dword(i32::MIN as i64 - 1).unwrap_err(),
            "恢复的注册表值超出 DWORD 范围。"
        );
        assert_eq!(super::legacy_dword(u32::MAX as i64).unwrap(), u32::MAX);
        assert!(super::legacy_dword(u32::MAX as i64 + 1).is_err());
    }

    #[test]
    fn activation_timestamp_uses_legacy_iso_utc_shape() {
        assert_eq!(iso_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn game_process_matching_ignores_exe_suffix_and_case() {
        assert!(process_names_match("Cyberpunk2077.exe", "cyberpunk2077"));
        assert!(process_names_match("cs2", "CS2.EXE"));
        assert!(!process_names_match("not-cs2.exe", "cs2"));
    }
}
