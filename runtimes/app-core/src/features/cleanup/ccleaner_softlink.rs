use crate::cancellation::CancellationToken;
use serde::{Deserialize, Serialize};

pub const CCLEANER_SOFTLINK_MOVE_CONFIRMATION: &str = "MOVE-CLEANER-SOFTLINK";
pub const CCLEANER_SOFTLINK_UNDO_CONFIRMATION: &str = "RESTORE-CLEANER-SOFTLINK";
pub const CCLEANER_SOFTLINK_ANALYSIS_TTL_SECONDS: u64 = 300;
pub const CCLEANER_SOFTLINK_RECOMMENDATION_MIN_BYTES: u64 = 256 * 1024 * 1024;
pub const CCLEANER_SOFTLINK_RECOMMENDATION_LIMIT: usize = 24;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CcleanerSoftlinkMode {
    Junction,
    Symlink,
}

impl CcleanerSoftlinkMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Junction => "junction",
            Self::Symlink => "symlink",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Junction => "目录联接",
            Self::Symlink => "符号链接",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CcleanerSoftlinkSourceKind {
    Directory,
    File,
}

impl CcleanerSoftlinkSourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Directory => "目录",
            Self::File => "文件",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkFileIdentity {
    pub volume: u32,
    pub index: u64,
    pub size: u64,
    pub modified: u64,
    pub created: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkAnalysis {
    pub source: String,
    pub destination_root: String,
    pub target: String,
    pub source_kind: CcleanerSoftlinkSourceKind,
    pub source_size: u64,
    pub source_size_complete: bool,
    pub source_size_errors: usize,
    pub target_free_bytes: Option<u64>,
    pub permission_ok: bool,
    pub permission_text: String,
    pub mode: CcleanerSoftlinkMode,
    pub analyzed_at_unix: u64,
    pub source_identity: CcleanerSoftlinkFileIdentity,
    pub same_volume: bool,
    pub resume_in_progress: bool,
    pub resume_link_only: bool,
    pub warnings: Vec<String>,
}

impl CcleanerSoftlinkAnalysis {
    pub fn can_reuse_size_estimate(
        &self,
        source: &str,
        destination_root: &str,
        mode: CcleanerSoftlinkMode,
        current_identity: &CcleanerSoftlinkFileIdentity,
        now_unix: u64,
    ) -> bool {
        self.source_size_complete
            && self.analyzed_at_unix > 0
            && now_unix.saturating_sub(self.analyzed_at_unix)
                <= CCLEANER_SOFTLINK_ANALYSIS_TTL_SECONDS
            && normalize_windows_path(&self.source) == normalize_windows_path(source)
            && normalize_windows_path(&self.destination_root)
                == normalize_windows_path(destination_root)
            && self.mode == mode
            && self.source_identity == *current_identity
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkRecommendation {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkRecommendationScan {
    pub recommendations: Vec<CcleanerSoftlinkRecommendation>,
    pub scanned_roots: Vec<String>,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CcleanerSoftlinkOperationState {
    Moving,
    Moved,
    Undoing,
    UndoMoved,
}

impl CcleanerSoftlinkOperationState {
    pub fn is_migration_resume_state(self) -> bool {
        matches!(self, Self::Moving | Self::Moved)
    }

    pub fn is_undo_resume_state(self) -> bool {
        matches!(self, Self::Undoing | Self::UndoMoved)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkJournalEntry {
    pub source: String,
    pub target: String,
    pub mode: CcleanerSoftlinkMode,
    pub source_kind: CcleanerSoftlinkSourceKind,
    pub state: CcleanerSoftlinkOperationState,
    pub updated_at: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkHistoryRecord {
    pub source: String,
    pub target: String,
    pub mode: CcleanerSoftlinkMode,
    pub time: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CcleanerSoftlinkProgressStage {
    Validating,
    Estimating,
    Moving,
    Linking,
    Recording,
    Undoing,
    Done,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkProgress {
    pub stage: Option<CcleanerSoftlinkProgressStage>,
    pub completed_items: usize,
    pub total_items: usize,
    pub current_path: String,
    pub bytes_moved: u64,
    pub total_bytes: u64,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkOperationResult {
    pub succeeded: bool,
    pub cancelled: bool,
    pub source: String,
    pub target: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerSoftlinkRecommendationProgress {
    pub completed_roots: usize,
    pub total_roots: usize,
    pub current_path: String,
    pub message: String,
}

pub trait CcleanerSoftlinkProvider: Send + Sync {
    fn available_drive_roots(&self) -> Result<Vec<String>, String>;

    fn analyze(
        &self,
        source: &str,
        destination_root: &str,
        mode: CcleanerSoftlinkMode,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkProgress),
    ) -> Result<CcleanerSoftlinkAnalysis, String>;

    fn recommend(
        &self,
        roots: &[String],
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkRecommendationProgress),
    ) -> Result<CcleanerSoftlinkRecommendationScan, String>;

    fn migrate(
        &self,
        analysis: &CcleanerSoftlinkAnalysis,
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkProgress),
    ) -> Result<CcleanerSoftlinkOperationResult, String>;

    fn history(&self) -> Result<Vec<CcleanerSoftlinkHistoryRecord>, String>;

    fn undo(
        &self,
        record: &CcleanerSoftlinkHistoryRecord,
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkProgress),
    ) -> Result<CcleanerSoftlinkOperationResult, String>;
}

pub fn build_ccleaner_softlink_target(source: &str, destination_root: &str) -> Option<String> {
    let source = normalize_display_path(source);
    let destination = normalize_display_path(destination_root);
    if source.is_empty() || destination.is_empty() {
        return None;
    }
    let name = source.rsplit('\\').next().filter(|name| !name.is_empty())?;
    Some(format!("{}\\{}", destination.trim_end_matches('\\'), name))
}

pub fn ccleaner_softlink_paths_overlap(left: &str, right: &str) -> bool {
    let left = normalize_windows_path(left);
    let right = normalize_windows_path(right);
    left == right || left.starts_with(&(right.clone() + "\\")) || right.starts_with(&(left + "\\"))
}

pub fn validate_ccleaner_softlink_paths(
    source: &str,
    destination_root: &str,
    target: &str,
    mode: CcleanerSoftlinkMode,
    source_kind: CcleanerSoftlinkSourceKind,
) -> Result<(), String> {
    let source = normalize_display_path(source);
    let destination = normalize_display_path(destination_root);
    let target = normalize_display_path(target);
    if !is_windows_absolute_path(&source) || !is_windows_absolute_path(&destination) {
        return Err("源路径和目标目录必须是绝对 Windows 路径。".to_owned());
    }
    let expected_target = build_ccleaner_softlink_target(&source, &destination)
        .ok_or_else(|| "无法计算安全的迁移目标路径。".to_owned())?;
    if normalize_windows_path(&expected_target) != normalize_windows_path(&target) {
        return Err("迁移目标与源路径或目标目录不匹配，请重新分析。".to_owned());
    }
    let source_key = normalize_windows_path(&source);
    let destination_key = normalize_windows_path(&destination);
    let destination_is_inside_source = destination_key.starts_with(&(source_key.clone() + "\\"));
    if source_key == destination_key
        || destination_is_inside_source
        || ccleaner_softlink_paths_overlap(&source, &target)
    {
        return Err("源路径与目标路径不能相同、互相包含或重叠。".to_owned());
    }
    if mode == CcleanerSoftlinkMode::Junction
        && source_kind != CcleanerSoftlinkSourceKind::Directory
    {
        return Err("目录联接只支持文件夹，请改用符号链接。".to_owned());
    }
    Ok(())
}

pub fn authorize_ccleaner_softlink_migration(
    analysis: &CcleanerSoftlinkAnalysis,
    confirmed: bool,
    confirmation: &str,
) -> Result<(), String> {
    validate_ccleaner_softlink_paths(
        &analysis.source,
        &analysis.destination_root,
        &analysis.target,
        analysis.mode,
        analysis.source_kind,
    )?;
    if !analysis.source_size_complete {
        return Err("源内容体积统计不完整，已停止迁移。".to_owned());
    }
    if !analysis.permission_ok {
        return Err(analysis.permission_text.clone());
    }
    if !confirmed || confirmation != CCLEANER_SOFTLINK_MOVE_CONFIRMATION {
        return Err("迁移需要勾选风险确认并输入准确确认短语。".to_owned());
    }
    Ok(())
}

pub fn authorize_ccleaner_softlink_undo(
    record: &CcleanerSoftlinkHistoryRecord,
    confirmed: bool,
    confirmation: &str,
) -> Result<(), String> {
    if !confirmed || confirmation != CCLEANER_SOFTLINK_UNDO_CONFIRMATION {
        return Err("撤销迁移需要勾选确认并输入准确确认短语。".to_owned());
    }
    if !is_windows_absolute_path(&record.source) || !is_windows_absolute_path(&record.target) {
        return Err("历史记录路径无效。".to_owned());
    }
    if record.source.trim().is_empty()
        || record.target.trim().is_empty()
        || ccleaner_softlink_paths_overlap(&record.source, &record.target)
    {
        return Err("历史记录数据不完整。".to_owned());
    }
    Ok(())
}

pub fn normalize_windows_path(path: &str) -> String {
    let normalized = normalize_display_path(path).to_lowercase();
    if normalized.len() == 3 && normalized.as_bytes().get(1) == Some(&b':') {
        normalized
    } else {
        normalized.trim_end_matches('\\').to_owned()
    }
}

fn normalize_display_path(path: &str) -> String {
    let mut value = path.trim().replace('/', "\\");
    if value.starts_with("\\\\?\\UNC\\") {
        value = format!("\\\\{}", &value[8..]);
    } else if let Some(rest) = value.strip_prefix("\\\\?\\") {
        value = rest.to_owned();
    }
    while value.len() > 3 && value.ends_with('\\') {
        value.pop();
    }
    value
}

fn is_windows_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\')
        || path.starts_with("\\\\")
}

#[cfg(test)]
mod tests {
    use super::{
        authorize_ccleaner_softlink_migration, build_ccleaner_softlink_target,
        ccleaner_softlink_paths_overlap, validate_ccleaner_softlink_paths,
        CcleanerSoftlinkAnalysis, CcleanerSoftlinkFileIdentity, CcleanerSoftlinkMode,
        CcleanerSoftlinkSourceKind, CCLEANER_SOFTLINK_ANALYSIS_TTL_SECONDS,
        CCLEANER_SOFTLINK_MOVE_CONFIRMATION,
    };

    fn analysis() -> CcleanerSoftlinkAnalysis {
        CcleanerSoftlinkAnalysis {
            source: r"C:\Users\Tester\Cache".to_owned(),
            destination_root: r"D:\Data".to_owned(),
            target: r"D:\Data\Cache".to_owned(),
            source_kind: CcleanerSoftlinkSourceKind::Directory,
            source_size: 1024,
            source_size_complete: true,
            source_size_errors: 0,
            target_free_bytes: Some(4096),
            permission_ok: true,
            permission_text: "无需额外权限".to_owned(),
            mode: CcleanerSoftlinkMode::Junction,
            analyzed_at_unix: 1000,
            source_identity: CcleanerSoftlinkFileIdentity {
                volume: 1,
                index: 2,
                size: 3,
                modified: 4,
                created: 5,
            },
            same_volume: false,
            resume_in_progress: false,
            resume_link_only: false,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn target_uses_destination_root_and_source_basename() {
        assert_eq!(
            build_ccleaner_softlink_target(r"C:\Cache\Browser", r"D:\Data\"),
            Some(r"D:\Data\Browser".to_owned())
        );
        assert_eq!(build_ccleaner_softlink_target("", r"D:\Data"), None);
    }

    #[test]
    fn path_overlap_checks_component_boundaries_and_case_insensitivity() {
        assert!(ccleaner_softlink_paths_overlap(
            r"C:\Data\Cache",
            r"c:\data"
        ));
        assert!(ccleaner_softlink_paths_overlap(
            r"C:\Data",
            r"C:\data\Cache"
        ));
        assert!(!ccleaner_softlink_paths_overlap(r"C:\Data-old", r"C:\Data"));
    }

    #[test]
    fn path_contract_rejects_file_junctions_and_overlapping_targets() {
        assert!(validate_ccleaner_softlink_paths(
            r"C:\Cache\One",
            r"D:\Data",
            r"D:\Data\One",
            CcleanerSoftlinkMode::Junction,
            CcleanerSoftlinkSourceKind::Directory,
        )
        .is_ok());
        assert!(validate_ccleaner_softlink_paths(
            r"C:\Cache\One.txt",
            r"D:\Data",
            r"D:\Data\One.txt",
            CcleanerSoftlinkMode::Junction,
            CcleanerSoftlinkSourceKind::File,
        )
        .is_err());
        assert!(validate_ccleaner_softlink_paths(
            r"D:\Data\Cache\Child",
            r"D:\Data",
            r"D:\Data\Child",
            CcleanerSoftlinkMode::Symlink,
            CcleanerSoftlinkSourceKind::Directory,
        )
        .is_ok());
        assert!(validate_ccleaner_softlink_paths(
            r"C:\Data\One",
            r"C:\Data",
            r"C:\Data\One",
            CcleanerSoftlinkMode::Symlink,
            CcleanerSoftlinkSourceKind::Directory,
        )
        .is_err());
    }

    #[test]
    fn cached_estimate_requires_matching_identity_paths_mode_and_five_minute_ttl() {
        let plan = analysis();
        let id = plan.source_identity.clone();
        assert!(plan.can_reuse_size_estimate(
            &plan.source,
            &plan.destination_root,
            plan.mode,
            &id,
            1000 + CCLEANER_SOFTLINK_ANALYSIS_TTL_SECONDS
        ));
        assert!(!plan.can_reuse_size_estimate(
            &plan.source,
            &plan.destination_root,
            plan.mode,
            &id,
            1001 + CCLEANER_SOFTLINK_ANALYSIS_TTL_SECONDS
        ));
        let mut changed = id.clone();
        changed.index += 1;
        assert!(!plan.can_reuse_size_estimate(
            &plan.source,
            &plan.destination_root,
            plan.mode,
            &changed,
            1001
        ));
    }

    #[test]
    fn migration_requires_confirmation_and_complete_analysis() {
        let plan = analysis();
        assert!(authorize_ccleaner_softlink_migration(
            &plan,
            true,
            CCLEANER_SOFTLINK_MOVE_CONFIRMATION
        )
        .is_ok());
        assert!(authorize_ccleaner_softlink_migration(&plan, false, "").is_err());
        let mut incomplete = plan;
        incomplete.source_size_complete = false;
        assert!(authorize_ccleaner_softlink_migration(
            &incomplete,
            true,
            CCLEANER_SOFTLINK_MOVE_CONFIRMATION
        )
        .is_err());
    }
}
