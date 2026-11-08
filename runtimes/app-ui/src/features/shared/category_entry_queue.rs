use std::collections::VecDeque;

use super::{FunctionCategory, Page};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct EntryCheck {
    pub(super) page: Page,
    pub(super) step: EntryCheckStep,
    pub(super) label: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EntryCheckStep {
    PageEntry(Page),
    CleanupLocalHistory,
    CleanupSavedCloudHistory,
    CleanupReceipts,
    SoftlinkHistory,
    StartupEntries,
    StartupBootTrace,
    ServiceInventory,
    ServiceRecoveryList,
    RecoveryEntries,
    RecoveryRegistryBackups,
    RecoveryGameModeStatus,
    ScheduleEntries,
    ScheduleRuntime,
    Win11BackupList,
    Win11SystemState,
    Win11InstalledApps,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct EntryCheckProgress {
    pub(super) current_label: Option<&'static str>,
    pub(super) completed: usize,
    pub(super) total: usize,
    pub(super) waiting_for_existing_task: bool,
    pub(super) has_pending: bool,
    pub(super) skipped: bool,
}

pub(super) struct EntryCheckQueue {
    current_category: Option<FunctionCategory>,
    generation: u64,
    pending: VecDeque<EntryCheck>,
    active: Option<(u64, EntryCheck)>,
    completed: usize,
    total: usize,
    skipped: bool,
}

impl EntryCheckQueue {
    pub(super) fn new() -> Self {
        Self {
            current_category: None,
            generation: 0,
            pending: VecDeque::new(),
            active: None,
            completed: 0,
            total: 0,
            skipped: false,
        }
    }

    pub(super) fn replace_category(
        &mut self,
        category: FunctionCategory,
        checks: Vec<EntryCheck>,
    ) {
        self.generation = self.generation.wrapping_add(1);
        self.current_category = Some(category);
        self.pending = checks.into();
        self.completed = 0;
        self.total = self.pending.len();
        self.skipped = false;
    }

    pub(super) fn active(&self) -> Option<(u64, EntryCheck)> {
        self.active
    }

    pub(super) fn has_previous_category_check(&self) -> bool {
        self.active
            .is_some_and(|(generation, _)| generation != self.generation)
    }

    pub(super) fn take_next_if_idle(&mut self) -> Option<(u64, EntryCheck)> {
        if self.active.is_some() {
            return None;
        }
        let check = self.pending.pop_front()?;
        let active = (self.generation, check);
        self.active = Some(active);
        Some(active)
    }

    pub(super) fn finish_active(&mut self, generation: u64) -> bool {
        let Some((active_generation, _)) = self.active else {
            return false;
        };
        if active_generation != generation {
            return false;
        }
        self.active = None;
        if generation == self.generation {
            self.completed = self.completed.saturating_add(1).min(self.total);
        }
        true
    }

    pub(super) fn skip_pending(&mut self) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        self.pending.clear();
        self.skipped = true;
        true
    }

    pub(super) fn has_current_work(&self) -> bool {
        self.current_category.is_some() && self.has_pending_work()
    }

    pub(super) fn has_pending_work(&self) -> bool {
        self.active
            .is_some_and(|(generation, _)| generation == self.generation)
            || !self.pending.is_empty()
    }

    pub(super) fn has_page_work(&self, page: Page) -> bool {
        self.active
            .is_some_and(|(_, check)| check.page == page)
            || self.pending.iter().any(|check| check.page == page)
    }

    pub(super) fn should_pause_background_checks(&self) -> bool {
        self.has_pending_work()
    }

    pub(super) fn can_skip_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub(super) fn progress(&self, waiting_for_existing_task: bool) -> EntryCheckProgress {
        let active_for_current = self
            .active
            .filter(|(generation, _)| *generation == self.generation)
            .map(|(_, check)| check.label);
        let next_label = if self.active.is_none() {
            self.pending.front().map(|check| check.label)
        } else {
            None
        };
        EntryCheckProgress {
            current_label: active_for_current.or(next_label),
            completed: self.completed,
            total: self.total,
            waiting_for_existing_task,
            has_pending: self.pending.len() > 0 || active_for_current.is_some(),
            skipped: self.skipped,
        }
    }
}
