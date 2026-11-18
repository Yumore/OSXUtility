use super::panel_message::PanelMessage;
use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::status::OperationStatus;

const MAX_ACTIVITY_DETAILS: usize = 40;

pub(super) fn record_details(
    activity: &mut ActivityTaskReporter,
    message: &PanelMessage,
    language: crate::language::Language,
) {
    let mut omitted = 0usize;
    match message {
        PanelMessage::Inventory(Ok(audit)) => {
            for detail in audit.scan_errors.iter().take(MAX_ACTIVITY_DETAILS) {
                activity.log(bounded(detail));
            }
            omitted = audit.scan_errors.len().saturating_sub(MAX_ACTIVITY_DETAILS);
        }
        PanelMessage::Uninstall(Ok(summary)) => {
            for detail in summary.details.iter().take(MAX_ACTIVITY_DETAILS) {
                activity.log(bounded(detail));
            }
            omitted = summary.details.len().saturating_sub(MAX_ACTIVITY_DETAILS);
        }
        PanelMessage::ForceUninstall(_, Ok(review)) => {
            let details_count = review.uninstall_summary.details.len();
            for detail in review
                .uninstall_summary
                .details
                .iter()
                .take(MAX_ACTIVITY_DETAILS)
            {
                activity.log(bounded(detail));
            }
            omitted = details_count.saturating_sub(MAX_ACTIVITY_DETAILS);
            let remaining = MAX_ACTIVITY_DETAILS.saturating_sub(details_count);
            let mut remaining = remaining;
            if let Some(audit) = &review.leftover_audit {
                let logged = audit.scan_errors.len().min(remaining);
                for detail in audit.scan_errors.iter().take(logged) {
                    activity.log(bounded(detail));
                }
                remaining = remaining.saturating_sub(logged);
                omitted = omitted.saturating_add(audit.scan_errors.len().saturating_sub(logged));
            }
            if let Some(error) = &review.leftover_scan_error {
                if remaining > 0 {
                    activity.log(bounded(error));
                } else {
                    omitted = omitted.saturating_add(1);
                }
            }
        }
        PanelMessage::Residues(Ok(audit)) => {
            for detail in audit.scan_errors.iter().take(MAX_ACTIVITY_DETAILS) {
                activity.log(bounded(detail));
            }
            omitted = audit.scan_errors.len().saturating_sub(MAX_ACTIVITY_DETAILS);
        }
        PanelMessage::Quarantine(Ok(result)) | PanelMessage::Restore(Ok(result)) => {
            activity.log(bounded(&format!("Manifest: {}", result.manifest_path)));
            for item in result.items.iter().take(MAX_ACTIVITY_DETAILS) {
                activity.log(bounded(&format!(
                    "{} · {} · {}: {}",
                    item.kind.as_str(),
                    item.name,
                    item.source_target,
                    item.message
                )));
            }
            omitted = result.items.len().saturating_sub(MAX_ACTIVITY_DETAILS);
        }
        PanelMessage::Inventory(Err(error))
        | PanelMessage::Uninstall(Err(error))
        | PanelMessage::ForceUninstall(_, Err(error))
        | PanelMessage::Residues(Err(error))
        | PanelMessage::Quarantine(Err(error))
        | PanelMessage::Restore(Err(error)) => activity.log(bounded(error)),
    }
    if omitted > 0 {
        activity.log(
            crate::activity_task_reporter::activity_output_truncated_notice(language, omitted),
        );
    }
}

fn bounded(value: &str) -> String {
    crate::activity_task_reporter::bounded_activity_detail(value)
}

pub(super) fn result(
    message: &PanelMessage,
    language: crate::language::Language,
    cancellation_requested: bool,
) -> (OperationStatus, String) {
    let text = |key| crate::language::text(language, key);
    match message {
        PanelMessage::Inventory(Err(_))
        | PanelMessage::Uninstall(Err(_))
        | PanelMessage::ForceUninstall(_, Err(_))
        | PanelMessage::Residues(Err(_))
        | PanelMessage::Quarantine(Err(_))
        | PanelMessage::Restore(Err(_)) => {
            let (status, key) = if cancellation_requested {
                (
                    OperationStatus::Cancelled,
                    "windows_uninstaller_activity_cancelled",
                )
            } else {
                (
                    OperationStatus::Failure,
                    "windows_uninstaller_activity_failed",
                )
            };
            (status, text(key).to_owned())
        }
        PanelMessage::Inventory(Ok(audit)) => (
            if audit.scan_error_count > 0 {
                OperationStatus::Partial
            } else {
                OperationStatus::Success
            },
            text("windows_uninstaller_inventory_completion")
                .replace("{count}", &audit.entries.len().to_string())
                .replace("{errors}", &audit.scan_error_count.to_string()),
        ),
        PanelMessage::Uninstall(Ok(summary)) => {
            let cancelled = summary.cancelled || cancellation_requested;
            let status = uninstall_status(
                summary.succeeded,
                summary.failed,
                summary.skipped,
                cancelled,
            );
            let cancelled = if cancelled {
                text("windows_uninstaller_cancel_status_yes")
            } else {
                text("windows_uninstaller_cancel_status_no")
            };
            (
                status,
                text("windows_uninstaller_completion_detail")
                    .replace("{succeeded}", &summary.succeeded.to_string())
                    .replace("{failed}", &summary.failed.to_string())
                    .replace("{skipped}", &summary.skipped.to_string())
                    .replace("{cancelled}", cancelled)
                    .replace("{details}", ""),
            )
        }
        PanelMessage::ForceUninstall(_, Ok(review)) => {
            let summary = &review.uninstall_summary;
            let cancelled = summary.cancelled || cancellation_requested;
            let candidates = review
                .leftover_audit
                .as_ref()
                .map_or(0, |audit| audit.candidates.len());
            let scan_errors = review
                .leftover_audit
                .as_ref()
                .map_or(0, |audit| audit.scan_error_count)
                + if review.leftover_scan_error.is_some() {
                    1
                } else {
                    0
                };
            let status = if cancelled {
                OperationStatus::Cancelled
            } else if summary.succeeded == 0 && summary.failed > 0 {
                OperationStatus::Failure
            } else if summary.failed > 0 || summary.skipped > 0 || scan_errors > 0 {
                OperationStatus::Partial
            } else {
                OperationStatus::Success
            };
            let cancelled = if cancelled {
                text("windows_uninstaller_cancel_status_yes")
            } else {
                text("windows_uninstaller_cancel_status_no")
            };
            (
                status,
                text("windows_uninstaller_force_completion_detail")
                    .replace("{succeeded}", &summary.succeeded.to_string())
                    .replace("{failed}", &summary.failed.to_string())
                    .replace("{skipped}", &summary.skipped.to_string())
                    .replace("{cancelled}", cancelled)
                    .replace("{candidates}", &candidates.to_string())
                    .replace("{errors}", &scan_errors.to_string()),
            )
        }
        PanelMessage::Residues(Ok(audit)) => (
            if cancellation_requested {
                OperationStatus::Cancelled
            } else if audit.scan_error_count > 0 {
                OperationStatus::Partial
            } else {
                OperationStatus::Success
            },
            text("windows_uninstaller_residue_completion")
                .replace("{candidates}", &audit.candidates.len().to_string())
                .replace("{errors}", &audit.scan_error_count.to_string()),
        ),
        PanelMessage::Quarantine(Ok(result)) => {
            let succeeded = result
                .items
                .iter()
                .filter(|item| item.quarantine_target.is_some())
                .count();
            let failed = result.items.len().saturating_sub(succeeded);
            (
                item_operation_status(succeeded, failed, cancellation_requested),
                item_summary(language, result.items.len(), succeeded, failed),
            )
        }
        PanelMessage::Restore(Ok(result)) => {
            let succeeded = result.items.iter().filter(|item| item.restored).count();
            let failed = result.items.len().saturating_sub(succeeded);
            (
                item_operation_status(succeeded, failed, cancellation_requested),
                item_summary(language, result.items.len(), succeeded, failed),
            )
        }
    }
}

fn uninstall_status(
    succeeded: usize,
    failed: usize,
    skipped: usize,
    cancelled: bool,
) -> OperationStatus {
    if cancelled {
        OperationStatus::Cancelled
    } else if succeeded == 0 && failed > 0 {
        OperationStatus::Failure
    } else if failed > 0 || skipped > 0 {
        OperationStatus::Partial
    } else {
        OperationStatus::Success
    }
}

fn item_operation_status(
    succeeded: usize,
    failed: usize,
    cancellation_requested: bool,
) -> OperationStatus {
    if cancellation_requested {
        OperationStatus::Cancelled
    } else if failed == 0 {
        OperationStatus::Success
    } else if succeeded == 0 {
        OperationStatus::Failure
    } else {
        OperationStatus::Partial
    }
}

fn item_summary(
    language: crate::language::Language,
    total: usize,
    succeeded: usize,
    failed: usize,
) -> String {
    crate::language::text(language, "windows_uninstaller_activity_items_summary")
        .replace("{count}", &total.to_string())
        .replace("{succeeded}", &succeeded.to_string())
        .replace("{failed}", &failed.to_string())
}
