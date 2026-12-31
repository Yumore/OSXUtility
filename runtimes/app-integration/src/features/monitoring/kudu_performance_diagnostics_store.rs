use app_core::kudu_performance_diagnostics::{
    valid_diagnostic_id, DiagnosticSession, DiagnosticSessionState, DiagnosticSummary,
};
use app_core::kudu_schedule::parse_rfc3339_epoch_millis;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DIAGNOSTIC_RECORD_MAX_BYTES: usize = 2 * 1024 * 1024;
pub const DIAGNOSTIC_RECORD_CREATE_LIMIT: usize = 30;
pub const DIAGNOSTIC_RECORD_LIST_LIMIT: usize = 100;
const RECORD_SUFFIX: &str = ".record";
const PRIVATE_UPLOAD_DIGEST_KEY: &str = "digest";
const PRIVATE_UPLOAD_ACCOUNT_KEY: &str = "account";
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Supplies platform-backed encryption for the UTF-8 JSON record envelope.
pub trait DiagnosticSessionCipher: Send + Sync {
    fn seal(&self, plaintext_json: &str) -> Result<Vec<u8>, String>;
    fn open(&self, ciphertext: &[u8]) -> Result<String, String>;
}

/// Upload references remain crate-private and are never returned in a DiagnosticSession.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct DiagnosticPrivateUploadReference {
    digest: String,
    account: String,
}

impl DiagnosticPrivateUploadReference {
    pub(crate) fn new(digest: String, account: String) -> Result<Self, String> {
        if !is_lower_hex_digest(&digest) || !is_lower_hex_digest(&account) {
            return Err("Invalid diagnostics upload reference.".to_owned());
        }
        Ok(Self { digest, account })
    }

    pub(crate) fn digest(&self) -> &str {
        &self.digest
    }
}

pub struct DiagnosticSessionStore {
    directory: PathBuf,
    cipher: Arc<dyn DiagnosticSessionCipher>,
    gate: Mutex<()>,
    active_recordings: Arc<Mutex<HashSet<String>>>,
}

/// Non-cloneable capability held by the worker that owns one active recording.
pub struct DiagnosticRecordingLease {
    record_id: String,
    active_recordings: Arc<Mutex<HashSet<String>>>,
    finished: bool,
}

impl Drop for DiagnosticRecordingLease {
    fn drop(&mut self) {
        if !self.finished {
            if let Ok(mut active_recordings) = self.active_recordings.lock() {
                active_recordings.remove(&self.record_id);
            }
        }
    }
}

impl DiagnosticSessionStore {
    pub fn new(directory: impl Into<PathBuf>, cipher: Arc<dyn DiagnosticSessionCipher>) -> Self {
        Self {
            directory: directory.into(),
            cipher,
            gate: Mutex::new(()),
            active_recordings: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    pub fn get(&self, id: &str) -> Result<DiagnosticSession, String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        self.read_record(id).map(|(session, _)| session)
    }

    pub(crate) fn get_with_private_upload_reference(
        &self,
        id: &str,
    ) -> Result<(DiagnosticSession, Option<DiagnosticPrivateUploadReference>), String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        self.read_record(id)
    }

    pub fn list(&self) -> Result<Vec<DiagnosticSummary>, String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        self.list_unlocked()
    }

    /// Create a recording and return the non-cloneable capability required to update or finish it.
    pub fn begin_recording(
        &self,
        session: &DiagnosticSession,
    ) -> Result<DiagnosticRecordingLease, String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        if session.state != DiagnosticSessionState::Recording {
            return Err("New diagnostics sessions must start in recording state.".to_owned());
        }
        if session.cloud.is_some() || session.upload.is_some() {
            return Err("New diagnostic recordings cannot contain Cloud state.".to_owned());
        }
        let id = &session.recording.record_id;
        let mut active_recordings = self
            .active_recordings
            .lock()
            .map_err(|_| "Active diagnostics recording state is unavailable.".to_owned())?;
        if active_recordings.contains(id) {
            return Err("This diagnostic recording already has an active worker.".to_owned());
        }
        self.save_unlocked(session, None, true)?;
        active_recordings.insert(id.clone());
        Ok(DiagnosticRecordingLease {
            record_id: id.clone(),
            active_recordings: Arc::clone(&self.active_recordings),
            finished: false,
        })
    }

    /// Update local session details without changing recording or Cloud-owned state.
    pub fn save(&self, session: &DiagnosticSession) -> Result<(), String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        let id = &session.recording.record_id;
        let (previous, private_upload) = self.read_record(id)?;
        if previous.state == DiagnosticSessionState::Recording
            || previous.recording != session.recording
            || previous.state != session.state
        {
            return Err(
                "Active or immutable diagnostic samples cannot be changed through the local store API."
                    .to_owned(),
            );
        }
        if previous.cloud != session.cloud {
            return Err(
                "Cloud report state must be changed through the diagnostics service.".to_owned(),
            );
        }
        if previous.upload != session.upload {
            return Err(
                "Upload consent must be changed through the diagnostics service.".to_owned(),
            );
        }
        self.save_unlocked(session, private_upload, false)
    }

    /// Persist another sample while holding the active worker's non-cloneable lease.
    pub fn save_recording_progress(
        &self,
        lease: &DiagnosticRecordingLease,
        session: &DiagnosticSession,
    ) -> Result<(), String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        let active_recordings = self
            .active_recordings
            .lock()
            .map_err(|_| "Active diagnostics recording state is unavailable.".to_owned())?;
        if lease.finished
            || lease.record_id != session.recording.record_id
            || !active_recordings.contains(&lease.record_id)
            || session.state != DiagnosticSessionState::Recording
        {
            return Err("The active diagnostics recording lease is invalid.".to_owned());
        }
        let (previous, private_upload) = self.read_record(&lease.record_id)?;
        if previous.state != DiagnosticSessionState::Recording
            || !recording_extends(&previous, session)
            || previous.cloud != session.cloud
            || previous.upload != session.upload
        {
            return Err("Diagnostic samples must extend the active recording.".to_owned());
        }
        self.save_unlocked(session, private_upload, false)
    }

    /// Finish a worker-owned recording after its final sample has been persisted.
    pub fn finish_recording(
        &self,
        lease: &mut DiagnosticRecordingLease,
        session: &DiagnosticSession,
    ) -> Result<(), String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        if lease.finished
            || lease.record_id != session.recording.record_id
            || session.state != DiagnosticSessionState::Saved
        {
            return Err("A finished diagnostic session must be in saved state.".to_owned());
        }
        let mut active_recordings = self
            .active_recordings
            .lock()
            .map_err(|_| "Active diagnostics recording state is unavailable.".to_owned())?;
        if !active_recordings.contains(&lease.record_id) {
            return Err("The active diagnostics recording lease is invalid.".to_owned());
        }
        let (previous, private_upload) = self.read_record(&lease.record_id)?;
        if previous.state != DiagnosticSessionState::Recording
            || !recording_extends(&previous, session)
            || previous.cloud != session.cloud
            || previous.upload != session.upload
        {
            return Err("The active diagnostic session cannot be finalized.".to_owned());
        }
        self.save_unlocked(session, private_upload, false)?;
        active_recordings.remove(&lease.record_id);
        lease.finished = true;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        let path = self.record_path(id)?;
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| io_error("inspect diagnostic record", error))?;
        if !is_regular_non_reparse(&metadata) {
            return Err("Refusing to remove a symlink or reparse diagnostic record.".to_owned());
        }
        let (session, _) = self.read_record(id)?;
        let active_recordings = self
            .active_recordings
            .lock()
            .map_err(|_| "Active diagnostics recording state is unavailable.".to_owned())?;
        if session.state == DiagnosticSessionState::Recording || active_recordings.contains(id) {
            return Err("Stop the active diagnostic recording before deleting it.".to_owned());
        }
        if session.pinned {
            return Err("Unpin this diagnostic recording before deleting it.".to_owned());
        }
        if let Some(cloud) = session.cloud.as_ref() {
            let expires_at = parse_rfc3339_epoch_millis(&cloud.expires_at)
                .ok_or_else(|| "Cloud expiry time is invalid.".to_owned())?;
            if expires_at > now_millis() {
                return Err(
                    "Delete the Cloud copy of this recording before removing it locally."
                        .to_owned(),
                );
            }
        } else if session.upload.is_some() {
            return Err("Cloud upload state is unavailable; local removal is blocked.".to_owned());
        }
        fs::remove_file(path).map_err(|error| io_error("remove diagnostic record", error))
    }

    /// Mark recordings interrupted by a previous process exit before exposing the store.
    pub fn recover_interrupted(&self) -> Result<usize, String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        let active_recordings = self
            .active_recordings
            .lock()
            .map_err(|_| "Active diagnostics recording state is unavailable.".to_owned())?;
        let paths = self.record_paths()?;
        let mut recovered = 0;
        for path in paths {
            let Some(id) = record_id_from_path(&path) else {
                continue;
            };
            let Ok((mut session, private_upload)) = self.read_record(id) else {
                continue;
            };
            if session.state != DiagnosticSessionState::Recording || active_recordings.contains(id)
            {
                continue;
            }
            session.state = DiagnosticSessionState::Interrupted;
            self.save_unlocked(&session, private_upload, false)?;
            recovered += 1;
        }
        Ok(recovered)
    }

    pub(crate) fn save_with_private_upload_reference(
        &self,
        session: &DiagnosticSession,
        private_upload: Option<DiagnosticPrivateUploadReference>,
        create: bool,
    ) -> Result<(), String> {
        let _guard = self.lock()?;
        self.ensure_directory()?;
        self.save_unlocked(session, private_upload, create)
    }

    fn save_unlocked(
        &self,
        session: &DiagnosticSession,
        private_upload: Option<DiagnosticPrivateUploadReference>,
        create: bool,
    ) -> Result<(), String> {
        session.validate()?;
        validate_private_upload(session, private_upload.as_ref())?;
        let id = &session.recording.record_id;
        let target = self.record_path(id)?;
        if create {
            let paths = self.record_paths()?;
            if paths.len() >= DIAGNOSTIC_RECORD_CREATE_LIMIT {
                return Err("30 diagnostic recordings are already saved; remove one before creating another.".to_owned());
            }
            match fs::symlink_metadata(&target) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Ok(_) => return Err("Diagnostic recording already exists.".to_owned()),
                Err(error) => return Err(io_error("inspect diagnostic record", error)),
            }
        } else {
            let metadata = fs::symlink_metadata(&target)
                .map_err(|error| io_error("inspect existing diagnostic record", error))?;
            if !is_regular_non_reparse(&metadata) {
                return Err(
                    "Refusing to replace a symlink or reparse diagnostic record.".to_owned(),
                );
            }
        }

        let json = encode_record(session, private_upload.as_ref())?;
        if json.len() > DIAGNOSTIC_RECORD_MAX_BYTES {
            return Err("Diagnostic recording exceeds the local storage limit.".to_owned());
        }
        let encrypted = self.cipher.seal(&json)?;
        if encrypted.len() > DIAGNOSTIC_RECORD_MAX_BYTES {
            return Err(
                "Encrypted diagnostic recording exceeds the local storage limit.".to_owned(),
            );
        }
        self.write_atomic(&target, &encrypted, create)
    }

    fn list_unlocked(&self) -> Result<Vec<DiagnosticSummary>, String> {
        let paths = self.record_paths()?;
        let mut summaries = Vec::with_capacity(paths.len());
        for path in paths {
            let Some(id) = record_id_from_path(&path) else {
                continue;
            };
            let Ok((session, _)) = self.read_record(id) else {
                continue;
            };
            summaries.push(DiagnosticSummary {
                id: session.recording.record_id.clone(),
                title: session.title,
                pinned: session.pinned,
                state: session.state,
                started_at: session.recording.started_at,
                duration_ms: session.recording.duration_ms,
                samples: session.recording.samples.len().min(u32::MAX as usize) as u32,
                cloud_status: session.cloud.map(|cloud| cloud.status),
            });
        }
        summaries.sort_by(|left, right| {
            right
                .started_at
                .cmp(&left.started_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(summaries)
    }

    fn record_paths(&self) -> Result<Vec<PathBuf>, String> {
        let mut paths = Vec::new();
        let entries = fs::read_dir(&self.directory)
            .map_err(|error| io_error("read diagnostic store directory", error))?;
        for entry in entries {
            let entry = entry.map_err(|error| io_error("read diagnostic store entry", error))?;
            let name = entry.file_name();
            let Some(id) = record_id_from_name(&name) else {
                continue;
            };
            if !valid_diagnostic_id(id) {
                continue;
            }
            paths.push(entry.path());
            if paths.len() > DIAGNOSTIC_RECORD_LIST_LIMIT {
                return Err(
                    "Too many diagnostic recording files; remove excess records first.".to_owned(),
                );
            }
        }
        Ok(paths)
    }

    fn read_record(
        &self,
        id: &str,
    ) -> Result<(DiagnosticSession, Option<DiagnosticPrivateUploadReference>), String> {
        let path = self.record_path(id)?;
        let encrypted = read_regular_record(&path)?;
        if encrypted.len() > DIAGNOSTIC_RECORD_MAX_BYTES {
            return Err("Diagnostic recording exceeds the local storage limit.".to_owned());
        }
        let json = self.cipher.open(&encrypted)?;
        if json.len() > DIAGNOSTIC_RECORD_MAX_BYTES {
            return Err(
                "Decrypted diagnostic recording exceeds the local storage limit.".to_owned(),
            );
        }
        let value: Value = serde_json::from_str(&json)
            .map_err(|_| "Diagnostic recording is corrupt or unsupported.".to_owned())?;
        let private_upload = decode_private_upload(&value)?;
        let session = DiagnosticSession::from_value(&value)?;
        if session.recording.record_id != id {
            return Err("Diagnostic record ID does not match its file name.".to_owned());
        }
        validate_private_upload(&session, private_upload.as_ref())?;
        Ok((session, private_upload))
    }

    fn write_atomic(&self, target: &Path, encrypted: &[u8], create: bool) -> Result<(), String> {
        let temp = self.temporary_path(target);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        configure_new_file(&mut options);
        let mut file = options
            .open(&temp)
            .map_err(|error| io_error("create diagnostic temporary file", error))?;
        let write_result = file
            .write_all(encrypted)
            .and_then(|_| file.sync_all())
            .map_err(|error| io_error("write diagnostic temporary file", error));
        drop(file);
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }

        let replacement_result = if create {
            match fs::symlink_metadata(target) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    atomic_move(&temp, target, false)
                }
                Ok(_) => Err("Diagnostic recording already exists.".to_owned()),
                Err(error) => Err(io_error("recheck diagnostic record", error)),
            }
        } else {
            match fs::symlink_metadata(target) {
                Ok(metadata) if is_regular_non_reparse(&metadata) => {
                    atomic_move(&temp, target, true)
                }
                Ok(_) => {
                    Err("Refusing to replace a symlink or reparse diagnostic record.".to_owned())
                }
                Err(error) => Err(io_error("recheck existing diagnostic record", error)),
            }
        };
        let _ = fs::remove_file(&temp);
        replacement_result
    }

    fn temporary_path(&self, target: &Path) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        self.directory.join(format!(
            "{}.{}.{}.{}.tmp",
            target
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("diagnostic"),
            std::process::id(),
            stamp,
            sequence
        ))
    }

    fn record_path(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_diagnostic_id(id) {
            return Err("Invalid diagnostic recording ID.".to_owned());
        }
        Ok(self.directory.join(format!("{id}{RECORD_SUFFIX}")))
    }

    fn ensure_directory(&self) -> Result<(), String> {
        ensure_directory_no_reparse(&self.directory)
    }

    fn lock(&self) -> Result<MutexGuard<'_, ()>, String> {
        self.gate
            .lock()
            .map_err(|_| "Diagnostic store lock is unavailable.".to_owned())
    }
}

fn encode_record(
    session: &DiagnosticSession,
    private_upload: Option<&DiagnosticPrivateUploadReference>,
) -> Result<String, String> {
    let mut value = serde_json::to_value(session)
        .map_err(|_| "Could not serialize diagnostic recording.".to_owned())?;
    let upload = value
        .as_object_mut()
        .and_then(|object| object.get_mut("upload"))
        .ok_or_else(|| "Diagnostic upload field is unavailable.".to_owned())?;
    match (upload, private_upload) {
        (Value::Null, None) => {}
        (Value::Object(upload), Some(private)) => {
            validate_private_upload(session, Some(private))?;
            upload.insert(
                PRIVATE_UPLOAD_DIGEST_KEY.to_owned(),
                Value::String(private.digest.clone()),
            );
            upload.insert(
                PRIVATE_UPLOAD_ACCOUNT_KEY.to_owned(),
                Value::String(private.account.clone()),
            );
        }
        _ => return Err("Diagnostic upload reference does not match the session.".to_owned()),
    }
    serde_json::to_string(&value)
        .map_err(|_| "Could not serialize diagnostic recording.".to_owned())
}

fn recording_extends(previous: &DiagnosticSession, next: &DiagnosticSession) -> bool {
    previous.recording.record_id == next.recording.record_id
        && previous.recording.started_at == next.recording.started_at
        && previous.recording.system == next.recording.system
        && next.recording.duration_ms >= previous.recording.duration_ms
        && next
            .recording
            .samples
            .get(..previous.recording.samples.len())
            == Some(previous.recording.samples.as_slice())
}

fn decode_private_upload(
    value: &Value,
) -> Result<Option<DiagnosticPrivateUploadReference>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "Diagnostic recording is corrupt or unsupported.".to_owned())?;
    let upload = object
        .get("upload")
        .ok_or_else(|| "Diagnostic upload field is unavailable.".to_owned())?;
    if upload.is_null() {
        return Ok(None);
    }
    let upload = upload
        .as_object()
        .ok_or_else(|| "Diagnostic upload reference is corrupt.".to_owned())?;
    let digest = upload
        .get(PRIVATE_UPLOAD_DIGEST_KEY)
        .and_then(Value::as_str)
        .ok_or_else(|| "Diagnostic upload digest is unavailable.".to_owned())?
        .to_owned();
    let account = upload
        .get(PRIVATE_UPLOAD_ACCOUNT_KEY)
        .and_then(Value::as_str)
        .ok_or_else(|| "Diagnostic upload account reference is unavailable.".to_owned())?
        .to_owned();
    DiagnosticPrivateUploadReference::new(digest, account).map(Some)
}

fn validate_private_upload(
    session: &DiagnosticSession,
    private_upload: Option<&DiagnosticPrivateUploadReference>,
) -> Result<(), String> {
    match (&session.upload, private_upload) {
        (None, None) => Ok(()),
        (Some(_), Some(private))
            if is_lower_hex_digest(&private.digest) && is_lower_hex_digest(&private.account) =>
        {
            Ok(())
        }
        _ => Err("Diagnostic upload consent requires its encrypted private reference.".to_owned()),
    }
}

fn is_lower_hex_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn record_id_from_name(name: &std::ffi::OsStr) -> Option<&str> {
    let name = name.to_str()?;
    let id = name.strip_suffix(RECORD_SUFFIX)?;
    valid_diagnostic_id(id).then_some(id)
}

fn record_id_from_path(path: &Path) -> Option<&str> {
    record_id_from_name(path.file_name()?)
}

fn ensure_directory_no_reparse(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err("Diagnostic store directory must be a normalized absolute path.".to_owned());
    }
    let mut ancestors = path.ancestors().collect::<Vec<_>>();
    ancestors.reverse();
    for ancestor in ancestors {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.is_dir() && !is_reparse_point(&metadata) => {}
            Ok(_) => {
                return Err("Diagnostic store path contains a symlink or reparse point.".to_owned())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match create_private_directory(ancestor) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => {
                        return Err(io_error("create diagnostic store directory", error));
                    }
                }
                let metadata = fs::symlink_metadata(ancestor)
                    .map_err(|error| io_error("verify diagnostic store directory", error))?;
                if !metadata.is_dir() || is_reparse_point(&metadata) {
                    return Err(
                        "Diagnostic store path contains a symlink or reparse point.".to_owned()
                    );
                }
            }
            Err(error) => return Err(io_error("inspect diagnostic store directory", error)),
        }
    }
    Ok(())
}

fn read_regular_record(path: &Path) -> Result<Vec<u8>, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    configure_no_follow(&mut options);
    // Keep the first Windows handle alive so its file ID cannot be reused on replacement.
    #[cfg(windows)]
    let original = options
        .open(path)
        .map_err(|error| io_error("open diagnostic record for inspection", error))?;
    #[cfg(windows)]
    let before = original
        .metadata()
        .map_err(|error| io_error("inspect diagnostic record", error))?;
    #[cfg(not(windows))]
    let before =
        fs::symlink_metadata(path).map_err(|error| io_error("inspect diagnostic record", error))?;
    if !is_regular_non_reparse(&before) || before.len() > DIAGNOSTIC_RECORD_MAX_BYTES as u64 {
        return Err("Invalid diagnostic recording file.".to_owned());
    }
    let file = options
        .open(path)
        .map_err(|error| io_error("open diagnostic record", error))?;
    let opened = file
        .metadata()
        .map_err(|error| io_error("inspect opened diagnostic record", error))?;
    if !is_regular_non_reparse(&opened) || opened.len() > DIAGNOSTIC_RECORD_MAX_BYTES as u64 {
        return Err("Invalid opened diagnostic recording file.".to_owned());
    }
    #[cfg(windows)]
    let unchanged = record_file_id(&original)? == record_file_id(&file)?;
    #[cfg(not(windows))]
    let unchanged = same_file_identity(&before, &opened);
    if !unchanged {
        return Err("Diagnostic recording changed while opening.".to_owned());
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    file.take(DIAGNOSTIC_RECORD_MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| io_error("read diagnostic record", error))?;
    if bytes.len() > DIAGNOSTIC_RECORD_MAX_BYTES {
        return Err("Diagnostic recording exceeds the local storage limit.".to_owned());
    }
    Ok(bytes)
}

fn configure_new_file(options: &mut OpenOptions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let _ = options;
}

fn configure_no_follow(options: &mut OpenOptions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let _ = options;
}

fn create_private_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(false).mode(0o700);
        builder.create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(path)
    }
}

fn atomic_move(source: &Path, destination: &Path, replace: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let source = source
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let destination = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let mut flags = MOVEFILE_WRITE_THROUGH;
        if replace {
            flags |= MOVEFILE_REPLACE_EXISTING;
        }
        let result = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(destination.as_ptr()),
                flags,
            )
        };
        if result.as_bool() {
            Ok(())
        } else {
            Err(io_error(
                "atomically replace diagnostic record",
                std::io::Error::last_os_error(),
            ))
        }
    }
    #[cfg(not(windows))]
    {
        if replace {
            fs::rename(source, destination)
                .map_err(|error| io_error("atomically replace diagnostic record", error))
        } else {
            // A same-directory hard link is atomic and fails if the destination already exists.
            // The caller removes the temporary name after linking.
            fs::hard_link(source, destination)
                .map_err(|error| io_error("create diagnostic record without replacement", error))
        }
    }
}

#[cfg(windows)]
fn record_file_id(file: &fs::File) -> Result<(u32, u32, u32), String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let handle = HANDLE(file.as_raw_handle() as isize);
    if !unsafe { GetFileInformationByHandle(handle, &mut info) }.as_bool() {
        return Err(io_error(
            "query diagnostic file ID",
            std::io::Error::last_os_error(),
        ));
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

#[cfg(not(windows))]
fn same_file_identity(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        left.dev() == right.dev() && left.ino() == right.ino()
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (left, right);
        true
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn is_regular_non_reparse(metadata: &fs::Metadata) -> bool {
    metadata.is_file() && !is_reparse_point(metadata)
}

fn io_error(context: &str, error: std::io::Error) -> String {
    format!("{context}: {error}")
}

#[test]
fn diagnostic_record_requires_a_regular_bounded_file() {
    let directory = tempfile::tempdir().unwrap();
    let record = directory.path().join("record");
    fs::write(&record, b"sample").unwrap();
    assert_eq!(read_regular_record(&record).unwrap(), b"sample");
    assert!(read_regular_record(directory.path()).is_err());
    #[cfg(unix)]
    {
        let link = directory.path().join("link");
        std::os::unix::fs::symlink(&record, &link).unwrap();
        assert!(read_regular_record(&link).is_err());
    }
    fs::File::create(&record)
        .unwrap()
        .set_len(DIAGNOSTIC_RECORD_MAX_BYTES as u64 + 1)
        .unwrap();
    assert!(read_regular_record(&record).is_err());
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}
