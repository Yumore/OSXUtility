use app_core::cancellation::CancellationToken;
pub use app_core::kudu_privacy_trace_candidate::KuduPrivacyTraceCandidate as PosixPrivacyTraceCandidate;
pub use app_core::kudu_privacy_trace_clean_result::KuduPrivacyTraceCleanResult as PosixPrivacyTraceCleanResult;
pub use app_core::kudu_privacy_trace_kind::KuduPrivacyTraceKind as PosixPrivacyTraceKind;
use app_core::kudu_privacy_trace_provider::KuduPrivacyTraceProvider;
pub use app_core::kudu_privacy_trace_scan::KuduPrivacyTraceScan as PosixPrivacyTraceScan;
use app_core::kudu_privacy_trace_summary::KuduPrivacyTraceSummary;
use app_core::operation_id::OperationId;
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_TRACE_ITEMS: usize = 4_096;
const MAX_NAME_BYTES: usize = 255;
#[cfg(target_os = "macos")]
const MAX_QUARANTINE_DATABASE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileIdentity {
    device: u64,
    inode: u64,
    size: u64,
    modified_seconds: i64,
    modified_nanoseconds: i64,
    changed_seconds: i64,
    changed_nanoseconds: i64,
    links: u64,
}

impl FileIdentity {
    fn from_metadata(metadata: &Metadata) -> Option<Self> {
        if !metadata.is_file() || metadata.nlink() != 1 {
            return None;
        }
        Some(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            modified_seconds: metadata.mtime(),
            modified_nanoseconds: metadata.mtime_nsec(),
            changed_seconds: metadata.ctime(),
            changed_nanoseconds: metadata.ctime_nsec(),
            links: metadata.nlink(),
        })
    }

    fn matches(self, metadata: &Metadata) -> bool {
        Self::from_metadata(metadata) == Some(self)
    }
}

#[derive(Clone)]
struct CachedTrace {
    kind: PosixPrivacyTraceKind,
    action: TraceAction,
    directory: Arc<File>,
    name: OsString,
    identity: FileIdentity,
}

#[derive(Clone, Copy)]
enum TraceAction {
    Truncate,
    Delete,
}

struct ScanSession {
    id: String,
    traces: HashMap<String, CachedTrace>,
}

/// User-approved shell-history and desktop recent-list cleanup for Linux and macOS.
///
/// Candidate paths remain inside this provider's private, in-memory session. The public scan
/// result contains only a stable category, opaque candidate id, and size, so paths never enter
/// a receipt, activity log, or UI label.
#[derive(Default)]
pub struct PosixKuduPrivacyTraces {
    session: Mutex<Option<ScanSession>>,
}

impl PosixKuduPrivacyTraces {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn supported() -> bool {
        cfg!(any(target_os = "macos", target_os = "linux"))
    }

    pub fn scan(&self, cancellation: &CancellationToken) -> Result<PosixPrivacyTraceScan, String> {
        if !Self::supported() {
            return Err("Privacy trace cleanup is unavailable on this platform.".to_owned());
        }
        *self
            .session
            .lock()
            .map_err(|_| "Privacy trace scan state is unavailable.".to_owned())? = None;
        if cancellation.is_cancelled() {
            return Err("Privacy trace scan was cancelled.".to_owned());
        }

        let mut traces = Vec::new();
        #[cfg(target_os = "linux")]
        let read_only_summaries = {
            scan_linux_traces(cancellation, &mut traces)?;
            Vec::new()
        };
        #[cfg(target_os = "macos")]
        let read_only_summaries = scan_macos_traces(cancellation, &mut traces)?
            .into_iter()
            .collect();
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let read_only_summaries = Vec::new();

        let mut seen = HashSet::new();
        traces.retain(|trace| seen.insert((trace.identity.device, trace.identity.inode)));

        if cancellation.is_cancelled() {
            return Err("Privacy trace scan was cancelled.".to_owned());
        }

        let scan_id = OperationId::new().to_string();
        let mut cached = HashMap::with_capacity(traces.len());
        let candidates = traces
            .into_iter()
            .enumerate()
            .map(|(index, trace)| {
                let id = format!("{scan_id}-{index}");
                let candidate = PosixPrivacyTraceCandidate {
                    id: id.clone(),
                    kind: trace.kind,
                    size_bytes: trace.identity.size,
                    entry_count: None,
                };
                cached.insert(id, trace);
                candidate
            })
            .collect();

        *self
            .session
            .lock()
            .map_err(|_| "Privacy trace scan state is unavailable.".to_owned())? =
            Some(ScanSession {
                id: scan_id.clone(),
                traces: cached,
            });

        Ok(PosixPrivacyTraceScan {
            scan_id,
            candidates,
            read_only_summaries,
        })
    }

    pub fn clean_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        explicitly_confirmed: bool,
        cancellation: &CancellationToken,
    ) -> Result<PosixPrivacyTraceCleanResult, String> {
        if !Self::supported() {
            return Err("Privacy trace cleanup is unavailable on this platform.".to_owned());
        }
        if !explicitly_confirmed
            || scan_id.is_empty()
            || ids.is_empty()
            || ids.len() > MAX_TRACE_ITEMS
        {
            return Err("Review and explicitly confirm selected privacy traces first.".to_owned());
        }
        let session = self
            .session
            .lock()
            .map_err(|_| "Privacy trace scan state is unavailable.".to_owned())?;
        let session = session
            .as_ref()
            .filter(|session| session.id == scan_id)
            .ok_or_else(|| "Privacy trace scan expired. Scan again before cleaning.".to_owned())?;
        let unique_ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
        if unique_ids.len() != ids.len() || ids.iter().any(|id| !session.traces.contains_key(id)) {
            return Err(
                "Privacy trace selection is invalid. Scan again before cleaning.".to_owned(),
            );
        }

        let mut result = PosixPrivacyTraceCleanResult::default();
        for id in ids {
            if cancellation.is_cancelled() {
                result.cancelled = true;
                result.skipped_count = result.skipped_count.saturating_add(1);
                continue;
            }
            let Some(trace) = session.traces.get(id) else {
                result.skipped_count = result.skipped_count.saturating_add(1);
                continue;
            };
            match remove_verified_trace(trace) {
                Ok(()) => {
                    result.removed_count = result.removed_count.saturating_add(1);
                    result.removed_ids.push(id.clone());
                }
                Err(_) => result.skipped_count = result.skipped_count.saturating_add(1),
            }
        }
        Ok(result)
    }
}

impl KuduPrivacyTraceProvider for PosixKuduPrivacyTraces {
    fn is_supported(&self) -> bool {
        Self::supported()
    }

    fn can_clean(&self) -> bool {
        Self::supported()
    }

    fn scan(&self, cancellation: &CancellationToken) -> Result<PosixPrivacyTraceScan, String> {
        PosixKuduPrivacyTraces::scan(self, cancellation)
    }

    fn clean_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        explicitly_confirmed: bool,
        cancellation: &CancellationToken,
    ) -> Result<PosixPrivacyTraceCleanResult, String> {
        PosixKuduPrivacyTraces::clean_selected(
            self,
            scan_id,
            ids,
            explicitly_confirmed,
            cancellation,
        )
    }
}

#[cfg(target_os = "linux")]
fn scan_linux_traces(
    cancellation: &CancellationToken,
    traces: &mut Vec<CachedTrace>,
) -> Result<(), String> {
    let home_path = home_path()?;
    let home = open_absolute_directory(&home_path)
        .map_err(|_| "The home directory is unavailable.".to_owned())?;
    let data_root = match std::env::var_os("XDG_DATA_HOME") {
        Some(configured) if Path::new(&configured).is_absolute() => {
            open_absolute_directory(Path::new(&configured))
        }
        _ => open_child_directories(&home, &[".local", "share"]),
    };
    scan_top_level_shell_history(&home, traces);
    scan_custom_histfile(&home, &home_path, traces);
    let data_root = data_root.ok();
    scan_shell_history_directories(&home, data_root.as_ref(), cancellation, traces)?;
    let Some(data_root) = data_root else {
        return Ok(());
    };

    add_direct_file(
        Arc::clone(&data_root),
        OsStr::new("recently-used.xbel"),
        PosixPrivacyTraceKind::GtkRecentFiles,
        TraceAction::Delete,
        traces,
    );
    if cancellation.is_cancelled() {
        return Err("Privacy trace scan was cancelled.".to_owned());
    }
    let Ok(kde_root) = open_child_directories(&data_root, &["RecentDocuments"]) else {
        return Ok(());
    };
    list_directory_names(&kde_root)
        .into_iter()
        .filter(|name| name.to_string_lossy().ends_with(".desktop"))
        .take(MAX_TRACE_ITEMS)
        .for_each(|name| {
            if !cancellation.is_cancelled() {
                add_direct_file(
                    Arc::clone(&kde_root),
                    &name,
                    PosixPrivacyTraceKind::KdeRecentDocuments,
                    TraceAction::Delete,
                    traces,
                );
            }
        });
    if cancellation.is_cancelled() {
        return Err("Privacy trace scan was cancelled.".to_owned());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn scan_macos_traces(
    cancellation: &CancellationToken,
    traces: &mut Vec<CachedTrace>,
) -> Result<Option<KuduPrivacyTraceSummary>, String> {
    let home_path = home_path()?;
    let home = open_absolute_directory(&home_path)
        .map_err(|_| "The home directory is unavailable.".to_owned())?;
    let data_root = match std::env::var_os("XDG_DATA_HOME") {
        Some(configured) if Path::new(&configured).is_absolute() => {
            open_absolute_directory(Path::new(&configured))
        }
        _ => open_child_directories(&home, &[".local", "share"]),
    };
    scan_top_level_shell_history(&home, traces);
    scan_custom_histfile(&home, &home_path, traces);
    let data_root = data_root.ok();
    scan_shell_history_directories(&home, data_root.as_ref(), cancellation, traces)?;

    let quarantine_summary = scan_macos_quarantine_history(&home, cancellation);
    if cancellation.is_cancelled() {
        return Err("Privacy trace scan was cancelled.".to_owned());
    }

    let Ok(shared_lists) = open_child_directories(
        &home,
        &["Library", "Application Support", "com.apple.sharedfilelist"],
    ) else {
        return Ok(quarantine_summary);
    };
    for name in list_directory_names(&shared_lists) {
        if cancellation.is_cancelled() {
            return Err("Privacy trace scan was cancelled.".to_owned());
        }
        if is_mac_recent_list_name(&name) {
            add_direct_file(
                Arc::clone(&shared_lists),
                &name,
                PosixPrivacyTraceKind::MacRecentItems,
                TraceAction::Delete,
                traces,
            );
        }
    }
    let Ok(app_lists) = open_child_directories(
        &shared_lists,
        &["com.apple.LSSharedFileList.ApplicationRecentDocuments"],
    ) else {
        return Ok(quarantine_summary);
    };
    for name in list_directory_names(&app_lists) {
        if cancellation.is_cancelled() {
            return Err("Privacy trace scan was cancelled.".to_owned());
        }
        if has_sfl_extension(&name) {
            add_direct_file(
                Arc::clone(&app_lists),
                &name,
                PosixPrivacyTraceKind::MacAppRecentDocuments,
                TraceAction::Delete,
                traces,
            );
        }
    }
    Ok(quarantine_summary)
}

/// Read only the aggregate number of quarantine events from the existing LaunchServices DB.
/// The database path is rooted at a retained Preferences directory descriptor, opened read-only
/// with SQLite's no-follow flag, and checked against the original file identity after the query.
#[cfg(target_os = "macos")]
fn scan_macos_quarantine_history(
    home: &Arc<File>,
    cancellation: &CancellationToken,
) -> Option<KuduPrivacyTraceSummary> {
    use rusqlite::{Connection, OpenFlags};
    use std::time::{Duration, Instant};

    if cancellation.is_cancelled() {
        return None;
    }
    let preferences = open_child_directories(home, &["Library", "Preferences"]).ok()?;
    let name = OsStr::new("com.apple.LaunchServices.QuarantineEventsV2");
    let name_c = CString::new(name.as_bytes()).ok()?;
    let fd = unsafe {
        libc::openat(
            preferences.as_raw_fd(),
            name_c.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return None;
    }
    let database_file = unsafe { File::from_raw_fd(fd) };
    let identity = FileIdentity::from_metadata(&database_file.metadata().ok()?)?;
    if identity.size == 0 || identity.size > MAX_QUARANTINE_DATABASE_BYTES {
        return None;
    }
    if !quarantine_sidecars_absent(&preferences, name.as_bytes()) {
        return None;
    }
    let directory_stamp = directory_change_stamp(&preferences).ok()?;
    if cancellation.is_cancelled() {
        return None;
    }

    // The parent path resolves through a live directory descriptor, so a replaced HOME or
    // Library/Preferences path cannot redirect SQLite outside the directory opened above.
    // Immutable mode prevents SQLite from creating locks or sidecars; existing sidecars make
    // the snapshot ambiguous, so they are rejected both before and after the count query.
    let database_uri = format!(
        "file:/dev/fd/{}/{}?mode=ro&immutable=1",
        preferences.as_raw_fd(),
        name.to_string_lossy()
    );
    let connection = Connection::open_with_flags(
        &database_uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .ok()?;
    connection.busy_timeout(Duration::from_secs(2)).ok()?;
    let query_deadline = Instant::now() + Duration::from_secs(2);
    let query_cancellation = cancellation.clone();
    connection
        .progress_handler(
            1_000,
            Some(move || query_cancellation.is_cancelled() || Instant::now() >= query_deadline),
        )
        .ok()?;
    let count: i64 = connection
        .query_row("SELECT COUNT(*) FROM LSQuarantineEvent", [], |row| {
            row.get(0)
        })
        .ok()?;
    if cancellation.is_cancelled() || count <= 0 {
        return None;
    }
    let current_identity = metadata_at(preferences.as_raw_fd(), &name_c).ok()?;
    let opened_identity = database_file.metadata().ok()?;
    if !identity.matches(&current_identity)
        || !identity.matches(&opened_identity)
        || !quarantine_sidecars_absent(&preferences, name.as_bytes())
        || directory_change_stamp(&preferences).ok()? != directory_stamp
    {
        return None;
    }
    Some(KuduPrivacyTraceSummary {
        kind: PosixPrivacyTraceKind::MacQuarantineEventHistory,
        entry_count: usize::try_from(count).ok()?,
    })
}

#[cfg(target_os = "macos")]
fn quarantine_sidecars_absent(directory: &File, database_name: &[u8]) -> bool {
    for suffix in [b"-wal".as_slice(), b"-shm", b"-journal"] {
        let mut sidecar_name = database_name.to_vec();
        sidecar_name.extend_from_slice(suffix);
        let Ok(sidecar_name) = CString::new(sidecar_name) else {
            return false;
        };
        let fd = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                sidecar_name.as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            )
        };
        if fd >= 0 {
            unsafe { libc::close(fd) };
            return false;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::NotFound {
            return false;
        }
    }
    true
}

#[cfg(target_os = "macos")]
fn directory_change_stamp(directory: &File) -> io::Result<(u64, u64, i64, i64, i64, i64)> {
    let metadata = directory.metadata()?;
    Ok((
        metadata.dev(),
        metadata.ino(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.ctime(),
        metadata.ctime_nsec(),
    ))
}

fn scan_top_level_shell_history(home: &Arc<File>, traces: &mut Vec<CachedTrace>) {
    add_direct_file(
        Arc::clone(home),
        OsStr::new(".bash_history"),
        PosixPrivacyTraceKind::ShellHistory,
        TraceAction::Truncate,
        traces,
    );
    for name in [
        ".zsh_history",
        ".python_history",
        ".node_repl_history",
        ".lesshst",
        ".sqlite_history",
        ".mysql_history",
        ".psql_history",
        ".rediscli_history",
        ".irb_history",
    ] {
        add_direct_file(
            Arc::clone(home),
            OsStr::new(name),
            PosixPrivacyTraceKind::ShellHistory,
            TraceAction::Truncate,
            traces,
        );
    }
}

fn scan_shell_history_directories(
    home: &Arc<File>,
    data_root: Option<&Arc<File>>,
    cancellation: &CancellationToken,
    traces: &mut Vec<CachedTrace>,
) -> Result<(), String> {
    if let Some(data_root) = data_root {
        if let Ok(fish_root) = open_child_directories(data_root, &["fish"]) {
            add_direct_file(
                Arc::clone(&fish_root),
                OsStr::new("fish_history"),
                PosixPrivacyTraceKind::ShellHistory,
                TraceAction::Truncate,
                traces,
            );
        }
        scan_matching_history_directory(
            data_root,
            &["powershell", "PSReadLine"],
            "_history.txt",
            cancellation,
            traces,
        )?;
    }
    scan_matching_history_directory(home, &[".zsh_sessions"], ".history", cancellation, traces)?;
    #[cfg(target_os = "macos")]
    scan_matching_history_directory(
        home,
        &["Library", "Application Support", "powershell", "PSReadLine"],
        "_history.txt",
        cancellation,
        traces,
    )?;
    Ok(())
}

fn scan_matching_history_directory(
    root: &File,
    components: &[&str],
    suffix: &str,
    cancellation: &CancellationToken,
    traces: &mut Vec<CachedTrace>,
) -> Result<(), String> {
    if cancellation.is_cancelled() {
        return Err("Privacy trace scan was cancelled.".to_owned());
    }
    let Ok(directory) = open_child_directories(root, components) else {
        return Ok(());
    };
    for name in list_directory_names(&directory) {
        if cancellation.is_cancelled() {
            return Err("Privacy trace scan was cancelled.".to_owned());
        }
        let name = name.to_string_lossy();
        let matches_suffix = if suffix.eq_ignore_ascii_case("_history.txt") {
            name.to_ascii_lowercase().ends_with("_history.txt")
        } else {
            name.ends_with(suffix)
        };
        if matches_suffix {
            add_direct_file(
                Arc::clone(&directory),
                OsStr::new(name.as_ref()),
                PosixPrivacyTraceKind::ShellHistory,
                TraceAction::Truncate,
                traces,
            );
        }
    }
    Ok(())
}

fn home_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|home| Path::new(home).is_absolute())
        .ok_or_else(|| "The home directory is unavailable.".to_owned())?;
    Ok(PathBuf::from(home))
}

/// Add a custom shell history file only when its lexical path is strictly below the home
/// directory. Every parent component is opened relative to the retained home directory with
/// `O_NOFOLLOW`; the final file is then inspected by `add_direct_file` with the same no-follow,
/// regular-file, single-link checks used for built-in history locations.
fn scan_custom_histfile(home: &Arc<File>, home_path: &Path, traces: &mut Vec<CachedTrace>) {
    let Some(histfile) = std::env::var_os("HISTFILE").map(PathBuf::from) else {
        return;
    };
    if !histfile.is_absolute() {
        return;
    }
    let Ok(relative) = histfile.strip_prefix(home_path) else {
        return;
    };

    let mut components = Vec::new();
    for component in relative.components() {
        match component {
            std::path::Component::Normal(name) => components.push(name.to_os_string()),
            // Reject the home directory itself, parent traversal, and any unexpected root or
            // platform prefix. The provider intentionally uses a stricter lexical rule than
            // upstream's canonical-parent check, then also refuses symlinked parents below.
            _ => return,
        }
    }
    let Some(name) = components.pop() else {
        return;
    };
    let Ok(directory) = open_child_directories_os(home, &components) else {
        return;
    };
    add_direct_file(
        directory,
        &name,
        PosixPrivacyTraceKind::ShellHistory,
        TraceAction::Truncate,
        traces,
    );
}

fn open_child_directories_os(root: &File, components: &[OsString]) -> io::Result<Arc<File>> {
    let mut current = root.try_clone()?;
    for component in components {
        current = open_directory_at(current.as_raw_fd(), component)?;
    }
    Ok(Arc::new(current))
}

fn open_absolute_directory(path: &Path) -> io::Result<Arc<File>> {
    if !path.is_absolute() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let root = open_directory_at(libc::AT_FDCWD, OsStr::new("/"))?;
    let mut current = Arc::new(root);
    for component in path.components() {
        match component {
            std::path::Component::RootDir | std::path::Component::CurDir => continue,
            std::path::Component::Normal(name) => {
                current = Arc::new(open_directory_at(current.as_raw_fd(), name)?);
            }
            std::path::Component::ParentDir | std::path::Component::Prefix(_) => {
                return Err(io::Error::from(io::ErrorKind::InvalidInput));
            }
        }
    }
    Ok(current)
}

fn open_child_directories(root: &File, components: &[&str]) -> io::Result<Arc<File>> {
    let mut current = root.try_clone()?;
    for component in components {
        current = open_directory_at(current.as_raw_fd(), OsStr::new(component))?;
    }
    Ok(Arc::new(current))
}

fn open_directory_at(parent_fd: libc::c_int, name: &OsStr) -> io::Result<File> {
    let name =
        CString::new(name.as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let fd = unsafe {
        libc::openat(
            parent_fd,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_DIRECTORY | libc::O_NOFOLLOW,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

fn list_directory_names(directory: &File) -> Vec<OsString> {
    let duplicate = unsafe { libc::dup(directory.as_raw_fd()) };
    if duplicate < 0 {
        return Vec::new();
    }
    let stream = unsafe { libc::fdopendir(duplicate) };
    if stream.is_null() {
        unsafe { libc::close(duplicate) };
        return Vec::new();
    }
    let mut names = Vec::new();
    loop {
        let entry = unsafe { libc::readdir(stream) };
        if entry.is_null() {
            break;
        }
        let bytes = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
        if bytes == b"." || bytes == b".." || bytes.len() > MAX_NAME_BYTES {
            continue;
        }
        names.push(OsString::from_vec(bytes.to_vec()));
        if names.len() >= MAX_TRACE_ITEMS.saturating_mul(4) {
            break;
        }
    }
    unsafe { libc::closedir(stream) };
    names
}

fn add_direct_file(
    directory: Arc<File>,
    name: &OsStr,
    kind: PosixPrivacyTraceKind,
    action: TraceAction,
    traces: &mut Vec<CachedTrace>,
) {
    if traces.len() >= MAX_TRACE_ITEMS || name.as_bytes().contains(&b'/') {
        return;
    }
    let Ok(name_c) = CString::new(name.as_bytes()) else {
        return;
    };
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name_c.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return;
    }
    let file = unsafe { File::from_raw_fd(fd) };
    let Ok(metadata) = file.metadata() else {
        return;
    };
    let Some(identity) = FileIdentity::from_metadata(&metadata) else {
        return;
    };
    if kind == PosixPrivacyTraceKind::GtkRecentFiles && identity.size == 0 {
        return;
    }
    drop(file);
    traces.push(CachedTrace {
        kind,
        action,
        directory,
        name: name.to_os_string(),
        identity,
    });
}

fn is_mac_recent_list_name(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    let Some(suffix) = name.strip_prefix("com.apple.LSSharedFileList.Recent") else {
        return false;
    };
    matches!(
        suffix,
        "Documents.sfl2"
            | "Documents.sfl3"
            | "Applications.sfl2"
            | "Applications.sfl3"
            | "Servers.sfl2"
            | "Servers.sfl3"
            | "Hosts.sfl2"
            | "Hosts.sfl3"
    )
}

fn has_sfl_extension(name: &OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| name.ends_with(".sfl2") || name.ends_with(".sfl3"))
}

fn remove_verified_trace(trace: &CachedTrace) -> io::Result<()> {
    let name = CString::new(trace.name.as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let flags = match trace.action {
        TraceAction::Truncate => libc::O_WRONLY,
        TraceAction::Delete => libc::O_RDONLY,
    };
    let fd = unsafe {
        libc::openat(
            trace.directory.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    if !trace.identity.matches(&file.metadata()?) {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let result = match trace.action {
        TraceAction::Truncate => unsafe { libc::ftruncate(file.as_raw_fd(), 0) },
        TraceAction::Delete => {
            // Recheck the entry without following links. unlinkat acts only on this basename in
            // the directory descriptor retained from scan time.
            let current = metadata_at(trace.directory.as_raw_fd(), &name)?;
            if !trace.identity.matches(&current) {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            unsafe { libc::unlinkat(trace.directory.as_raw_fd(), name.as_ptr(), 0) }
        }
    };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn metadata_at(directory_fd: libc::c_int, name: &CStr) -> io::Result<Metadata> {
    let fd = unsafe {
        libc::openat(
            directory_fd,
            name.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    unsafe { File::from_raw_fd(fd) }.metadata()
}
