use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiskRepairTool {
    Sfc,
    Dism,
    Chkdsk,
}

impl DiskRepairTool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sfc => "SFC",
            Self::Dism => "DISM",
            Self::Chkdsk => "CHKDSK",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskRepairProgress {
    pub tool: DiskRepairTool,
    pub percent: i16,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskRepairResult {
    pub tool: DiskRepairTool,
    pub success: bool,
    pub exit_code: Option<i32>,
    pub summary: String,
    pub log: String,
    pub requires_reboot: bool,
    pub needs_admin: bool,
}

pub trait KuduDiskRepairProvider: Send + Sync {
    fn run(
        &self,
        tool: DiskRepairTool,
        progress: &dyn Fn(DiskRepairProgress),
    ) -> Result<DiskRepairResult, String>;
}

pub fn is_successful_exit(tool: DiskRepairTool, code: Option<i32>) -> bool {
    matches!(
        (tool, code),
        (DiskRepairTool::Chkdsk, Some(0..=2))
            | (DiskRepairTool::Sfc | DiskRepairTool::Dism, Some(0))
    )
}

pub fn progress_percent(tool: DiskRepairTool, line: &str) -> Option<i16> {
    let normalized = line.replace('\r', " ");
    let lower = normalized.to_ascii_lowercase();
    let mut candidates = Vec::new();
    let bytes = lower.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        let integer_end = index;
        if index < bytes.len() && bytes[index] == b'.' {
            index += 1;
            while index < bytes.len() && bytes[index].is_ascii_digit() {
                index += 1;
            }
        }
        let number = lower[start..index].parse::<f32>().ok();
        let suffix = lower[index..].trim_start();
        if suffix.starts_with('%')
            || (tool == DiskRepairTool::Chkdsk && suffix.starts_with("percent"))
        {
            if let Some(number) = number {
                candidates.push(number.round().clamp(0.0, 100.0) as i16);
            }
        }
        index = index.max(integer_end);
    }
    candidates.into_iter().max()
}

pub fn summarize(tool: DiskRepairTool, code: Option<i32>, log: &str) -> (bool, String) {
    let success = is_successful_exit(tool, code);
    let lower = log.to_ascii_lowercase();
    let summary = match tool {
        DiskRepairTool::Sfc if lower.contains("did not find any integrity violations") => {
            "No integrity violations found — your system files are healthy.".to_owned()
        }
        DiskRepairTool::Sfc if lower.contains("successfully repaired") => {
            "Windows found and repaired corrupted system files.".to_owned()
        }
        DiskRepairTool::Sfc if lower.contains("found corrupt files but was unable to fix") => {
            "Corrupted files were found but could not be repaired. Try running DISM first, then SFC again.".to_owned()
        }
        DiskRepairTool::Dism if lower.contains("the restore operation completed successfully") => {
            "DISM successfully repaired the Windows component store.".to_owned()
        }
        DiskRepairTool::Dism if lower.contains("no component store corruption detected") => {
            "No component store corruption detected — image is healthy.".to_owned()
        }
        DiskRepairTool::Chkdsk
            if lower.contains("windows has scanned the file system and found no problems") =>
        {
            "No file system errors found — disk is healthy.".to_owned()
        }
        DiskRepairTool::Chkdsk
            if lower.contains("windows has made corrections to the file system") =>
        {
            "File system errors were found and repaired.".to_owned()
        }
        DiskRepairTool::Chkdsk if lower.contains("no further action is required") => {
            "CHKDSK completed — no further action required.".to_owned()
        }
        DiskRepairTool::Chkdsk if code == Some(1) => {
            "Errors were found and fixed successfully.".to_owned()
        }
        DiskRepairTool::Chkdsk if code == Some(2) => "CHKDSK completed disk cleanup.".to_owned(),
        _ if success => format!("{} completed successfully.", tool.label()),
        _ => format!("{} exited with code {:?}. Check the log for details.", tool.label(), code),
    };
    (success, summary)
}

pub fn requires_reboot(tool: DiskRepairTool, log: &str) -> bool {
    let lower = log.to_ascii_lowercase();
    match tool {
        DiskRepairTool::Sfc => {
            lower.contains("pending system repair")
                || lower.contains("restart your computer")
                || (lower.contains("reboot") && lower.contains("required"))
        }
        DiskRepairTool::Dism => {
            lower.contains("restart your computer")
                || (lower.contains("reboot") && lower.contains("required"))
                || lower.contains("pending reboot")
        }
        DiskRepairTool::Chkdsk => {
            lower.contains("restart your computer")
                || (lower.contains("schedule")
                    && lower.contains("check")
                    && lower.contains("restart"))
                || (lower.contains("cannot run") && lower.contains("volume is in use"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chkdsk_accepts_only_documented_success_exit_codes() {
        assert!(is_successful_exit(DiskRepairTool::Chkdsk, Some(0)));
        assert!(is_successful_exit(DiskRepairTool::Chkdsk, Some(1)));
        assert!(is_successful_exit(DiskRepairTool::Chkdsk, Some(2)));
        assert!(!is_successful_exit(DiskRepairTool::Chkdsk, Some(3)));
        assert!(!is_successful_exit(DiskRepairTool::Chkdsk, None));
        assert!(!is_successful_exit(DiskRepairTool::Sfc, Some(1)));
    }

    #[test]
    fn parses_sfc_dism_and_chkdsk_progress_without_exceeding_bounds() {
        assert_eq!(
            progress_percent(DiskRepairTool::Sfc, "Verification 42% complete"),
            Some(42)
        );
        assert_eq!(
            progress_percent(DiskRepairTool::Dism, "[== 10.5% ]"),
            Some(11)
        );
        assert_eq!(
            progress_percent(DiskRepairTool::Chkdsk, "Stage 1: 7 percent complete"),
            Some(7)
        );
        assert_eq!(
            progress_percent(DiskRepairTool::Sfc, "105% complete"),
            Some(100)
        );
        assert_eq!(
            progress_percent(DiskRepairTool::Dism, "no progress here"),
            None
        );
    }

    #[test]
    fn summaries_and_reboot_hints_match_legacy_phrases() {
        let (ok, summary) = summarize(
            DiskRepairTool::Sfc,
            Some(0),
            "Windows Resource Protection did not find any integrity violations.",
        );
        assert!(ok);
        assert!(summary.contains("healthy"));
        assert!(requires_reboot(
            DiskRepairTool::Sfc,
            "A pending system repair requires restart"
        ));
        assert!(requires_reboot(
            DiskRepairTool::Dism,
            "Restart your computer"
        ));
        assert!(requires_reboot(
            DiskRepairTool::Chkdsk,
            "Cannot run because volume is in use; schedule check at restart"
        ));
    }
}
