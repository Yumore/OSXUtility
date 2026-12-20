use base64::Engine as _;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(5);
#[cfg(target_os = "macos")]
const MAX_LEGACY_SESSION: u64 = 16 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Endpoint {
    port: u16,
    secret: String,
}

pub(super) struct Engine {
    endpoint: Endpoint,
    child: Child,
}

#[derive(Clone, Debug)]
pub(super) struct Task {
    pub gid: String,
    pub name: String,
    pub source: Option<String>,
    pub directory: Option<PathBuf>,
    pub status: String,
    pub total: u64,
    pub completed: u64,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub error: Option<String>,
}

pub(super) fn executable() -> Option<PathBuf> {
    crate::platform::find_executable(
        if cfg!(windows) {
            "aria2c.exe"
        } else {
            "aria2c"
        },
        &[
            "/opt/local/bin/aria2c",
            "/opt/homebrew/bin/aria2c",
            "/usr/local/bin/aria2c",
        ],
    )
}

pub(super) fn default_download_directory() -> PathBuf {
    load_download_directory(&data_dir())
        .or_else(legacy_download_directory)
        .unwrap_or_else(|| home_dir().join("Downloads"))
}

pub(super) fn remember_download_directory(directory: &Path) -> Result<(), String> {
    if !directory.is_absolute() {
        return Err("Download folder must be an absolute path.".into());
    }
    let state = data_dir();
    private_directory(&state)?;
    save_download_directory(&state, directory)
}

pub(super) fn open_folder(directory: &Path) -> Result<(), String> {
    if !directory.is_dir() {
        return Err("The download folder is unavailable.".into());
    }
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = Command::new("explorer.exe");
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let mut command = Command::new("xdg-open");
    let child = command
        .arg(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not open the download folder: {error}"))?;
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "macos")]
fn legacy_download_directory() -> Option<PathBuf> {
    let path = PathBuf::from(legacy_default("osxMotrix.downloadDirectory")?);
    path.is_absolute().then_some(path)
}

#[cfg(target_os = "macos")]
fn legacy_default(key: &str) -> Option<String> {
    let output = Command::new("/usr/bin/defaults")
        .args(["read", "com.yumore.OSXUtility", key])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.len() > 4096 {
        return None;
    }
    let value = String::from_utf8(output.stdout).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(target_os = "macos")]
fn ensure_legacy_engine_stopped() -> Result<(), String> {
    let Some(port) = legacy_default("osxMotrix.rpcPort").and_then(|value| value.parse().ok())
    else {
        return Ok(());
    };
    let Some(secret) = legacy_default("osxMotrix.rpcSecret") else {
        return Ok(());
    };
    let endpoint = Endpoint { port, secret };
    if endpoint.call("aria2.getVersion", vec![]).is_ok() {
        return Err("The previous OSXUtility download engine is still running. Quit the old app before starting downloads here.".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn legacy_download_directory() -> Option<PathBuf> {
    None
}

fn load_download_directory(state: &Path) -> Option<PathBuf> {
    let path = state.join("download-directory.json");
    if fs::metadata(&path).ok()?.len() > 4096 {
        return None;
    }
    let value: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let directory = PathBuf::from(value.get("directory")?.as_str()?);
    directory.is_absolute().then_some(directory)
}

fn save_download_directory(state: &Path, directory: &Path) -> Result<(), String> {
    let value = json!({"directory":directory.to_string_lossy()}).to_string();
    if value.len() > 4096 {
        return Err("Download folder path is too long to save.".into());
    }
    private_file(&state.join("download-directory.json"), value.as_bytes())
}

fn home_dir() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library/Application Support/OSXUtility/UnifiedDownloads")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(home_dir)
            .join("OSXUtility/UnifiedDownloads")
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local/share"))
            .join("OSXUtility/UnifiedDownloads")
    }
}

fn private_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn private_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }
    file.write_all(contents).map_err(|e| e.to_string())
}

pub(super) fn start(directory: &Path) -> Result<Engine, String> {
    start_in(directory, &data_dir())
}

fn start_in(directory: &Path, state: &Path) -> Result<Engine, String> {
    if !directory.is_absolute() {
        return Err("Download folder must be an absolute path.".into());
    }
    #[cfg(target_os = "macos")]
    ensure_legacy_engine_stopped()?;
    let program = executable().ok_or("aria2c is not installed.")?;
    fs::create_dir_all(directory).map_err(|e| format!("Download folder: {e}"))?;
    if !directory.is_dir() {
        return Err("Download destination is not a directory.".into());
    }
    private_directory(state)?;
    let session = state.join("aria2.session");
    #[cfg(target_os = "macos")]
    import_legacy_session(state, &session)?;
    if !session.exists() {
        private_file(&session, b"")?;
    }
    let config = state.join("aria2.conf");
    for _ in 0..5 {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        drop(listener);
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        let secret: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        private_file(&config, format!("enable-rpc=true\nrpc-listen-all=false\nrpc-listen-port={port}\nrpc-secret={secret}\n").as_bytes())?;
        let mut child = Command::new(&program)
            .arg(format!("--conf-path={}", config.display()))
            .arg(format!("--input-file={}", session.display()))
            .arg(format!("--save-session={}", session.display()))
            .arg("--save-session-interval=10")
            .arg("--auto-save-interval=10")
            .arg("--continue=true")
            .arg(format!("--dir={}", directory.display()))
            .arg("--split=16")
            .arg("--max-connection-per-server=16")
            .arg("--max-concurrent-downloads=5")
            .arg("--enable-dht=true")
            .arg("--enable-dht6=true")
            .arg("--bt-enable-lpd=true")
            .arg("--console-log-level=warn")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not start aria2c: {e}"))?;
        let endpoint = Endpoint { port, secret };
        for _ in 0..24 {
            if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
            if endpoint.call("aria2.getVersion", vec![]).is_ok() {
                if let Err(error) = save_download_directory(state, directory) {
                    let engine = Engine { endpoint, child };
                    drop(engine);
                    return Err(error);
                }
                return Ok(Engine { endpoint, child });
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    Err("aria2c started but local RPC did not respond.".into())
}

#[cfg(target_os = "macos")]
fn import_legacy_session(state: &Path, session: &Path) -> Result<(), String> {
    let marker = state.join("legacy-osxmotrix-session-imported");
    let current_session_has_data = match fs::symlink_metadata(session) {
        Ok(metadata) if metadata.file_type().is_file() => metadata.len() > 0,
        Ok(_) => return Err("The Rust download session is not a regular file.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            return Err(format!(
                "Could not inspect the Rust download session: {error}"
            ))
        }
    };
    if marker.exists() {
        return Ok(());
    }

    if !current_session_has_data {
        let legacy_session = home_dir()
            .join("Library/Application Support/OSXUtility/OSXMotrix")
            .join("aria2.session");
        match fs::symlink_metadata(&legacy_session) {
            Ok(metadata) => {
                if !metadata.file_type().is_file() {
                    return Err("The previous OSXMotrix session is not a regular file.".into());
                }
                if metadata.len() > MAX_LEGACY_SESSION {
                    return Err(
                        "The previous OSXMotrix session exceeds the 16 MiB import limit.".into(),
                    );
                }
                let mut bytes = Vec::new();
                fs::File::open(&legacy_session)
                    .map_err(|error| {
                        format!("Could not read the previous OSXMotrix session: {error}")
                    })?
                    .take(MAX_LEGACY_SESSION + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|error| {
                        format!("Could not read the previous OSXMotrix session: {error}")
                    })?;
                if bytes.len() as u64 > MAX_LEGACY_SESSION {
                    return Err(
                        "The previous OSXMotrix session exceeds the 16 MiB import limit.".into(),
                    );
                }
                if !bytes.is_empty() {
                    private_file(session, &bytes).map_err(|error| {
                        format!("Could not import the previous OSXMotrix session: {error}")
                    })?;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Could not inspect the previous OSXMotrix session: {error}"
                ));
            }
        }
    }
    private_file(&marker, b"1\n")
        .map_err(|error| format!("Could not record the OSXMotrix session migration: {error}"))
}

impl Engine {
    pub(super) fn endpoint(&self) -> Endpoint {
        self.endpoint.clone()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.endpoint.call("aria2.saveSession", vec![]);
        let _ = self.endpoint.call("aria2.shutdown", vec![]);
        for _ in 0..10 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Endpoint {
    pub(super) fn call(&self, method: &str, params: Vec<Value>) -> Result<Value, String> {
        let mut args = vec![Value::String(format!("token:{}", self.secret))];
        args.extend(params);
        let body =
            json!({"jsonrpc":"2.0","id":"osxutility","method":method,"params":args}).to_string();
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).map_err(|e| e.to_string())?;
        stream
            .set_read_timeout(Some(TIMEOUT))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(TIMEOUT))
            .map_err(|e| e.to_string())?;
        write!(stream, "POST /jsonrpc HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        stream
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_RESPONSE {
            return Err("aria2 response is too large.".into());
        }
        parse_response(&bytes)
    }

    pub(super) fn tasks(&self) -> Result<Vec<Task>, String> {
        let keys = json!([
            "gid",
            "status",
            "totalLength",
            "completedLength",
            "downloadSpeed",
            "uploadSpeed",
            "errorMessage",
            "dir",
            "files",
            "bittorrent"
        ]);
        read_task_pages(|method, offset, count| {
            let args = if method == "aria2.tellActive" {
                vec![keys.clone()]
            } else {
                vec![json!(offset), json!(count), keys.clone()]
            };
            self.call(method, args)
        })
    }

    pub(super) fn add_link(&self, input: &str, directory: &Path) -> Result<String, String> {
        let uri = validate_uri(input)?;
        let result = self.call("aria2.addUri", vec![json!([uri]), json!({"dir":directory.to_string_lossy(),"split":"16","max-connection-per-server":"16"})])?;
        result
            .as_str()
            .map(str::to_owned)
            .ok_or("Invalid aria2 task ID.".into())
    }

    pub(super) fn add_torrent(&self, path: &Path, directory: &Path) -> Result<String, String> {
        if !path.is_file()
            || !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("torrent"))
        {
            return Err("Choose a .torrent file.".into());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
            return Err("Torrent file must be between 1 byte and 8 MiB.".into());
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        let result = self.call(
            "aria2.addTorrent",
            vec![
                json!(encoded),
                json!([]),
                json!({"dir":directory.to_string_lossy()}),
            ],
        )?;
        result
            .as_str()
            .map(str::to_owned)
            .ok_or("Invalid aria2 task ID.".into())
    }

    pub(super) fn task_action(&self, task: &Task, action: Action) -> Result<(), String> {
        let active_remove = matches!(action, Action::Remove)
            && matches!(task.status.as_str(), "active" | "waiting" | "paused");
        let method = match action {
            Action::Pause => "aria2.pause",
            Action::Resume => "aria2.unpause",
            Action::Remove if active_remove => "aria2.forceRemove",
            Action::Remove => "aria2.removeDownloadResult",
        };
        self.call(method, vec![json!(task.gid)])?;
        if active_remove {
            let _ = self.call("aria2.removeDownloadResult", vec![json!(task.gid)]);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Pause,
    Resume,
    Remove,
}

fn parse_response(bytes: &[u8]) -> Result<Value, String> {
    let split = bytes
        .windows(4)
        .position(|part| part == b"\r\n\r\n")
        .ok_or("Invalid aria2 HTTP response.")?;
    let head = std::str::from_utf8(&bytes[..split]).map_err(|e| e.to_string())?;
    if !head.starts_with("HTTP/1.1 200 ") && !head.starts_with("HTTP/1.0 200 ") {
        return Err("aria2 HTTP request failed.".into());
    }
    let body = &bytes[split + 4..];
    let value: Value =
        serde_json::from_slice(body).map_err(|e| format!("Invalid aria2 JSON: {e}"))?;
    if let Some(error) = value.get("error") {
        return Err(error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("aria2 rejected request.")
            .to_owned());
    }
    value
        .get("result")
        .cloned()
        .ok_or("aria2 response has no result.".into())
}

fn parse_task(value: &Value) -> Option<Task> {
    let gid = value.get("gid")?.as_str()?.to_owned();
    let files = value.get("files")?.as_array()?;
    let path = files
        .iter()
        .filter_map(|f| f.get("path").and_then(Value::as_str))
        .find(|p| !p.is_empty());
    let name = path
        .and_then(|p| {
            Path::new(p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .or_else(|| {
            value
                .pointer("/bittorrent/info/name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "Download".into());
    let source = files
        .iter()
        .filter_map(|file| file.get("uris").and_then(Value::as_array))
        .flatten()
        .filter_map(|uri| uri.get("uri").and_then(Value::as_str))
        .find_map(|uri| {
            let url = url::Url::parse(uri).ok()?;
            if url.scheme() == "magnet" {
                Some("BitTorrent magnet".into())
            } else if let Some(host) = url.host_str() {
                Some(format!("{} · {host}", url.scheme().to_uppercase()))
            } else {
                Some(url.scheme().to_uppercase())
            }
        })
        .or_else(|| {
            value
                .pointer("/bittorrent/info/name")
                .and_then(Value::as_str)
                .map(|_| "BitTorrent".into())
        });
    let directory = value
        .get("dir")
        .and_then(Value::as_str)
        .filter(|directory| !directory.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            path.and_then(|path| Path::new(path).parent())
                .map(Path::to_path_buf)
        });
    let number = |key| {
        value
            .get(key)
            .and_then(Value::as_str)
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    Some(Task {
        gid,
        name,
        source,
        directory,
        status: value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned(),
        total: number("totalLength"),
        completed: number("completedLength"),
        download_speed: number("downloadSpeed"),
        upload_speed: number("uploadSpeed"),
        error: value
            .get("errorMessage")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    })
}

fn status_order(status: &str) -> u8 {
    match status {
        "active" => 0,
        "waiting" => 1,
        "paused" => 2,
        "error" => 3,
        "complete" => 4,
        _ => 5,
    }
}

fn read_task_pages(
    mut call: impl FnMut(&str, usize, usize) -> Result<Value, String>,
) -> Result<Vec<Task>, String> {
    const PAGE: usize = 100;
    const LIMIT: usize = 10_000;
    let mut tasks = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for method in ["aria2.tellActive", "aria2.tellWaiting", "aria2.tellStopped"] {
        let mut offset = 0;
        loop {
            let result = call(method, offset, PAGE)?;
            let items = result.as_array().ok_or("Invalid aria2 task list.")?;
            // Bound even a changing queue or a server that ignores offsets.
            if items.len() + offset > LIMIT {
                return Err(format!(
                    "{method} exceeds {LIMIT} entries. Previous snapshot retained."
                ));
            }
            for item in items {
                if let Some(task) = parse_task(item) {
                    if seen.insert(task.gid.clone()) {
                        tasks.push(task);
                    }
                }
            }
            if method == "aria2.tellActive" || items.len() < PAGE {
                break;
            }
            offset += items.len();
        }
    }
    tasks.sort_by_cached_key(|task| (status_order(&task.status), task.name.to_lowercase()));
    Ok(tasks)
}

pub(super) enum Change {
    Link(String),
    Torrent(String),
    Updated(String),
}

#[derive(Default)]
pub(super) struct DownloadTracker {
    pending: std::collections::HashMap<String, u8>,
}

impl DownloadTracker {
    pub(super) fn added(&mut self, gid: String) {
        self.pending.insert(gid, 0);
    }

    pub(super) fn observe(&mut self, current: &[Task]) -> Vec<Result<String, String>> {
        // Tolerate a task moving between queues while paging, then forget vanished GIDs.
        self.pending.retain(|_, missed| {
            *missed += 1;
            *missed <= 3
        });
        let mut events = Vec::new();
        for task in current {
            match task.status.as_str() {
                "active" | "waiting" | "paused" => self.added(task.gid.clone()),
                "complete" if self.pending.remove(&task.gid).is_some() => {
                    events.push(Ok(format!("Download completed: {}", task.name)));
                }
                "error" if self.pending.remove(&task.gid).is_some() => {
                    let detail = task
                        .error
                        .as_ref()
                        .map(|e| format!(": {e}"))
                        .unwrap_or_default();
                    events.push(Err(format!("Download failed: {}{detail}", task.name)));
                }
                "removed" => {
                    self.pending.remove(&task.gid);
                }
                _ => {}
            }
        }
        events
    }
}

fn validate_uri(input: &str) -> Result<String, String> {
    let input = input.trim();
    if input.chars().any(char::is_whitespace) {
        return Err("Enter a URL without spaces.".into());
    }
    let url =
        url::Url::parse(input).map_err(|_| "Enter a valid HTTP, HTTPS, FTP, or magnet link.")?;
    match url.scheme() {
        "http" | "https" | "ftp" if url.host().is_some() => Ok(input.to_owned()),
        "magnet"
            if url
                .query_pairs()
                .any(|(key, value)| key == "xt" && value.starts_with("urn:btih:")) =>
        {
            Ok(input.to_owned())
        }
        _ => Err("Supported links: HTTP, HTTPS, FTP, and BitTorrent magnet.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_links() {
        assert!(validate_uri("https://example.com/a").is_ok());
        assert!(validate_uri("magnet:?xt=urn:btih:abcdef").is_ok());
        assert!(validate_uri("file:///etc/passwd").is_err());
        assert!(validate_uri("http://bad host").is_err());
    }

    #[test]
    fn parses_task() {
        let task = parse_task(&json!({"gid":"abc","status":"active","totalLength":"100","completedLength":"20","downloadSpeed":"10","files":[{"path":"/tmp/file.zip"}]})).unwrap();
        assert_eq!(task.name, "file.zip");
        assert_eq!(task.completed, 20);
    }

    #[test]
    fn parses_rpc_response() {
        let response =
            b"HTTP/1.1 200 OK\r\nContent-Length: 30\r\n\r\n{\"jsonrpc\":\"2.0\",\"result\":42}";
        assert_eq!(parse_response(response).unwrap(), json!(42));
    }

    #[test]
    fn stores_folder_and_reports_only_new_terminal_tasks() {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let state = std::env::temp_dir().join(format!(
            "osxutility-directory-test-{}",
            u64::from_le_bytes(random)
        ));
        private_directory(&state).unwrap();
        let destination = state.join("downloads");
        save_download_directory(&state, &destination).unwrap();
        assert_eq!(load_download_directory(&state), Some(destination));
        let mut task = Task {
            gid: "one".into(),
            name: "file.zip".into(),
            source: None,
            directory: None,
            status: "active".into(),
            total: 100,
            completed: 20,
            download_speed: 10,
            upload_speed: 0,
            error: None,
        };
        let mut tracker = DownloadTracker::default();
        assert!(tracker.observe(&[task.clone()]).is_empty());
        task.status = "complete".into();
        assert_eq!(tracker.observe(&[task.clone()]).len(), 1);
        assert!(tracker.observe(&[task]).is_empty());
        fs::remove_dir_all(state).unwrap();
    }

    #[test]
    fn reads_both_long_queues_and_deduplicates_moving_tasks() {
        let tasks = read_task_pages(|method, offset, count| {
            if method == "aria2.tellActive" {
                return Ok(json!([{"gid":"aria2.tellWaiting0","status":"active","files":[]}]));
            }
            Ok(Value::Array(
                (offset..(offset + count).min(101))
                    .map(|n| json!({"gid":format!("{method}{n}"),"files":[],"status":"waiting"}))
                    .collect(),
            ))
        })
        .unwrap();
        assert_eq!(tasks.len(), 202);
        assert!(tasks.iter().any(|task| task.gid == "aria2.tellStopped100"));
    }

    #[test]
    fn fast_terminal_downloads_notify_once_without_replaying_history() {
        let mut tracker = DownloadTracker::default();
        let tasks = ["complete", "error"]
            .map(|status| parse_task(&json!({"gid":status, "status":status, "files":[]})).unwrap());
        assert!(tracker.observe(&tasks).is_empty());
        tracker.added("complete".into());
        tracker.added("error".into());
        let events = tracker.observe(&tasks);
        assert_eq!(events.len(), 2);
        assert!(events[0].is_ok() && events[1].is_err());
        assert!(tracker.observe(&tasks).is_empty());
    }

    #[test]
    fn local_aria2_rpc_round_trip() {
        if executable().is_none() {
            return;
        }
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!(
            "osxutility-aria2-test-{}",
            u64::from_le_bytes(random)
        ));
        let downloads = root.join("downloads");
        let engine = start_in(&downloads, &root.join("state")).unwrap();
        let endpoint = engine.endpoint();
        assert!(endpoint
            .call("aria2.getVersion", vec![])
            .unwrap()
            .get("version")
            .is_some());
        assert!(endpoint.tasks().unwrap().is_empty());
        let gid = endpoint
            .add_link("http://127.0.0.1:9/test-file", &downloads)
            .unwrap();
        assert!(!gid.is_empty());
        assert!(endpoint.call("aria2.tellStatus", vec![json!(gid)]).is_ok());
        drop(engine);
        fs::remove_dir_all(root).unwrap();
    }
}
