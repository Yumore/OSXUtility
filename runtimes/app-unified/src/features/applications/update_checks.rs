use super::*;

// Keep each source's receiver, report and activity together across page switches.
#[derive(Default)]
pub(super) struct ApplicationUpdateChecks {
    pub(super) sparkle_check_report: Option<sparkle_updates::SparkleCheckReport>,
    pub(super) pending_sparkle_check: Option<Receiver<sparkle_updates::SparkleCheckReport>>,
    sparkle_check_activity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    sparkle_check_activity_language: Option<language::Language>,
    pub(super) homebrew_cask_update_report: Option<homebrew_cask_updates::CaskUpdateReport>,
    pub(super) pending_homebrew_cask_update:
        Option<Receiver<homebrew_cask_updates::CaskUpdateReport>>,
    homebrew_cask_activity_task: Option<activity_task_reporter::ActivityTaskReporter>,
    homebrew_cask_activity_language: Option<language::Language>,
    pub(super) app_store_update_report: Option<app_store_updates::AppStoreCheckReport>,
    pub(super) pending_app_store_update: Option<Receiver<app_store_updates::AppStoreCheckReport>>,
}

impl ApplicationUpdateChecks {
    pub(super) fn is_running(&self) -> bool {
        self.pending_sparkle_check.is_some()
            || self.pending_homebrew_cask_update.is_some()
            || self.pending_app_store_update.is_some()
    }

    pub(super) fn clear_reports(&mut self) {
        self.sparkle_check_report = None;
        self.homebrew_cask_update_report = None;
        self.app_store_update_report = None;
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: language::Language) {
        if let Some(receiver) = &self.pending_sparkle_check {
            match receiver.try_recv() {
                Ok(report) => {
                    self.finish_sparkle_check_activity(language, &report);
                    self.sparkle_check_report = Some(report);
                    self.pending_sparkle_check = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let report = sparkle_updates::SparkleCheckReport {
                        checked: 0,
                        current: 0,
                        failed: 1,
                        skipped: 0,
                        errors: vec!["Sparkle update check stopped unexpectedly.".to_owned()],
                        updates: Vec::new(),
                    };
                    self.finish_sparkle_check_activity(language, &report);
                    self.sparkle_check_report = Some(report);
                    self.pending_sparkle_check = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_homebrew_cask_update {
            match receiver.try_recv() {
                Ok(report) => {
                    self.finish_homebrew_cask_activity(language, &report);
                    self.homebrew_cask_update_report = Some(report);
                    self.pending_homebrew_cask_update = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let report = homebrew_cask_updates::CaskUpdateReport {
                        failed: 1,
                        errors: vec!["Homebrew Cask update check stopped unexpectedly.".to_owned()],
                        ..homebrew_cask_updates::CaskUpdateReport::default()
                    };
                    self.finish_homebrew_cask_activity(language, &report);
                    self.homebrew_cask_update_report = Some(report);
                    self.pending_homebrew_cask_update = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_app_store_update {
            match receiver.try_recv() {
                Ok(report) => {
                    self.app_store_update_report = Some(report);
                    self.pending_app_store_update = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.app_store_update_report = Some(app_store_updates::AppStoreCheckReport {
                        failed: 1,
                        errors: vec!["App Store update check stopped unexpectedly.".to_owned()],
                        ..app_store_updates::AppStoreCheckReport::default()
                    });
                    self.pending_app_store_update = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
    }

    fn finish_sparkle_check_activity(
        &mut self,
        language: language::Language,
        report: &sparkle_updates::SparkleCheckReport,
    ) {
        let successful = report.checked.saturating_sub(report.failed);
        let status = if report.failed == 0 && report.skipped == 0 {
            app_core::status::OperationStatus::Success
        } else if successful > 0 || (report.failed == 0 && report.skipped > 0) {
            app_core::status::OperationStatus::Partial
        } else {
            app_core::status::OperationStatus::Failure
        };
        let summary = language::text_with_values(
            self.sparkle_check_activity_language.unwrap_or(language),
            "activity_task_sparkle_check_result",
            &[
                ("checked", report.checked.to_string()),
                ("updates", report.updates.len().to_string()),
                ("current", report.current.to_string()),
                ("errors", report.failed.to_string()),
                ("skipped", report.skipped.to_string()),
            ],
        );
        if let Some(task) = &mut self.sparkle_check_activity_task {
            task.finish(status, summary);
        }
        crate::operation_log::record(&format!(
            "[Applications] Sparkle update check: {} checked, {} updates, {} failed, {} skipped",
            report.checked,
            report.updates.len(),
            report.failed,
            report.skipped
        ));
        self.sparkle_check_activity_task = None;
        self.sparkle_check_activity_language = None;
    }

    fn finish_homebrew_cask_activity(
        &mut self,
        language: language::Language,
        report: &homebrew_cask_updates::CaskUpdateReport,
    ) {
        let status = if report.failed == 0 {
            app_core::status::OperationStatus::Success
        } else if report.checked > 0 {
            app_core::status::OperationStatus::Partial
        } else {
            app_core::status::OperationStatus::Failure
        };
        let summary = language::text_with_values(
            self.homebrew_cask_activity_language.unwrap_or(language),
            "activity_task_homebrew_cask_check_result",
            &[
                ("checked", report.checked.to_string()),
                ("updates", report.updates.len().to_string()),
                ("errors", report.failed.to_string()),
            ],
        );
        if let Some(task) = &mut self.homebrew_cask_activity_task {
            task.finish(status, summary);
        }
        crate::operation_log::record(&format!(
            "[Applications] Homebrew Cask update check: {} matched, {} updates, {} failed",
            report.checked,
            report.updates.len(),
            report.failed
        ));
        self.homebrew_cask_activity_task = None;
        self.homebrew_cask_activity_language = None;
    }
}

impl UnifiedApp {
    pub(super) fn check_sparkle_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        self.start_sparkle_update_check();
    }

    fn start_sparkle_update_check(&mut self) {
        let language_id = self.preferences.language;
        let mut activity = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_sparkle_check"),
            language::text(language_id, "nav_applications"),
        );
        activity.progress(
            language::text(language_id, "activity_task_sparkle_check_stage"),
            None,
            None,
            "",
        );
        let applications = self.applications.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(sparkle_updates::check(&applications));
        });
        self.update_checks.sparkle_check_report = None;
        self.update_checks.sparkle_check_activity_task = Some(activity);
        self.update_checks.sparkle_check_activity_language = Some(language_id);
        self.update_checks.pending_sparkle_check = Some(receiver);
    }

    pub(super) fn check_homebrew_cask_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        self.start_homebrew_cask_update_check();
    }

    fn start_homebrew_cask_update_check(&mut self) {
        let language_id = self.preferences.language;
        let mut activity = self.activity_task_handle.begin(
            language::text(language_id, "activity_task_homebrew_cask_check"),
            language::text(language_id, "nav_applications"),
        );
        activity.progress(
            language::text(language_id, "activity_task_homebrew_cask_check_stage"),
            None,
            None,
            "",
        );
        let applications = self.applications.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(homebrew_cask_updates::check(&applications));
        });
        self.update_checks.homebrew_cask_update_report = None;
        self.update_checks.homebrew_cask_activity_task = Some(activity);
        self.update_checks.homebrew_cask_activity_language = Some(language_id);
        self.update_checks.pending_homebrew_cask_update = Some(receiver);
    }

    pub(super) fn check_app_store_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        self.start_app_store_update_check();
    }

    fn start_app_store_update_check(&mut self) {
        let applications = self.applications.clone();
        let region = self.preferences.app_store_region;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let report = app_store_updates::check(&applications, region);
            crate::operation_log::record(&format!(
                "[Applications] App Store update check: {} checked, {} updates, {} failed, {} skipped",
                report.checked,
                report.updates.len(),
                report.failed,
                report.skipped
            ));
            let _ = sender.send(report);
        });
        self.update_checks.app_store_update_report = None;
        self.update_checks.pending_app_store_update = Some(receiver);
    }

    pub(super) fn check_all_application_updates(&mut self) {
        if self.sparkle_update_busy() {
            return;
        }
        let applications = self.applications.clone();
        if applications.is_empty() {
            self.update_checks.clear_reports();
            return;
        }
        if applications
            .iter()
            .any(|application| application.sparkle_feed_url.is_some())
        {
            self.start_sparkle_update_check();
        } else {
            self.update_checks.sparkle_check_report = None;
        }
        if crate::platform::homebrew_executable().is_some() {
            self.start_homebrew_cask_update_check();
        } else {
            self.update_checks.homebrew_cask_update_report = None;
        }
        if applications
            .iter()
            .any(|application| application.has_app_store_receipt)
        {
            self.start_app_store_update_check();
        } else {
            self.update_checks.app_store_update_report = None;
        }
    }
}

#[test]
fn disconnected_source_does_not_discard_other_checks_or_leave_stale_reports() {
    let mut checks = ApplicationUpdateChecks::default();
    let (sender, rx) = mpsc::channel();
    checks.pending_sparkle_check = Some(rx);
    drop(sender);
    let (sender, rx) = mpsc::channel();
    checks.pending_homebrew_cask_update = Some(rx);
    sender
        .send(homebrew_cask_updates::CaskUpdateReport::default())
        .unwrap();
    let (sender, rx) = mpsc::channel();
    checks.pending_app_store_update = Some(rx);
    let context = egui::Context::default();
    checks.poll(&context, language::Language::English);
    assert!(checks.is_running());
    assert_eq!(checks.sparkle_check_report.as_ref().unwrap().failed, 1);
    assert_eq!(
        checks.homebrew_cask_update_report.as_ref().unwrap().failed,
        0
    );
    assert!(checks.app_store_update_report.is_none());
    drop(sender);
    checks.poll(&context, language::Language::English);
    assert!(!checks.is_running());
    assert_eq!(checks.app_store_update_report.as_ref().unwrap().failed, 1);
    checks.clear_reports();
    assert!(checks.sparkle_check_report.is_none());
    assert!(checks.homebrew_cask_update_report.is_none());
    assert!(checks.app_store_update_report.is_none());
}
