//! Pi session import adapted from the pinned pi-rust CLI importer.
//!
//! Upstream: https://github.com/bigfish1913/pi-rust, commit
//! 668d7d7b570954715f7781bf22e005ad83d51b2e, MIT. The upstream helper is
//! crate-private, so this app boundary preserves its JSONL/recovery validation
//! and canonical publication flow while returning the imported session ID.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::harness::session::jsonl::{
    JsonlSessionCreateOptions, JsonlSessionListOptions, JsonlSessionRepo, JsonlSessionRepoOptions,
    JsonlSessionStorage,
};
use crate::harness::session::types::SessionStorage;
use crate::harness::session::{DefaultIdGenerator, SystemClock};
use crate::tools::os_env::OsExecutionEnv;
use crate::tools::FileSystem;

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value: OsString = path.as_os_str().to_owned();
    value.push(suffix);
    value.into()
}

/// Import a Pi JSONL session into the app's canonical session repository.
///
/// The source and optional progress companion are copied to a private staging
/// directory, validated together, and published under the preserved session
/// identity. Existing identities are never overwritten.
pub(crate) async fn import_session_file(
    source: &Path,
    cwd: &Path,
    sessions_root: &Path,
) -> Result<String, String> {
    let source = if source.is_absolute() {
        source.to_path_buf()
    } else {
        cwd.join(source)
    };
    std::fs::create_dir_all(sessions_root).map_err(|error| error.to_string())?;

    let source_progress = append_suffix(&source, ".progress.jsonl");
    let _source_lock = if source_progress
        .try_exists()
        .map_err(|error| error.to_string())?
    {
        let lock_path = append_suffix(&source, ".lock");
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock_path)
            .map_err(|error| format!("lock import source: {error}"))?;
        fs2::FileExt::try_lock_exclusive(&lock).map_err(|_| {
            "close the source session before importing its recovery pair".to_owned()
        })?;
        Some(lock)
    } else {
        None
    };

    let staging = tempfile::tempdir_in(sessions_root).map_err(|error| error.to_string())?;
    let staged = staging.path().join("history.stage");
    let staged_progress = append_suffix(&staged, ".progress.jsonl");
    let mut attempts = 0;
    let has_progress = loop {
        std::fs::copy(&source, &staged).map_err(|error| format!("copy import: {error}"))?;
        let copied_history = std::fs::read(&staged).map_err(|error| error.to_string())?;
        let has_progress = match std::fs::copy(&source_progress, &staged_progress) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let _ = std::fs::remove_file(&staged_progress);
                false
            }
            Err(error) => return Err(format!("copy recovery import: {error}")),
        };
        if copied_history == std::fs::read(&source).map_err(|error| error.to_string())? {
            break has_progress;
        }
        attempts += 1;
        if attempts >= 4 {
            return Err(
                "source history changed during import; retry when the session is idle".into(),
            );
        }
        tokio::task::yield_now().await;
    };

    let cwd_text = cwd.to_string_lossy().into_owned();
    let fs: Arc<dyn FileSystem> = Arc::new(OsExecutionEnv::with_cwd(cwd.to_path_buf()));
    let validated = JsonlSessionStorage::load(
        fs.clone(),
        &staged.to_string_lossy(),
        Arc::new(SystemClock),
        Arc::new(DefaultIdGenerator::new()),
    )
    .await
    .map_err(|error| format!("invalid session import: {error}"))?;
    validated
        .read_progress("")
        .await
        .map_err(|error| format!("invalid recovery import: {error}"))?;
    let mut metadata = validated.jsonl_metadata().clone();
    drop(validated);

    let text = std::fs::read_to_string(&staged).map_err(|error| error.to_string())?;
    let (first, rest) = text
        .split_once('\n')
        .ok_or_else(|| "import has no complete header".to_owned())?;
    let mut header = crate::harness::session::jsonl::codec::parse_header(first)
        .map_err(|error| error.to_string())?;
    if has_progress && header.progress_format.is_none() {
        return Err("history-only artifact has an undeclared recovery companion".into());
    }
    header.progress_format = Some("assistant-progress-v1".into());
    std::fs::write(
        &staged,
        format!(
            "{}{}",
            crate::harness::session::jsonl::codec::encode_header(&header),
            rest
        ),
    )
    .map_err(|error| error.to_string())?;

    let repo = JsonlSessionRepo::with_env_cwd(JsonlSessionRepoOptions {
        fs,
        sessions_root: sessions_root.to_string_lossy().into_owned(),
        clock: Arc::new(SystemClock),
        ids: Arc::new(DefaultIdGenerator::new()),
    });
    if repo
        .list_typed(&JsonlSessionListOptions::default())
        .await
        .map_err(|error| error.to_string())?
        .iter()
        .any(|saved| saved.id == metadata.id)
    {
        return Err(format!("session {} already exists", metadata.id));
    }

    let destination = repo
        .create_typed(&JsonlSessionCreateOptions {
            id: Some(metadata.id.clone()),
            parent_session_id: metadata.parent_session_id.clone(),
            cwd: cwd_text,
            metadata: metadata.metadata.clone(),
        })
        .await
        .map_err(|error| error.to_string())?;
    let path = destination.jsonl_metadata().path.clone();
    drop(destination);

    let destination_progress = append_suffix(Path::new(&path), ".progress.jsonl");
    let publish = (|| -> std::io::Result<()> {
        if has_progress {
            std::fs::rename(&staged_progress, &destination_progress)?;
        }
        std::fs::rename(&staged, &path)
    })();
    if let Err(error) = publish {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&destination_progress);
        return Err(format!("publish import: {error}"));
    }

    metadata.path = path;
    let _storage = repo
        .open_by_jsonl_metadata(&metadata)
        .await
        .map_err(|error| error.to_string())?;
    Ok(metadata.id)
}
