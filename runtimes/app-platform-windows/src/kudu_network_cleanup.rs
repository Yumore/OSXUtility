use app_core::kudu_network_cleanup::{
    DnsAdapterConfiguration, DnsBenchmarkResult, DnsProbeOutcome, DnsProbeResult,
    KuduNetworkCleanupProvider, NetworkCleanupItem, NetworkCleanupKind, NetworkCleanupResult,
    NetworkCleanupScan,
};
use app_core::operation_id::OperationId;
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Output, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const NETWORK_PROFILES_KEY: &str =
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\NetworkList\Profiles";
const DNS_CACHE_WMI_TIMEOUT: Duration = Duration::from_secs(10);
const DNS_CACHE_WMI_ENUM_TIMEOUT_MS: i32 = 1_000;
const MAX_DNS_CACHE_ROWS: usize = 100_000;
const MAX_DNS_ADAPTER_BUFFER_BYTES: u32 = 1024 * 1024;
const MAX_DNS_ADAPTERS: usize = 256;
const MAX_DNS_SERVERS_PER_ADAPTER: usize = 32;
const DNS_BENCHMARK_PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);

#[derive(Clone)]
enum Target {
    DnsCache,
    WifiProfile(String),
    ArpCache,
    NetworkHistory(String),
}

struct PendingItem {
    kind: NetworkCleanupKind,
    label: String,
    detail: String,
    selected_by_default: bool,
    target: Target,
}

#[derive(Default)]
struct State {
    sessions: VecDeque<HashMap<String, Target>>,
}

#[derive(Default)]
pub struct WindowsKuduNetworkCleanup {
    state: Mutex<State>,
}

impl KuduNetworkCleanupProvider for WindowsKuduNetworkCleanup {
    fn scan(&self) -> Result<NetworkCleanupScan, String> {
        let mut items = Vec::new();
        let mut warnings = Vec::new();
        let dns_configuration = match query_dns_adapter_configuration() {
            Ok(configuration) => configuration,
            Err(error) => {
                warnings.push(format!("无法读取当前 DNS 服务配置：{error}"));
                Vec::new()
            }
        };
        let mut targets = HashMap::new();
        let id_prefix = OperationId::new().to_string();

        match run_system("ipconfig.exe", &["/displaydns"]) {
            Ok(output) if output.status.success() => {
                let text = decode_native_output(&output.stdout);
                let mut count = count_dns_cache_entries(&text);
                // ipconfig localizes the "Record Name" heading. If its output does not match
                // the known English/Chinese headings, use the locale-independent DNS client WMI
                // provider before concluding that the cache is empty.
                if count == 0 {
                    match query_dns_cache_count() {
                        Ok(fallback_count) => count = fallback_count,
                        Err(error) => warnings.push(format!("无法确定 DNS 缓存条目数：{error}")),
                    }
                }
                if count > 0 {
                    add_item(
                        &mut items,
                        &mut targets,
                        &id_prefix,
                        PendingItem {
                            kind: NetworkCleanupKind::DnsCache,
                            label: "DNS Resolver Cache".to_owned(),
                            detail: format!(
                                "{count} cached entries — flushing forces fresh DNS lookups"
                            ),
                            selected_by_default: true,
                            target: Target::DnsCache,
                        },
                    );
                }
            }
            Ok(_) => warnings.push("读取 DNS 缓存失败。".to_owned()),
            Err(error) => warnings.push(format!("无法读取 DNS 缓存：{error}")),
        }

        match run_system("netsh.exe", &["wlan", "show", "profiles"]) {
            Ok(output) if output.status.success() => {
                let text = decode_native_output(&output.stdout);
                for line in text.lines() {
                    let lower = line.to_lowercase();
                    if !(lower.contains("all user profile")
                        || lower.contains("current user profile")
                        || line.contains("所有用户配置文件")
                        || line.contains("当前用户配置文件"))
                    {
                        continue;
                    }
                    if let Some((_, name)) = line.split_once(':') {
                        let name = name.trim();
                        if !name.is_empty() && !name.chars().any(char::is_control) {
                            add_item(
                                &mut items,
                                &mut targets,
                                &id_prefix,
                                PendingItem {
                                    kind: NetworkCleanupKind::WifiProfile,
                                    label: name.to_owned(),
                                    detail: "Wi-Fi profile".to_owned(),
                                    selected_by_default: false,
                                    target: Target::WifiProfile(name.to_owned()),
                                },
                            );
                        }
                    }
                }
            }
            Ok(_) => warnings.push("读取 Wi-Fi 配置失败。".to_owned()),
            Err(error) => warnings.push(format!("无法读取 Wi-Fi 配置：{error}")),
        }

        match run_system("arp.exe", &["-a"]) {
            Ok(output) if output.status.success() => {
                let count = count_arp_entries(&decode_native_output(&output.stdout));
                if count > 0 {
                    add_item(
                        &mut items,
                        &mut targets,
                        &id_prefix,
                        PendingItem {
                            kind: NetworkCleanupKind::ArpCache,
                            label: "ARP Cache".to_owned(),
                            detail: format!(
                                "{count} entries — maps IP addresses to hardware addresses"
                            ),
                            selected_by_default: true,
                            target: Target::ArpCache,
                        },
                    );
                }
            }
            Ok(_) => warnings.push("读取 ARP 缓存失败。".to_owned()),
            Err(error) => warnings.push(format!("无法读取 ARP 缓存：{error}")),
        }

        match run_system("reg.exe", &["query", NETWORK_PROFILES_KEY, "/s"]) {
            Ok(output) if output.status.success() => {
                let mut current_guid = None;
                let text = decode_native_output(&output.stdout);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if let Some(guid) = trimmed
                        .strip_prefix("HKEY_LOCAL_MACHINE\\")
                        .and_then(|path| path.rsplit('\\').next())
                        .filter(|guid| is_guid(guid))
                    {
                        current_guid = Some(guid.to_owned());
                    }
                    let parts = trimmed.split_whitespace().collect::<Vec<_>>();
                    if parts.len() >= 3
                        && parts[0].eq_ignore_ascii_case("ProfileName")
                        && parts[1].eq_ignore_ascii_case("REG_SZ")
                    {
                        if let Some(guid) = current_guid.clone() {
                            let name = parts[2..].join(" ");
                            add_item(
                                &mut items,
                                &mut targets,
                                &id_prefix,
                                PendingItem {
                                    kind: NetworkCleanupKind::NetworkHistory,
                                    label: name,
                                    detail: format!("Saved network profile · {guid}"),
                                    selected_by_default: false,
                                    target: Target::NetworkHistory(guid),
                                },
                            );
                        }
                    }
                }
            }
            Ok(_) => warnings.push("读取 Windows 网络历史记录失败。".to_owned()),
            Err(error) => warnings.push(format!("无法读取 Windows 网络历史记录：{error}")),
        }

        let mut state = self
            .state
            .lock()
            .map_err(|_| "网络清理状态锁已损坏。".to_owned())?;
        state.sessions.push_back(targets);
        while state.sessions.len() > 3 {
            state.sessions.pop_front();
        }
        Ok(NetworkCleanupScan {
            items,
            warnings,
            dns_configuration,
        })
    }

    fn clean(&self, item_ids: &[String]) -> Result<NetworkCleanupResult, String> {
        if item_ids.len() > 10_000 {
            return Err("选择的网络清理项目过多。".to_owned());
        }
        let targets = {
            let state = self
                .state
                .lock()
                .map_err(|_| "网络清理状态锁已损坏。".to_owned())?;
            let mut selected = Vec::new();
            for id in item_ids {
                if let Some(target) = state
                    .sessions
                    .iter()
                    .rev()
                    .find_map(|session| session.get(id))
                {
                    if !selected
                        .iter()
                        .any(|(existing, _): &(String, Target)| existing == id)
                    {
                        selected.push((id.clone(), target.clone()));
                    }
                }
            }
            selected
        };

        let mut result = NetworkCleanupResult {
            cleaned: 0,
            failed: 0,
            details: Vec::new(),
        };
        for (_, target) in targets {
            let (name, command, args): (&str, &str, Vec<String>) = match target {
                Target::DnsCache => ("DNS 缓存", "ipconfig.exe", vec!["/flushdns".to_owned()]),
                Target::WifiProfile(name) => (
                    "Wi-Fi 配置",
                    "netsh.exe",
                    vec![
                        "wlan".to_owned(),
                        "delete".to_owned(),
                        "profile".to_owned(),
                        format!("name={name}"),
                    ],
                ),
                Target::ArpCache => ("ARP 缓存", "arp.exe", vec!["-d".to_owned(), "*".to_owned()]),
                Target::NetworkHistory(guid) => (
                    "网络历史",
                    "reg.exe",
                    vec![
                        "delete".to_owned(),
                        format!("{NETWORK_PROFILES_KEY}\\{guid}"),
                        "/f".to_owned(),
                    ],
                ),
            };
            let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
            match run_system(command, &refs) {
                Ok(output) if output.status.success() => {
                    result.cleaned += 1;
                    result.details.push(format!("已清理：{name}"));
                }
                Ok(output) => {
                    result.failed += 1;
                    result.details.push(format!(
                        "清理失败：{name}（退出码 {:?}）",
                        output.status.code()
                    ));
                }
                Err(error) => {
                    result.failed += 1;
                    result.details.push(format!("清理失败：{name}（{error}）"));
                }
            }
        }
        Ok(result)
    }

    fn benchmark_dns(&self) -> Result<DnsBenchmarkResult, String> {
        benchmark_public_dns_tcp_connections()
    }
}

fn benchmark_public_dns_tcp_connections() -> Result<DnsBenchmarkResult, String> {
    use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};

    let targets = [
        ("Google", "8.8.8.8", Ipv4Addr::new(8, 8, 8, 8)),
        ("Cloudflare", "1.1.1.1", Ipv4Addr::new(1, 1, 1, 1)),
    ];
    let probes = targets
        .into_iter()
        .map(|(provider, server, address)| {
            let started = Instant::now();
            match TcpStream::connect_timeout(
                &SocketAddrV4::new(address, 53).into(),
                DNS_BENCHMARK_PROBE_TIMEOUT,
            ) {
                Ok(stream) => {
                    drop(stream);
                    DnsProbeResult {
                        provider: provider.to_owned(),
                        server: server.to_owned(),
                        outcome: DnsProbeOutcome::Connected,
                        connect_time_ms: Some(
                            started.elapsed().as_millis().min(u64::MAX as u128) as u64
                        ),
                    }
                }
                Err(error) => DnsProbeResult {
                    provider: provider.to_owned(),
                    server: server.to_owned(),
                    outcome: if matches!(
                        error.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) {
                        DnsProbeOutcome::TimedOut
                    } else {
                        DnsProbeOutcome::Failed
                    },
                    connect_time_ms: None,
                },
            }
        })
        .collect();
    Ok(DnsBenchmarkResult { probes })
}

#[cfg(windows)]
fn query_dns_adapter_configuration() -> Result<Vec<DnsAdapterConfiguration>, String> {
    use std::mem::size_of;
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GET_ADAPTERS_ADDRESSES_FLAGS, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::Networking::WinSock::AF_UNSPEC;

    let mut required_bytes = 0u32;
    let probe = unsafe {
        GetAdaptersAddresses(
            AF_UNSPEC.0 as u32,
            GET_ADAPTERS_ADDRESSES_FLAGS(0),
            None,
            None,
            &mut required_bytes,
        )
    };
    if probe != ERROR_BUFFER_OVERFLOW.0 || required_bytes == 0 {
        return Err(format!("Windows 网络接口枚举返回错误码 {probe}。"));
    }
    if required_bytes > MAX_DNS_ADAPTER_BUFFER_BYTES {
        return Err("Windows 网络接口数据超过 1 MiB 上限。".to_owned());
    }

    let word_count = (required_bytes as usize).div_ceil(size_of::<usize>());
    let mut buffer = vec![0usize; word_count];
    let mut available_bytes = required_bytes;
    let result = unsafe {
        GetAdaptersAddresses(
            AF_UNSPEC.0 as u32,
            GET_ADAPTERS_ADDRESSES_FLAGS(0),
            None,
            Some(buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
            &mut available_bytes,
        )
    };
    if result != ERROR_SUCCESS.0 {
        return Err(format!("Windows 网络接口枚举未完成，错误码 {result}。"));
    }

    let mut configurations = Vec::new();
    let mut adapter = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    for adapter_index in 0..MAX_DNS_ADAPTERS {
        if adapter.is_null() {
            break;
        }
        let current = unsafe { &*adapter };
        let mut servers = Vec::new();
        let mut dns_server = current.FirstDnsServerAddress;
        for _ in 0..MAX_DNS_SERVERS_PER_ADAPTER {
            if dns_server.is_null() {
                break;
            }
            let address = unsafe { &(*dns_server).Address };
            if let Some(server) = format_dns_socket_address(address)? {
                if !servers.contains(&server) {
                    servers.push(server);
                }
            }
            dns_server = unsafe { (*dns_server).Next };
        }
        if !dns_server.is_null() {
            return Err("某个网络接口的 DNS 服务器数量超过 32 项上限。".to_owned());
        }
        if !servers.is_empty() {
            let interface_name = if current.FriendlyName.is_null() {
                String::new()
            } else {
                unsafe { current.FriendlyName.to_string() }.unwrap_or_default()
            }
            .chars()
            .filter(|character| !character.is_control())
            .take(128)
            .collect::<String>();
            configurations.push(DnsAdapterConfiguration {
                interface_name: if interface_name.trim().is_empty() {
                    format!("网络接口 {}", adapter_index + 1)
                } else {
                    interface_name
                },
                servers,
            });
        }
        adapter = current.Next;
    }
    if !adapter.is_null() {
        return Err("网络接口数量超过 256 项上限。".to_owned());
    }
    Ok(configurations)
}

#[cfg(not(windows))]
fn query_dns_adapter_configuration() -> Result<Vec<DnsAdapterConfiguration>, String> {
    Err("当前平台不支持读取 Windows DNS 配置。".to_owned())
}

#[cfg(windows)]
fn format_dns_socket_address(
    address: &windows::Win32::Networking::WinSock::SOCKET_ADDRESS,
) -> Result<Option<String>, String> {
    use std::mem::size_of;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, SOCKADDR_IN, SOCKADDR_IN6};

    let socket_address = address.lpSockaddr;
    if socket_address.is_null() || address.iSockaddrLength < size_of::<u16>() as i32 {
        return Err("Windows DNS 配置包含无效的网络地址。".to_owned());
    }
    let family = unsafe { (*socket_address).sa_family };
    if family == AF_INET {
        if address.iSockaddrLength < size_of::<SOCKADDR_IN>() as i32 {
            return Err("Windows DNS 配置包含截断的 IPv4 地址。".to_owned());
        }
        let socket_address = unsafe { &*socket_address.cast::<SOCKADDR_IN>() };
        let bytes = unsafe { socket_address.sin_addr.S_un.S_un_b };
        return Ok(Some(
            Ipv4Addr::new(bytes.s_b1, bytes.s_b2, bytes.s_b3, bytes.s_b4).to_string(),
        ));
    }
    if family == AF_INET6 {
        if address.iSockaddrLength < size_of::<SOCKADDR_IN6>() as i32 {
            return Err("Windows DNS 配置包含截断的 IPv6 地址。".to_owned());
        }
        let socket_address = unsafe { &*socket_address.cast::<SOCKADDR_IN6>() };
        let bytes = unsafe { socket_address.sin6_addr.u.Byte };
        let address = Ipv6Addr::from(bytes);
        let scope_id = unsafe { socket_address.Anonymous.sin6_scope_id };
        let formatted = if scope_id == 0 {
            address.to_string()
        } else {
            format!("{address}%{scope_id}")
        };
        return Ok(Some(formatted));
    }
    Err("Windows DNS 配置包含不支持的地址类型。".to_owned())
}

fn add_item(
    items: &mut Vec<NetworkCleanupItem>,
    targets: &mut HashMap<String, Target>,
    prefix: &str,
    pending: PendingItem,
) {
    let id = format!("{prefix}-{}", items.len());
    items.push(NetworkCleanupItem {
        id: id.clone(),
        kind: pending.kind,
        label: pending.label,
        detail: pending.detail,
        selected_by_default: pending.selected_by_default,
    });
    targets.insert(id, pending.target);
}

fn run_system(executable: &str, args: &[&str]) -> Result<Output, String> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| "无法读取 Windows SystemRoot。".to_owned())?;
    let executable_path = root.join("System32").join(executable);
    let started_at = SystemTime::now();
    let log_started = Instant::now();
    let mut command = Command::new(&executable_path);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command
        .spawn()
        .map_err(|error| format!("启动 {executable} 失败：{error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("无法读取 {executable} 标准输出。"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("无法读取 {executable} 错误输出。"))?;
    let stdout_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut stdout = stdout;
        stdout.read_to_end(&mut bytes).map(|_| bytes)
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut stderr = stderr;
        stderr.read_to_end(&mut bytes).map(|_| bytes)
    });
    let started = Instant::now();
    loop {
        let status = child
            .try_wait()
            .map_err(|error| format!("读取 {executable} 状态失败：{error}"))?;
        if let Some(status) = status {
            let output = collect_output(status, stdout_reader, stderr_reader, executable)?;
            log_system_process(
                &executable_path,
                started_at,
                log_started.elapsed(),
                false,
                &output,
            );
            return Ok(output);
        }
        if started.elapsed() >= Duration::from_secs(10) {
            let _ = child.kill();
            if let Ok(status) = child.wait() {
                if let Ok(output) = collect_output(status, stdout_reader, stderr_reader, executable)
                {
                    log_system_process(
                        &executable_path,
                        started_at,
                        log_started.elapsed(),
                        true,
                        &output,
                    );
                }
            }
            return Err(format!("{executable} 执行超过 10 秒，已终止。"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn log_system_process(
    executable: &std::path::Path,
    started_at: SystemTime,
    elapsed: Duration,
    timed_out: bool,
    output: &Output,
) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let _ = crate::append_system_process_log(crate::SystemProcessLogCapture {
        executable,
        started_at,
        exit_code: output.status.code(),
        elapsed,
        timed_out,
        cancelled: false,
        stdout: &stdout,
        stderr: &stderr,
        stdout_truncated: false,
        stderr_truncated: false,
    });
}

fn collect_output(
    status: ExitStatus,
    stdout_reader: std::thread::JoinHandle<std::io::Result<Vec<u8>>>,
    stderr_reader: std::thread::JoinHandle<std::io::Result<Vec<u8>>>,
    executable: &str,
) -> Result<Output, String> {
    let stdout = stdout_reader
        .join()
        .map_err(|_| format!("{executable} 标准输出读取任务异常退出。"))?
        .map_err(|error| format!("读取 {executable} 标准输出失败：{error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| format!("{executable} 错误输出读取任务异常退出。"))?
        .map_err(|error| format!("读取 {executable} 错误输出失败：{error}"))?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn is_guid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 38
        && bytes[0] == b'{'
        && bytes[37] == b'}'
        && bytes[1..37]
            .iter()
            .enumerate()
            .all(|(index, byte)| match index {
                8 | 13 | 18 | 23 => *byte == b'-',
                _ => byte.is_ascii_hexdigit(),
            })
}

fn count_arp_entries(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            line.split_whitespace()
                .next()
                .and_then(|address| address.parse::<std::net::Ipv4Addr>().ok())
                .is_some()
        })
        .count()
}

fn count_dns_cache_entries(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            let line = line.trim().to_lowercase();
            line.starts_with("record name") || line.starts_with("记录名称")
        })
        .count()
}

fn query_dns_cache_count() -> Result<usize, String> {
    use windows::core::{BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_FALSE, WBEM_S_TIMEDOUT,
    };

    const CLSID_WBEM_LOCATOR: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
    const NAMESPACE: &str = "ROOT\\StandardCimv2";
    const QUERY: &str = "SELECT Entry FROM MSFT_DNSClientCache";

    let started = Instant::now();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 DNS 缓存 WMI 失败：{error}"))?;
    let _com_apartment = DnsCacheComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建 DNS 缓存 WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator
            .ConnectServer(
                &BSTR::from(NAMESPACE),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &BSTR::new(),
                None,
            )
            .map_err(|error| format!("连接 DNS 缓存 WMI 命名空间失败：{error}"))?
    };
    if started.elapsed() >= DNS_CACHE_WMI_TIMEOUT {
        return Err("连接 DNS 缓存 WMI 超时。".to_owned());
    }
    unsafe {
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOLE_AUTHENTICATION_CAPABILITIES(0),
        )
        .map_err(|error| format!("设置 DNS 缓存 WMI 权限失败：{error}"))?;
    }
    let enumerator: IEnumWbemClassObject = unsafe {
        services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(QUERY),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(|error| format!("查询 DNS 客户端缓存失败：{error}"))?
    };

    let mut count = 0usize;
    loop {
        if started.elapsed() >= DNS_CACHE_WMI_TIMEOUT {
            return Err("枚举 DNS 缓存 WMI 超时。".to_owned());
        }
        let mut objects = [None];
        let mut returned = 0u32;
        let status =
            unsafe { enumerator.Next(DNS_CACHE_WMI_ENUM_TIMEOUT_MS, &mut objects, &mut returned) };
        if status.0 == WBEM_S_TIMEDOUT.0 {
            if returned == 0 {
                continue;
            }
        } else if status.0 == WBEM_S_FALSE.0 {
            if returned == 0 {
                break;
            }
            return Err("DNS 缓存 WMI 返回不完整的枚举状态。".to_owned());
        } else if status.0 < 0 {
            return Err(format!("读取 DNS 缓存 WMI 失败：{status:?}"));
        } else if returned == 0 {
            return Err("DNS 缓存 WMI 未完成枚举，却未返回对象。".to_owned());
        }

        if returned != 1 || objects[0].is_none() {
            return Err("DNS 缓存 WMI 返回了异常的对象数量或空对象。".to_owned());
        }
        count = count.saturating_add(returned as usize);
        if count > MAX_DNS_CACHE_ROWS {
            return Err("DNS 缓存 WMI 记录超过安全上限。".to_owned());
        }
    }
    Ok(count)
}

struct DnsCacheComApartment;

impl Drop for DnsCacheComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

fn decode_native_output(bytes: &[u8]) -> String {
    let code_page = unsafe { windows::Win32::Globalization::GetOEMCP() };
    super::hosts_update::decode_windows_code_page(bytes, code_page)
        .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::{count_dns_cache_entries, is_guid};

    #[test]
    fn only_canonical_guid_can_be_used_for_registry_target() {
        assert!(is_guid("{ABCDEF12-1234-ABCD-9876-ABCDEF123456}"));
        assert!(!is_guid("{ABCDEF12-ZZZZ-ABCD-9876-ABCDEF123456}"));
        assert!(!is_guid("{ABCDEF12-1234-ABCD-9876-ABCDEF123456}/x"));
        assert!(!is_guid("{你好你好-1234-ABCD-9876-ABCDEF123456}"));
    }

    #[test]
    fn arp_count_ignores_interface_headers_and_invalid_addresses() {
        let output = "Interface: 192.168.1.12 --- 0x7\n  192.168.1.1  00-11-22-33-44-55  dynamic\n  invalid 00-11-22-33-44-55\n";
        assert_eq!(super::count_arp_entries(output), 1);
    }

    #[test]
    fn dns_count_handles_english_and_simplified_chinese_ipconfig_labels() {
        let output = "Record Name . . . . . : example.test\n记录名称 . . . . . . . : example.cn\nName: not-a-record-heading\n";
        assert_eq!(count_dns_cache_entries(output), 2);
    }
}
