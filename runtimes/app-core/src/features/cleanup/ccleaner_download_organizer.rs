use crate::cancellation::CancellationToken;
use std::cmp::Ordering;

pub const CCLEANER_DOWNLOAD_MAX_RESULTS: usize = 500;
pub const CCLEANER_DOWNLOAD_MAX_SELECTION: usize = 500;
pub const CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION: &str = "RECYCLE SELECTED DOWNLOADS";
pub const CCLEANER_DOWNLOAD_PERMANENT_CONFIRMATION: &str = "PERMANENTLY DELETE SELECTED DOWNLOADS";

/// Category rules and action flow verified against the frozen C Cleaner Plus source:
/// `scripts/cCleanerPlus/upstream/main.py` (`DOWNLOAD_EXT_CATEGORIES`,
/// `default_download_dirs`, `classify_download_item`, `scan_download_candidates`,
/// the download page controls, `_start_download_scan`, `_finish_download_scan`,
/// `_start_download_delete`, `_start_toolbox_delete`, `delete_toolbox_paths`,
/// `delete_path`, and `is_protected_system_path`). The source scans only the immediate
/// children of selected roots and offers recycle-bin or permanent deletion; it does not
/// move files into category folders.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadDeleteMode {
    Recycle,
    Permanent,
}

impl DownloadDeleteMode {
    pub const fn confirmation(self) -> &'static str {
        match self {
            Self::Recycle => CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION,
            Self::Permanent => CCLEANER_DOWNLOAD_PERMANENT_CONFIRMATION,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadCategory {
    Installer,
    Archive,
    Document,
    Image,
    Video,
    Audio,
    Temporary,
    Folder,
    Other,
}

impl DownloadCategory {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Installer => "安装包",
            Self::Archive => "压缩包",
            Self::Document => "文档",
            Self::Image => "图片",
            Self::Video => "视频",
            Self::Audio => "音频",
            Self::Temporary => "临时下载",
            Self::Folder => "文件夹",
            Self::Other => "其他文件",
        }
    }

    pub const fn recommendation_priority(self) -> u8 {
        match self {
            Self::Installer | Self::Archive | Self::Temporary => 0,
            _ => 1,
        }
    }

    pub fn from_extension(extension: &str) -> Self {
        match extension.to_ascii_lowercase().as_str() {
            ".exe" | ".msi" | ".msix" | ".msixbundle" | ".appx" | ".appxbundle" => Self::Installer,
            ".zip" | ".7z" | ".rar" | ".tar" | ".gz" | ".bz2" | ".xz" | ".iso" => Self::Archive,
            ".pdf" | ".doc" | ".docx" | ".xls" | ".xlsx" | ".ppt" | ".pptx" | ".txt" | ".md" => {
                Self::Document
            }
            ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".bmp" | ".heic" | ".svg" => Self::Image,
            ".mp4" | ".mkv" | ".mov" | ".avi" | ".wmv" | ".flv" | ".webm" => Self::Video,
            ".mp3" | ".wav" | ".flac" | ".aac" | ".m4a" | ".ogg" => Self::Audio,
            ".crdownload" | ".part" | ".tmp" | ".download" => Self::Temporary,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadItemKind {
    File,
    Directory,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DownloadSortOrder {
    #[default]
    Recommended,
    Category,
    Size,
    Age,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadScanOptions {
    pub min_size_bytes: u64,
    pub min_age_days: u32,
    pub include_directories: bool,
    /// Zero means unlimited, matching `scan_download_candidates`.
    pub limit: usize,
}

impl Default for DownloadScanOptions {
    fn default() -> Self {
        Self {
            min_size_bytes: 20 * 1024 * 1024,
            min_age_days: 0,
            include_directories: true,
            limit: CCLEANER_DOWNLOAD_MAX_RESULTS,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadCandidate {
    pub id: String,
    pub root: String,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_unix_secs: u64,
    pub modified_text: String,
    pub age_days: u32,
    pub kind: DownloadItemKind,
    pub category: DownloadCategory,
    pub suggestion: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadScanProgress {
    pub current_root: String,
    pub scanned_entries: usize,
    pub candidates_found: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadScanIssue {
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadScanResult {
    pub scan_id: String,
    pub roots: Vec<String>,
    pub candidates: Vec<DownloadCandidate>,
    pub scanned_entries: usize,
    pub skipped_entries: usize,
    pub total_bytes: u64,
    pub errors: Vec<DownloadScanIssue>,
    pub errors_truncated: usize,
    pub limited: bool,
    pub cancelled: bool,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadDeleteProgress {
    pub completed: usize,
    pub total: usize,
    pub current_path: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DownloadDeleteResult {
    pub recycled_ids: Vec<String>,
    pub permanently_deleted_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

pub trait CCleanerDownloadOrganizerProvider: Send + Sync {
    fn default_roots(&self) -> Vec<String>;

    fn scan(
        &self,
        roots: &[String],
        options: &DownloadScanOptions,
        cancellation: &CancellationToken,
        progress: &dyn Fn(DownloadScanProgress),
    ) -> Result<DownloadScanResult, String>;

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: DownloadDeleteMode,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(DownloadDeleteProgress),
    ) -> Result<DownloadDeleteResult, String>;

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String>;
}

pub fn classify_download(name: &str, kind: DownloadItemKind) -> DownloadCategory {
    if kind == DownloadItemKind::Directory {
        return DownloadCategory::Folder;
    }
    let extension = name
        .rsplit_once('.')
        .filter(|(stem, extension)| !stem.is_empty() && !extension.is_empty())
        .map(|(_, extension)| format!(".{extension}"))
        .unwrap_or_default();
    DownloadCategory::from_extension(&extension)
}

pub fn download_suggestion(
    category: DownloadCategory,
    kind: DownloadItemKind,
    size_bytes: u64,
    age_days: u32,
) -> String {
    let mut suggestions = Vec::new();
    if matches!(
        category,
        DownloadCategory::Installer | DownloadCategory::Archive | DownloadCategory::Temporary
    ) {
        suggestions.push("常见下载残留");
    }
    if age_days >= 180 {
        suggestions.push("超过 180 天未修改");
    } else if age_days >= 90 {
        suggestions.push("超过 90 天未修改");
    }
    if size_bytes >= 1024 * 1024 * 1024 {
        suggestions.push("体积超过 1 GB");
    } else if size_bytes >= 300 * 1024 * 1024 {
        suggestions.push("体积较大");
    }
    if kind == DownloadItemKind::Directory {
        suggestions.push("目录占用需确认内容");
    }
    if suggestions.is_empty() {
        "建议人工确认".to_owned()
    } else {
        suggestions.join("；")
    }
}

pub fn sort_download_candidates(candidates: &mut [DownloadCandidate], order: DownloadSortOrder) {
    candidates.sort_by(|left, right| compare_download_candidates(left, right, order));
}

fn compare_download_candidates(
    left: &DownloadCandidate,
    right: &DownloadCandidate,
    order: DownloadSortOrder,
) -> Ordering {
    match order {
        DownloadSortOrder::Recommended => left
            .category
            .recommendation_priority()
            .cmp(&right.category.recommendation_priority())
            .then_with(|| right.size_bytes.cmp(&left.size_bytes))
            .then_with(|| right.age_days.cmp(&left.age_days)),
        DownloadSortOrder::Category => left
            .category
            .label()
            .cmp(right.category.label())
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase())),
        DownloadSortOrder::Size => right
            .size_bytes
            .cmp(&left.size_bytes)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase())),
        DownloadSortOrder::Age => right
            .age_days
            .cmp(&left.age_days)
            .then_with(|| right.size_bytes.cmp(&left.size_bytes)),
    }
}

pub fn validate_download_delete_request(
    scan_id: &str,
    ids: &[String],
    mode: DownloadDeleteMode,
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.trim().is_empty() {
        return Err("下载整理扫描会话无效。".to_owned());
    }
    if confirmation != mode.confirmation() {
        return Err("下载清理确认短语不匹配。".to_owned());
    }
    if ids.is_empty()
        || ids.len() > CCLEANER_DOWNLOAD_MAX_SELECTION
        || ids.iter().any(|id| id.trim().is_empty())
    {
        return Err("下载项目选择无效。".to_owned());
    }
    let unique = ids.iter().collect::<std::collections::HashSet<_>>();
    if unique.len() != ids.len() {
        return Err("下载项目选择包含重复项。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        classify_download, download_suggestion, sort_download_candidates,
        validate_download_delete_request, DownloadCandidate, DownloadCategory, DownloadDeleteMode,
        DownloadItemKind, DownloadScanOptions, DownloadSortOrder, CCLEANER_DOWNLOAD_MAX_SELECTION,
        CCLEANER_DOWNLOAD_PERMANENT_CONFIRMATION, CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION,
    };

    fn candidate(
        name: &str,
        category: DownloadCategory,
        size_bytes: u64,
        age_days: u32,
    ) -> DownloadCandidate {
        DownloadCandidate {
            id: name.to_owned(),
            root: String::from("C:\\Downloads"),
            name: name.to_owned(),
            path: format!("C:\\Downloads\\{name}"),
            size_bytes,
            modified_unix_secs: 0,
            modified_text: String::new(),
            age_days,
            kind: DownloadItemKind::File,
            category,
            suggestion: String::new(),
        }
    }

    #[test]
    fn classifies_each_frozen_extension_group_and_directories() {
        for name in [
            "x.exe",
            "x.msi",
            "x.msix",
            "x.msixbundle",
            "x.appx",
            "x.appxbundle",
        ] {
            assert_eq!(
                classify_download(name, DownloadItemKind::File),
                DownloadCategory::Installer
            );
        }
        for name in [
            "x.zip", "x.7z", "x.rar", "x.tar", "x.gz", "x.bz2", "x.xz", "x.iso",
        ] {
            assert_eq!(
                classify_download(name, DownloadItemKind::File),
                DownloadCategory::Archive
            );
        }
        for name in [
            "x.pdf", "x.doc", "x.docx", "x.xls", "x.xlsx", "x.ppt", "x.pptx", "x.txt", "x.md",
        ] {
            assert_eq!(
                classify_download(name, DownloadItemKind::File),
                DownloadCategory::Document
            );
        }
        for name in [
            "x.jpg", "x.jpeg", "x.png", "x.gif", "x.webp", "x.bmp", "x.heic", "x.svg",
        ] {
            assert_eq!(
                classify_download(name, DownloadItemKind::File),
                DownloadCategory::Image
            );
        }
        for name in [
            "x.mp4", "x.mkv", "x.mov", "x.avi", "x.wmv", "x.flv", "x.webm",
        ] {
            assert_eq!(
                classify_download(name, DownloadItemKind::File),
                DownloadCategory::Video
            );
        }
        for name in ["x.mp3", "x.wav", "x.flac", "x.aac", "x.m4a", "x.ogg"] {
            assert_eq!(
                classify_download(name, DownloadItemKind::File),
                DownloadCategory::Audio
            );
        }
        for name in ["x.crdownload", "x.part", "x.tmp", "x.download"] {
            assert_eq!(
                classify_download(name, DownloadItemKind::File),
                DownloadCategory::Temporary
            );
        }
        assert_eq!(
            classify_download("x.unknown", DownloadItemKind::File),
            DownloadCategory::Other
        );
        assert_eq!(
            classify_download(".tmp", DownloadItemKind::File),
            DownloadCategory::Other
        );
        assert_eq!(
            classify_download("partial.tmp", DownloadItemKind::File),
            DownloadCategory::Temporary
        );
        assert_eq!(
            classify_download("folder.zip", DownloadItemKind::Directory),
            DownloadCategory::Folder
        );
    }

    #[test]
    fn suggestions_match_source_age_size_and_directory_thresholds() {
        assert_eq!(
            download_suggestion(DownloadCategory::Installer, DownloadItemKind::File, 0, 90),
            "常见下载残留；超过 90 天未修改"
        );
        assert_eq!(
            download_suggestion(
                DownloadCategory::Document,
                DownloadItemKind::File,
                300 * 1024 * 1024,
                180
            ),
            "超过 180 天未修改；体积较大"
        );
        assert_eq!(
            download_suggestion(
                DownloadCategory::Folder,
                DownloadItemKind::Directory,
                1024 * 1024 * 1024,
                1
            ),
            "体积超过 1 GB；目录占用需确认内容"
        );
        assert_eq!(
            download_suggestion(DownloadCategory::Other, DownloadItemKind::File, 1, 0),
            "建议人工确认"
        );
    }

    #[test]
    fn recommended_sort_prioritizes_cleanup_types_then_size_then_age() {
        let mut rows = vec![
            candidate("old.pdf", DownloadCategory::Document, 500, 200),
            candidate("small.exe", DownloadCategory::Installer, 1, 1),
            candidate("big.zip", DownloadCategory::Archive, 100, 1),
            candidate("older.tmp", DownloadCategory::Temporary, 100, 10),
            candidate("biggest.pdf", DownloadCategory::Document, 1000, 1),
        ];
        sort_download_candidates(&mut rows, DownloadSortOrder::Recommended);
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            [
                "older.tmp",
                "big.zip",
                "small.exe",
                "biggest.pdf",
                "old.pdf"
            ]
        );
        sort_download_candidates(&mut rows, DownloadSortOrder::Age);
        assert_eq!(rows[0].name, "old.pdf");
        assert!(rows
            .windows(2)
            .all(|pair| pair[0].age_days >= pair[1].age_days));
        sort_download_candidates(&mut rows, DownloadSortOrder::Size);
        assert_eq!(rows[0].name, "biggest.pdf");
        assert!(rows
            .windows(2)
            .all(|pair| pair[0].size_bytes >= pair[1].size_bytes));
        sort_download_candidates(&mut rows, DownloadSortOrder::Category);
        assert!(rows
            .windows(2)
            .all(|pair| pair[0].category.label() <= pair[1].category.label()));
    }

    #[test]
    fn scan_defaults_match_the_toolbox_controls() {
        let options = DownloadScanOptions::default();
        assert_eq!(options.min_size_bytes, 20 * 1024 * 1024);
        assert_eq!(options.min_age_days, 0);
        assert!(options.include_directories);
        assert_eq!(options.limit, 500);
    }

    #[test]
    fn delete_requires_mode_specific_confirmation_and_bounded_unique_ids() {
        let ids = vec!["file-1".to_owned()];
        assert!(validate_download_delete_request(
            "scan",
            &ids,
            DownloadDeleteMode::Recycle,
            CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION
        )
        .is_ok());
        assert!(validate_download_delete_request(
            "scan",
            &ids,
            DownloadDeleteMode::Permanent,
            CCLEANER_DOWNLOAD_PERMANENT_CONFIRMATION
        )
        .is_ok());
        assert!(validate_download_delete_request(
            "scan",
            &ids,
            DownloadDeleteMode::Permanent,
            CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_download_delete_request(
            "",
            &ids,
            DownloadDeleteMode::Recycle,
            CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_download_delete_request(
            "scan",
            &vec!["x".to_owned(); CCLEANER_DOWNLOAD_MAX_SELECTION + 1],
            DownloadDeleteMode::Recycle,
            CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION
        )
        .is_err());
        assert!(validate_download_delete_request(
            "scan",
            &["x".to_owned(), "x".to_owned()],
            DownloadDeleteMode::Recycle,
            CCLEANER_DOWNLOAD_RECYCLE_CONFIRMATION
        )
        .is_err());
    }
}
