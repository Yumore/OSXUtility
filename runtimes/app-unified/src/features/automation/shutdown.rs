//! A real exit seals admission before cancelling work. A tray hide never reaches this path.
use crate::activity_task_handle::{ActivityTaskHandle, SessionDiagnosticLevel};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Work {
    Hosts(Option<String>),
    Archive,
    Schedule,
    Cleaner,
}

#[derive(Default)]
struct State {
    closing: bool,
    workers: Vec<(Work, JoinHandle<()>)>,
    failed: Vec<Work>,
}

impl State {
    fn reap(&mut self) {
        let mut i = 0;
        while i < self.workers.len() {
            if self.workers[i].1.is_finished() {
                let (kind, worker) = self.workers.swap_remove(i);
                if worker.join().is_err() && !self.failed.contains(&kind) {
                    self.failed.push(kind);
                }
            } else {
                i += 1;
            }
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Workers(Arc<Mutex<State>>);

impl Workers {
    pub(crate) fn spawn(&self, kind: Work, task: impl FnOnce() + Send + 'static) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !state.closing {
            state.reap();
            state.workers.push((kind, std::thread::spawn(task)));
        }
    }

    pub(crate) fn track_cleaner(&self, worker: JoinHandle<()>) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        state.reap();
        state.workers.push((Work::Cleaner, worker));
    }

    pub(crate) fn seal(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).closing = true;
    }

    pub(crate) fn wait(&self, deadline: Instant) -> Vec<Work> {
        loop {
            {
                let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
                state.reap();
                if state.workers.is_empty() || Instant::now() >= deadline {
                    let mut pending = state.failed.clone();
                    for (kind, _) in &state.workers {
                        if !pending.contains(kind) {
                            pending.push(kind.clone());
                        }
                    }
                    return pending;
                }
            }
            std::thread::sleep(
                Duration::from_millis(10).min(deadline.saturating_duration_since(Instant::now())),
            );
        }
    }
}

// Persist only operation kinds and expected Hosts digests, never contents, paths or commands.
fn marker() -> Result<PathBuf, String> {
    Ok(crate::user_preferences::preferences_path()?.with_file_name("interrupted-work.json"))
}

fn save(path: &Path, pending: &[Work]) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing recovery folder")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    crate::user_preferences::validate_directory(parent)?;
    let mut stage = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(pending).map_err(|e| e.to_string())?;
    stage
        .write_all(&bytes)
        .and_then(|_| stage.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    stage.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn remember(pending: &[Work]) {
    if !pending.is_empty() {
        eprintln!("Unconfirmed work on exit: {pending:?}");
        if let Err(error) = marker().and_then(|path| save(&path, pending)) {
            eprintln!("Could not persist exit diagnostics: {error}");
        }
    }
}

fn recover(path: &Path, report: impl Fn(Work)) -> Result<(), String> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result.map_err(|e| e.to_string())?,
    };
    if !meta.is_file() || meta.len() > 16384 {
        return Err("Invalid interrupted-work record".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let pending: Vec<Work> =
        serde_json::from_reader(file.take(16385)).map_err(|e| e.to_string())?;
    for work in pending {
        report(work);
    }
    fs::remove_file(path).map_err(|e| e.to_string())
}

pub(crate) fn check_previous_exit(activity: &ActivityTaskHandle) {
    let result = marker().and_then(|path| recover(&path, |work| {
        let detail = match work {
            Work::Hosts(expected) => crate::hosts::review_interrupted_write(expected.as_deref()).unwrap_or_else(|e| format!("Could not verify Hosts: {e}")),
            Work::Archive => "Check archive output and any .osxutility-archive-* staging directories before retrying.".into(),
            Work::Schedule => "Check the last scheduled task and its history before retrying.".into(),
            Work::Cleaner => "Check Cleaner Plus history and affected files before retrying.".into(),
        };
        activity.record_session_diagnostic(SessionDiagnosticLevel::Warning, "Previous exit", format!("Task completion was not confirmed. {detail} No work was replayed."));
    }));
    if let Err(error) = result {
        activity.record_session_diagnostic(
            SessionDiagnosticLevel::Error,
            "Read previous exit record",
            error,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity_task_center::ActivityTaskCenter;
    use app_core::cancellation::CancellationToken;
    use std::sync::mpsc;

    #[test]
    fn exit_cancels_previews_waits_for_commits_and_rejects_new_work() {
        let (_center, tasks) = ActivityTaskCenter::new();
        let token = CancellationToken::default();
        let _reporter = tasks.begin_cancellable("archive", "test", token.clone());
        let (release, gate) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        tasks.workers.spawn(Work::Hosts(None), move || {
            gate.recv_timeout(Duration::from_secs(5)).unwrap();
            done.send("committed").unwrap();
        });
        tasks.begin_shutdown();
        assert!(token.is_cancelled());
        tasks
            .workers
            .spawn(Work::Archive, || panic!("late submission"));
        assert_eq!(tasks.workers.wait(Instant::now()), vec![Work::Hosts(None)]);
        release.send(()).unwrap();
        assert!(tasks
            .workers
            .wait(Instant::now() + Duration::from_secs(5))
            .is_empty());
        assert_eq!(finished.into_iter().collect::<Vec<_>>(), vec!["committed"]);
    }

    #[test]
    fn timeout_is_reported_once_without_replaying_work() {
        for pause_after in 0..3 {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().canonicalize().unwrap();
            let path = root.join("interrupted-work.json");
            let trace = root.join("steps");
            let worker_trace = trace.clone();
            let workers = Workers::default();
            let (paused, ready) = mpsc::channel();
            let (release, gate) = mpsc::channel();
            workers.spawn(Work::Schedule, move || {
                let mut output = fs::File::create(worker_trace).unwrap();
                for (i, step) in ["backup", "replace", "receipt"].iter().enumerate() {
                    if i == pause_after {
                        paused.send(()).unwrap();
                        gate.recv_timeout(Duration::from_secs(5)).unwrap();
                    }
                    writeln!(output, "{step}").unwrap();
                }
            });
            ready.recv_timeout(Duration::from_secs(5)).unwrap();
            workers.seal();
            let pending = workers.wait(Instant::now());
            assert_eq!(pending, vec![Work::Schedule]);
            save(&path, &pending).unwrap();
            release.send(()).unwrap();
            assert!(workers
                .wait(Instant::now() + Duration::from_secs(5))
                .is_empty());
            let seen = std::cell::RefCell::new(Vec::new());
            for _ in 0..2 {
                recover(&path, |item| seen.borrow_mut().push(item)).unwrap();
            }
            assert_eq!(seen.into_inner(), pending);
            assert_eq!(
                fs::read_to_string(trace).unwrap(),
                "backup\nreplace\nreceipt\n"
            );
        }
    }

    #[test]
    fn panic_is_reported_even_when_a_later_task_reaps_the_worker() {
        let workers = Workers::default();
        workers.spawn(Work::Archive, || panic!("simulated codec failure"));
        workers.spawn(Work::Schedule, || {});
        workers.seal();
        assert_eq!(
            workers.wait(Instant::now() + Duration::from_secs(5)),
            vec![Work::Archive]
        );
    }
}
