use std::path::Path;

use super::CancellationToken;

#[path = "apple_archive/entry.rs"]
mod entry;
#[cfg(target_os = "macos")]
#[path = "apple_archive/native.rs"]
mod native;
#[path = "apple_archive/plan.rs"]
mod plan;

pub(super) use plan::Plan;

pub(super) fn preview(
    source: &Path,
    cancel: Option<&CancellationToken>,
) -> Result<(Plan, Vec<String>, u64), String> {
    #[cfg(target_os = "macos")]
    {
        let plan = native::preview(source, cancel)?;
        let entries = plan
            .entries
            .iter()
            .map(|entry| {
                if entry.directory {
                    format!("{}/", entry.path.display())
                } else {
                    entry.path.display().to_string()
                }
            })
            .collect();
        let declared_bytes = plan.declared_bytes;
        Ok((plan, entries, declared_bytes))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (source, cancel);
        Err("Apple Archive extraction is available only on macOS.".to_owned())
    }
}

pub(super) fn extract(
    source: &Path,
    output: &Path,
    expected: &Plan,
    progress: &mut super::ProgressTracker,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        native::extract(source, output, expected, progress)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (source, output, expected, progress);
        Err("Apple Archive extraction is available only on macOS.".to_owned())
    }
}
