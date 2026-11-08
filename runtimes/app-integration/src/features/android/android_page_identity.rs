use crate::android_ui_hierarchy::AndroidUiHierarchy;
use app_core::android_page_identity::{
    AndroidPageIdentityExpectation, AndroidPageIdentityObservation, AndroidPageIdentityOutcome,
};
use app_core::android_window_identity::{
    parse_android_window_identity, AndroidWindowIdentitySnapshot, AndroidWindowOwnerObservation,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::time::{Duration, Instant};

pub(crate) struct AndroidPageIdentityCheck {
    pub(crate) observation: AndroidPageIdentityObservation,
    pub(crate) hierarchy: AndroidUiHierarchy,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidPageIdentityProvider;

impl AndroidPageIdentityProvider {
    /// Checks one exact visible title against stable focus-owner evidence around the same hierarchy
    /// read. It returns only a bounded match result and never authorizes or performs UI actions.
    pub fn observe(
        &self,
        session: &super::AndroidDeviceSession,
        expectation: &AndroidPageIdentityExpectation,
        cancellation: &CancellationToken,
    ) -> Result<AndroidPageIdentityObservation, AppError> {
        ensure_not_cancelled(cancellation)?;
        session.with_exclusive(|session| {
            inspect_page_locked(session, expectation, cancellation).map(|check| check.observation)
        })
    }
}

pub(crate) fn inspect_page_locked(
    session: &super::AndroidDeviceSession,
    expectation: &AndroidPageIdentityExpectation,
    cancellation: &CancellationToken,
) -> Result<AndroidPageIdentityCheck, AppError> {
    inspect_page_locked_with_deadline(
        session,
        expectation,
        cancellation,
        Instant::now() + Duration::from_secs(30),
    )
}

/// Rechecks a fixed page identity using cancellation-insensitive reads for a compensating write
/// rollback. It never authorizes a new user action.
pub(crate) fn inspect_page_locked_for_recovery(
    session: &super::AndroidDeviceSession,
    expectation: &AndroidPageIdentityExpectation,
    deadline: Instant,
) -> Result<AndroidPageIdentityCheck, AppError> {
    let owner_before = read_window_identity_for_recovery(session, deadline)?;
    let hierarchy = session.read_hierarchy_locked_for_recovery(deadline)?;
    let owner_after = read_window_identity_for_recovery(session, deadline)?;
    let title_matches = hierarchy
        .nodes
        .iter()
        .filter(|node| {
            node.visible
                && node.bounds.within(hierarchy.screen)
                && node.text.trim() == expectation.title()
        })
        .count()
        .min(u16::MAX as usize) as u16;

    let outcome = if owner_before != owner_after {
        AndroidPageIdentityOutcome::WindowOwnerChanged
    } else if !owner_matches(
        &owner_after,
        expectation.owner_package(),
        expectation.owner_component(),
    ) {
        if owner_is_unknown(&owner_after) {
            AndroidPageIdentityOutcome::WindowOwnerUnknown
        } else {
            AndroidPageIdentityOutcome::WindowOwnerMismatch
        }
    } else {
        match title_matches {
            0 => AndroidPageIdentityOutcome::PageTitleNotFound,
            1 => AndroidPageIdentityOutcome::Matched,
            _ => AndroidPageIdentityOutcome::PageTitleAmbiguous,
        }
    };

    Ok(AndroidPageIdentityCheck {
        observation: AndroidPageIdentityObservation {
            outcome,
            exact_title_matches: title_matches,
        },
        hierarchy,
    })
}

pub(crate) fn inspect_page_locked_with_deadline(
    session: &super::AndroidDeviceSession,
    expectation: &AndroidPageIdentityExpectation,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<AndroidPageIdentityCheck, AppError> {
    ensure_not_cancelled(cancellation)?;
    let owner_before = read_window_identity_until(session, cancellation, deadline)?;
    let hierarchy = session.read_hierarchy_locked_until(deadline)?;
    let owner_after = read_window_identity_until(session, cancellation, deadline)?;
    ensure_not_cancelled(cancellation)?;
    let title_matches = hierarchy
        .nodes
        .iter()
        .filter(|node| {
            node.visible
                && node.bounds.within(hierarchy.screen)
                && node.text.trim() == expectation.title()
        })
        .count()
        .min(u16::MAX as usize) as u16;

    let outcome = if owner_before != owner_after {
        AndroidPageIdentityOutcome::WindowOwnerChanged
    } else if !owner_matches(
        &owner_after,
        expectation.owner_package(),
        expectation.owner_component(),
    ) {
        if owner_is_unknown(&owner_after) {
            AndroidPageIdentityOutcome::WindowOwnerUnknown
        } else {
            AndroidPageIdentityOutcome::WindowOwnerMismatch
        }
    } else {
        match title_matches {
            0 => AndroidPageIdentityOutcome::PageTitleNotFound,
            1 => AndroidPageIdentityOutcome::Matched,
            _ => AndroidPageIdentityOutcome::PageTitleAmbiguous,
        }
    };

    Ok(AndroidPageIdentityCheck {
        observation: AndroidPageIdentityObservation {
            outcome,
            exact_title_matches: title_matches,
        },
        hierarchy,
    })
}

fn read_window_identity_until(
    session: &super::AndroidDeviceSession,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<AndroidWindowIdentitySnapshot, AppError> {
    ensure_not_cancelled(cancellation)?;
    let output = session.run_shell_locked_until(&["dumpsys", "window"], deadline)?;
    if output.cancelled || cancellation.is_cancelled() {
        return Err(AppError::new("Android 页面身份检查已取消。"));
    }
    if output.cancelled
        || output.timed_out
        || output.exit_code != Some(0)
        || output.stdout_truncated
    {
        return Ok(AndroidWindowIdentitySnapshot::unknown());
    }
    Ok(parse_android_window_identity(&output.stdout))
}

fn read_window_identity_for_recovery(
    session: &super::AndroidDeviceSession,
    deadline: Instant,
) -> Result<AndroidWindowIdentitySnapshot, AppError> {
    let output = session.run_shell_locked_for_recovery_until(&["dumpsys", "window"], deadline)?;
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Ok(AndroidWindowIdentitySnapshot::unknown());
    }
    Ok(parse_android_window_identity(&output.stdout))
}

fn owner_matches(
    snapshot: &AndroidWindowIdentitySnapshot,
    expected_package: &str,
    expected_component: &str,
) -> bool {
    matches_owner(
        &snapshot.current_focus,
        expected_package,
        expected_component,
    ) && matches_owner(&snapshot.focused_app, expected_package, expected_component)
}

fn matches_owner(
    observation: &AndroidWindowOwnerObservation,
    expected_package: &str,
    expected_component: &str,
) -> bool {
    matches!(observation, AndroidWindowOwnerObservation::Observed(owner)
        if owner.package_name == expected_package && owner.component_name == expected_component)
}

fn owner_is_unknown(snapshot: &AndroidWindowIdentitySnapshot) -> bool {
    matches!(
        &snapshot.current_focus,
        AndroidWindowOwnerObservation::Unknown
            | AndroidWindowOwnerObservation::NotReported
            | AndroidWindowOwnerObservation::NoFocus
    ) || matches!(
        &snapshot.focused_app,
        AndroidWindowOwnerObservation::Unknown
            | AndroidWindowOwnerObservation::NotReported
            | AndroidWindowOwnerObservation::NoFocus
    )
}

fn ensure_not_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("Android 页面身份检查已取消。"))
    } else {
        Ok(())
    }
}
