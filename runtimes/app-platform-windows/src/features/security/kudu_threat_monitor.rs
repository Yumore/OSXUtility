use app_core::kudu_threat_monitor::{
    parse_threat_blacklist, ActiveTcpConnection, DnsCacheEntry, ThreatBlacklist,
    ThreatMonitorNetworkProvider, MAX_BLACKLIST_BYTES,
};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{IpAddr, ToSocketAddrs};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use url::Url;

const MAX_REDIRECTS: usize = 5;
const DOWNLOAD_TIMEOUT_SECONDS: u64 = 60;
const DNS_CACHE_QUERY_TIMEOUT: Duration = Duration::from_secs(15);
const DNS_CACHE_ENUM_TIMEOUT_MS: i32 = 1_000;
const MAX_DNS_CACHE_ROWS: usize = 100_000;

pub(crate) struct ThreatHttpResponse {
    pub status: u32,
    pub body: Vec<u8>,
    pub location: Option<String>,
}

/// Injectable system/network boundary for threat monitoring. Tests use fake results and never
/// invoke netstat, PowerShell, DNS, or HTTP.
pub(crate) trait ThreatMonitorProvider: ThreatMonitorNetworkProvider {
    fn resolve_host(&self, host: &str) -> Result<Vec<IpAddr>, String>;
    fn get_url(&self, url: &Url) -> Result<ThreatHttpResponse, String>;
}

#[derive(Clone, Debug)]
pub(crate) struct ThreatBlacklistStore {
    directory: PathBuf,
}

impl ThreatBlacklistStore {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    pub(crate) fn load(&self) -> Result<Option<ThreatBlacklist>, String> {
        let path = self.directory.join("threat-blacklist.json");
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("读取威胁黑名单失败：{error}")),
        };
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() > MAX_BLACKLIST_BYTES as u64
        {
            return Ok(None);
        }
        let file = fs::File::open(path).map_err(|error| format!("打开威胁黑名单失败：{error}"))?;
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_BLACKLIST_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("读取威胁黑名单失败：{error}"))?;
        Ok(parse_threat_blacklist(&bytes).ok())
    }

    pub(crate) fn save(&self, blacklist: &ThreatBlacklist) -> Result<(), String> {
        fs::create_dir_all(&self.directory)
            .map_err(|error| format!("创建威胁黑名单目录失败：{error}"))?;
        let path = self.directory.join("threat-blacklist.json");
        reject_symlink_if_present(&path)?;
        static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let suffix = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = self.directory.join(format!(
            ".threat-blacklist-{}-{suffix}.tmp",
            std::process::id()
        ));
        let bytes = serde_json::to_vec(blacklist)
            .map_err(|error| format!("序列化威胁黑名单失败：{error}"))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| format!("创建威胁黑名单临时文件失败：{error}"))?;
        let result = (|| {
            file.write_all(&bytes)
                .map_err(|error| format!("写入威胁黑名单临时文件失败：{error}"))?;
            file.sync_all()
                .map_err(|error| format!("同步威胁黑名单临时文件失败：{error}"))?;
            drop(file);
            reject_symlink_if_present(&path)?;
            fs::rename(&temporary, &path)
                .map_err(|error| format!("原子更新威胁黑名单失败：{error}"))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn reject_symlink_if_present(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err("威胁黑名单目标不是普通文件。".to_owned())
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("检查威胁黑名单目标失败：{error}")),
    }
}

pub(crate) struct WindowsKuduThreatMonitorProvider;

impl ThreatMonitorNetworkProvider for WindowsKuduThreatMonitorProvider {
    fn established_connections(&self) -> Vec<ActiveTcpConnection> {
        let Ok(output) =
            run_command_timeout("netstat", &["-ano", "-p", "tcp"], Duration::from_secs(15))
        else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        parse_netstat(&String::from_utf8_lossy(&output.stdout), "ESTABLISHED")
            .into_iter()
            .filter(|connection| !is_loopback(&connection.remote_address))
            .collect()
    }

    fn listening_ports(&self) -> Vec<u16> {
        let Ok(output) =
            run_command_timeout("netstat", &["-ano", "-p", "tcp"], Duration::from_secs(15))
        else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        parse_netstat(&String::from_utf8_lossy(&output.stdout), "LISTENING")
            .into_iter()
            .map(|connection| connection.local_port)
            .collect()
    }

    fn dns_cache_entries(&self) -> Vec<DnsCacheEntry> {
        query_dns_cache_entries().unwrap_or_default()
    }
}

fn query_dns_cache_entries() -> Result<Vec<DnsCacheEntry>, String> {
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
    const QUERY: &str = "SELECT Entry, Data FROM MSFT_DNSClientCache";

    let started = Instant::now();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 DNS 缓存 WMI 失败：{error}"))?;
    let _com_apartment = ThreatMonitorComApartment;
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
    if started.elapsed() >= DNS_CACHE_QUERY_TIMEOUT {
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
    if started.elapsed() >= DNS_CACHE_QUERY_TIMEOUT {
        return Err("查询 DNS 客户端缓存超时。".to_owned());
    }

    let mut entries = Vec::new();
    let mut row_count = 0usize;
    loop {
        if started.elapsed() >= DNS_CACHE_QUERY_TIMEOUT {
            return Err("枚举 DNS 缓存 WMI 超时。".to_owned());
        }
        let mut objects = [None];
        let mut returned = 0u32;
        let status =
            unsafe { enumerator.Next(DNS_CACHE_ENUM_TIMEOUT_MS, &mut objects, &mut returned) };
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
        row_count += returned as usize;
        if row_count > MAX_DNS_CACHE_ROWS {
            return Err("DNS 缓存 WMI 记录超过安全上限。".to_owned());
        }
        let Some(object) = objects[0].as_ref() else {
            return Err("DNS 缓存 WMI 返回了空对象。".to_owned());
        };
        let Some(domain) = read_dns_cache_string(object, "Entry")? else {
            continue;
        };
        let resolved_address =
            read_dns_cache_string(object, "Data")?.filter(|value| !value.is_empty());
        entries.push(DnsCacheEntry {
            domain: domain.to_lowercase(),
            resolved_address,
        });
    }
    Ok(entries)
}

fn read_dns_cache_string(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<Option<String>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_NULL};

    let property_name = property
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut value = ThreatMonitorVariantGuard::default();
    unsafe {
        object
            .Get(
                PCWSTR::from_raw(property_name.as_ptr()),
                0,
                &mut value.0,
                None,
                None,
            )
            .map_err(|error| format!("读取 DNS 缓存 WMI 属性 {property} 失败：{error}"))?;
    }
    unsafe {
        let variant = &value.0.Anonymous.Anonymous;
        if variant.vt == VT_BSTR {
            Ok(Some(variant.Anonymous.bstrVal.to_string()))
        } else if variant.vt == VT_NULL || variant.vt == VT_EMPTY {
            Ok(None)
        } else {
            Ok(None)
        }
    }
}

#[derive(Default)]
struct ThreatMonitorVariantGuard(windows::Win32::System::Com::VARIANT);

impl Drop for ThreatMonitorVariantGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Ole::VariantClear(&mut self.0) };
    }
}

struct ThreatMonitorComApartment;

impl Drop for ThreatMonitorComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

impl ThreatMonitorProvider for WindowsKuduThreatMonitorProvider {
    fn resolve_host(&self, host: &str) -> Result<Vec<IpAddr>, String> {
        let addresses = (host, 443)
            .to_socket_addrs()
            .map_err(|error| format!("DNS 公网校验失败：{error}"))?
            .map(|address| address.ip())
            .collect::<Vec<_>>();
        if addresses.is_empty() {
            return Err("DNS 公网校验未返回地址。".to_owned());
        }
        Ok(addresses)
    }

    fn get_url(&self, url: &Url) -> Result<ThreatHttpResponse, String> {
        super::kudu_cloud::request_threat_blacklist_http(url, DOWNLOAD_TIMEOUT_SECONDS)
    }
}

pub(crate) struct BlacklistUpdateStats {
    pub domains: usize,
    pub ips: usize,
    pub cidrs: usize,
    pub blacklist: ThreatBlacklist,
}

pub(crate) fn download_and_update_blacklist(
    initial_url: &str,
    provider: &dyn ThreatMonitorProvider,
    store: &ThreatBlacklistStore,
) -> Result<BlacklistUpdateStats, String> {
    if initial_url.is_empty() || initial_url.len() > 2000 {
        return Err("黑名单 URL 长度无效。".to_owned());
    }
    let mut current = Url::parse(initial_url).map_err(|_| "黑名单 URL 格式无效。".to_owned())?;
    for redirect_count in 0..=MAX_REDIRECTS {
        validate_public_http_url(&current, provider)?;
        let response = provider.get_url(&current)?;
        if (300..400).contains(&response.status) {
            if redirect_count == MAX_REDIRECTS {
                return Err("黑名单下载重定向次数超过上限。".to_owned());
            }
            let location = response
                .location
                .ok_or_else(|| "黑名单下载重定向缺少 Location。".to_owned())?;
            current = current
                .join(&location)
                .map_err(|_| "黑名单下载重定向地址无效。".to_owned())?;
            continue;
        }
        if !(200..300).contains(&response.status) {
            return Err(format!("黑名单下载失败：HTTP {}", response.status));
        }
        let blacklist = parse_threat_blacklist(&response.body)?;
        store.save(&blacklist)?;
        return Ok(BlacklistUpdateStats {
            domains: blacklist.domains.len(),
            ips: blacklist.ips.len(),
            cidrs: blacklist.cidrs.len(),
            blacklist,
        });
    }
    Err("黑名单下载重定向次数超过上限。".to_owned())
}

fn validate_public_http_url(url: &Url, provider: &dyn ThreatMonitorProvider) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("仅允许不含凭据或片段的 HTTP(S) 黑名单 URL。".to_owned());
    }
    let host = url
        .host_str()
        .expect("validated URL host")
        .trim_start_matches('[')
        .trim_end_matches(']');
    let addresses = match host.parse::<IpAddr>() {
        Ok(address) => vec![address],
        Err(_) => provider.resolve_host(host)?,
    };
    if addresses.is_empty() || addresses.iter().any(|address| !is_public_address(*address)) {
        return Err("黑名单 URL 主机解析到非公网地址，已拒绝请求。".to_owned());
    }
    Ok(())
}

fn is_public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            let [a, b, c, d] = address.octets();
            !(address.is_unspecified()
                || address.is_loopback()
                || address.is_private()
                || address.is_link_local()
                || address.is_broadcast()
                || address.is_multicast()
                || a == 0
                || a >= 240
                || (a == 100 && (64..=127).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 192 && b == 0 && c == 2)
                || (a == 192 && b == 88 && c == 99)
                || (a == 198 && (b == 18 || b == 19))
                || (a == 198 && b == 51 && c == 100)
                || (a == 203 && b == 0 && c == 113)
                || (a == 255 && b == 255 && c == 255 && d == 255))
        }
        IpAddr::V6(address) => {
            if let Some(mapped) = address.to_ipv4_mapped() {
                return is_public_address(IpAddr::V4(mapped));
            }
            let segments = address.segments();
            !(segments[0] & 0xe000 != 0x2000
                || address.is_unspecified()
                || address.is_loopback()
                || segments[0] & 0xfe00 == 0xfc00
                || segments[0] & 0xffc0 == 0xfe80
                || address.is_multicast()
                || (segments[0] == 0x2001 && segments[1] == 0x0db8))
        }
    }
}

fn parse_netstat(output: &str, required_state: &str) -> Vec<ActiveTcpConnection> {
    output
        .lines()
        .filter_map(|line| {
            let columns = line.split_whitespace().collect::<Vec<_>>();
            if columns.len() < 4
                || !columns[0].eq_ignore_ascii_case("TCP")
                || !columns[3].eq_ignore_ascii_case(required_state)
            {
                return None;
            }
            let (_local_address, local_port) = split_address_port(columns[1])?;
            let (remote_address, remote_port) = split_address_port(columns[2])?;
            let pid = columns.get(4).and_then(|value| value.parse::<u32>().ok());
            Some(ActiveTcpConnection {
                remote_address,
                remote_port,
                local_port,
                pid,
            })
        })
        .collect()
}

fn split_address_port(value: &str) -> Option<(String, u16)> {
    if let Some(rest) = value.strip_prefix('[') {
        let (address, port) = rest.split_once("]:")?;
        Some((address.to_owned(), port.parse().ok()?))
    } else {
        let (address, port) = value.rsplit_once(':')?;
        Some((address.to_owned(), port.parse().ok()?))
    }
}

fn is_loopback(address: &str) -> bool {
    matches!(address, "127.0.0.1" | "::1" | "0.0.0.0" | "::")
}

fn run_command_timeout(
    program: &str,
    arguments: &[&str],
    timeout: Duration,
) -> Result<Output, String> {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command
        .spawn()
        .map_err(|error| format!("启动 {program} 失败：{error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("读取 {program} 输出失败。"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("读取 {program} 错误输出失败。"))?;
    let stdout_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(16 * 1024 * 1024).read_to_end(&mut bytes);
        result.map(|_| bytes)
    });
    let stderr_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stderr.take(1024 * 1024).read_to_end(&mut bytes);
        result.map(|_| bytes)
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!("{program} 执行超过 {} 秒。", timeout.as_secs()));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!("等待 {program} 结束失败：{error}"));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| format!("收集 {program} 输出线程失败。"))?
        .map_err(|error| format!("读取 {program} 输出失败：{error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| format!("收集 {program} 错误输出线程失败。"))?
        .map_err(|error| format!("读取 {program} 错误输出失败：{error}"))?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        download_and_update_blacklist, is_public_address, parse_netstat, split_address_port,
        ThreatBlacklistStore, ThreatHttpResponse, ThreatMonitorProvider,
        WindowsKuduThreatMonitorProvider,
    };
    use app_core::kudu_threat_monitor::{ActiveTcpConnection, DnsCacheEntry};
    use std::net::IpAddr;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use url::Url;

    struct FakeProvider {
        resolved: Vec<IpAddr>,
        response: Vec<u8>,
    }

    impl app_core::kudu_threat_monitor::ThreatMonitorNetworkProvider for FakeProvider {
        fn established_connections(&self) -> Vec<ActiveTcpConnection> {
            Vec::new()
        }
        fn listening_ports(&self) -> Vec<u16> {
            Vec::new()
        }
        fn dns_cache_entries(&self) -> Vec<DnsCacheEntry> {
            Vec::new()
        }
    }

    impl ThreatMonitorProvider for FakeProvider {
        fn resolve_host(&self, _host: &str) -> Result<Vec<IpAddr>, String> {
            Ok(self.resolved.clone())
        }
        fn get_url(&self, _url: &Url) -> Result<ThreatHttpResponse, String> {
            Ok(ThreatHttpResponse {
                status: 200,
                body: self.response.clone(),
                location: None,
            })
        }
    }

    fn temp_directory() -> PathBuf {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "antidefender-threat-test-{}-{sequence}",
            std::process::id()
        ))
    }

    #[test]
    fn store_round_trips_validated_blacklist_atomically_in_isolated_temp_directory() {
        let directory = temp_directory();
        let store = ThreatBlacklistStore::new(directory.clone());
        let fixture = app_core::kudu_threat_monitor::ThreatBlacklist {
            version: "fixture".to_owned(),
            updated_at: "now".to_owned(),
            domains: vec!["bad.example".to_owned()],
            ips: vec![],
            cidrs: vec![],
        };
        store.save(&fixture).unwrap();
        assert_eq!(store.load().unwrap(), Some(fixture));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn blacklist_download_uses_fake_dns_and_persists_only_valid_json() {
        let directory = temp_directory();
        let provider = FakeProvider {
            resolved: vec!["203.0.113.10".parse().unwrap()],
            response: br#"{"version":"v1","updatedAt":"now","domains":[],"ips":[],"cidrs":[]}"#
                .to_vec(),
        };
        let store = ThreatBlacklistStore::new(directory.clone());
        assert!(download_and_update_blacklist(
            "https://lists.example/blacklist.json",
            &provider,
            &store
        )
        .is_err());
        let public_provider = FakeProvider {
            resolved: vec!["8.8.8.8".parse().unwrap()],
            ..provider
        };
        let stats = download_and_update_blacklist(
            "https://lists.example/blacklist.json",
            &public_provider,
            &store,
        )
        .unwrap();
        assert_eq!(stats.domains, 0);
        assert!(store.load().unwrap().is_some());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn netstat_parser_handles_ipv4_and_bracketed_ipv6_without_system_calls() {
        assert_eq!(
            split_address_port("[2001:db8::2]:443"),
            Some(("2001:db8::2".to_owned(), 443))
        );
        let entries = parse_netstat(
            " TCP 10.0.0.1:50000 203.0.113.4:443 ESTABLISHED 24\n TCP [::1]:55 [2001:db8::5]:443 ESTABLISHED 25\n TCP 0.0.0.0:443 0.0.0.0:0 LISTENING 4",
            "ESTABLISHED",
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].pid, Some(24));
        assert!(is_public_address("8.8.8.8".parse().unwrap()));
        assert!(!is_public_address("192.168.1.1".parse().unwrap()));
    }

    #[test]
    fn concrete_provider_is_constructible_without_running_system_or_network_operations() {
        let _provider = WindowsKuduThreatMonitorProvider;
    }
}
