use crate::cancellation::CancellationToken;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PauseStatus {
    #[default]
    Running,
    Requested,
    Paused,
    Resuming,
}

#[derive(Debug, Default)]
struct PauseState {
    requested: bool,
    waiting: bool,
    resuming: bool,
    finished: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PauseToken {
    state: Arc<(Mutex<PauseState>, Condvar)>,
}

impl PauseToken {
    pub fn pause(&self) {
        let _ = self.request_pause();
    }

    pub fn request_pause(&self) -> bool {
        if let Ok(mut state) = self.state.0.lock() {
            if state.finished || state.requested || state.resuming {
                return false;
            }
            state.requested = true;
            state.waiting = false;
            state.resuming = false;
            return true;
        }
        false
    }

    pub fn resume(&self) {
        if let Ok(mut state) = self.state.0.lock() {
            let was_waiting = state.waiting;
            state.requested = false;
            state.resuming = was_waiting;
            if !was_waiting {
                state.waiting = false;
            }
            self.state.1.notify_all();
        }
    }

    pub fn cancel_wait(&self) {
        if let Ok(mut state) = self.state.0.lock() {
            state.requested = false;
            state.waiting = false;
            state.resuming = false;
            self.state.1.notify_all();
        }
    }

    pub fn finish(&self) {
        if let Ok(mut state) = self.state.0.lock() {
            state.requested = false;
            state.waiting = false;
            state.resuming = false;
            state.finished = true;
            self.state.1.notify_all();
        }
    }

    pub fn is_paused(&self) -> bool {
        self.state
            .0
            .lock()
            .map(|state| state.requested)
            .unwrap_or(false)
    }

    pub fn status(&self) -> PauseStatus {
        self.state
            .0
            .lock()
            .map(|state| {
                if state.finished {
                    PauseStatus::Running
                } else if state.resuming {
                    PauseStatus::Resuming
                } else if state.waiting {
                    PauseStatus::Paused
                } else if state.requested {
                    PauseStatus::Requested
                } else {
                    PauseStatus::Running
                }
            })
            .unwrap_or_default()
    }

    pub fn wait_if_paused(&self) {
        let Ok(mut state) = self.state.0.lock() else {
            return;
        };
        while state.requested {
            state.waiting = true;
            let Ok(next) = self.state.1.wait(state) else {
                return;
            };
            state = next;
        }
        state.waiting = false;
        state.resuming = false;
    }

    /// Waits at a safe checkpoint, waking on cancellation and periodically checking
    /// whether the associated external resource is still available.
    pub fn wait_if_paused_with_cancel_and_check(
        &self,
        cancellation: &CancellationToken,
        mut resource_available: impl FnMut() -> bool,
    ) -> bool {
        const CHECK_INTERVAL: Duration = Duration::from_secs(1);
        const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(100);

        let Ok(mut state) = self.state.0.lock() else {
            return false;
        };
        let mut next_resource_check = Instant::now() + CHECK_INTERVAL;
        while state.requested {
            if cancellation.is_cancelled() {
                state.requested = false;
                state.waiting = false;
                state.resuming = false;
                self.state.1.notify_all();
                return false;
            }

            state.waiting = true;
            let until_resource_check =
                next_resource_check.saturating_duration_since(Instant::now());
            let wait_for = CANCEL_POLL_INTERVAL.min(until_resource_check);
            let Ok((next, _)) = self.state.1.wait_timeout(state, wait_for) else {
                return false;
            };
            state = next;

            if !state.requested {
                break;
            }
            if cancellation.is_cancelled() {
                state.requested = false;
                state.waiting = false;
                state.resuming = false;
                self.state.1.notify_all();
                return false;
            }
            if Instant::now() >= next_resource_check {
                drop(state);
                let available = resource_available();
                let Ok(next) = self.state.0.lock() else {
                    return false;
                };
                state = next;
                if !available {
                    state.requested = false;
                    state.waiting = false;
                    state.resuming = false;
                    self.state.1.notify_all();
                    return false;
                }
                if !state.requested {
                    break;
                }
                next_resource_check = Instant::now() + CHECK_INTERVAL;
            }
        }
        state.waiting = false;
        state.resuming = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::PauseToken;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn cloned_pause_token_blocks_until_resumed() {
        let pause = PauseToken::default();
        let worker_pause = pause.clone();
        let (sender, receiver) = mpsc::channel();
        pause.pause();
        std::thread::spawn(move || {
            worker_pause.wait_if_paused();
            let _ = sender.send(());
        });

        assert!(receiver.recv_timeout(Duration::from_millis(20)).is_err());
        pause.resume();
        receiver.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(!pause.is_paused());
    }
}
