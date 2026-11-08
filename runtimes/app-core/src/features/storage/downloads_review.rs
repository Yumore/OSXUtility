use crate::cancellation::CancellationToken;

pub const DOWNLOADS_TRASH_CONFIRMATION: &str = "TRASH-SELECTED-DOWNLOADS";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DownloadKind {
    Installer,
    Archive,
    DiskImage,
    Other,
}

impl DownloadKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Installer => "installer",
            Self::Archive => "archive",
            Self::DiskImage => "diskImage",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadEntry {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub modified_unix_ms: u64,
    pub kind: DownloadKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DownloadsScanResult {
    pub scan_id: String,
    pub directory: String,
    pub files: Vec<DownloadEntry>,
    pub skipped: usize,
    pub limited: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DownloadsTrashResult {
    pub trashed_ids: Vec<String>,
    pub skipped_ids: Vec<String>,
    pub recovery_paths: Vec<String>,
}

pub trait DownloadsReviewProvider: Send + Sync {
    fn scan(&self, cancellation: &CancellationToken) -> Result<DownloadsScanResult, String>;
    fn trash_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        confirmation: &str,
    ) -> Result<DownloadsTrashResult, String>;
    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String>;
}

pub fn classify_download(name: &str) -> DownloadKind {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(
        extension.as_str(),
        "exe"
            | "msi"
            | "msix"
            | "msixbundle"
            | "appx"
            | "appxbundle"
            | "pkg"
            | "deb"
            | "rpm"
            | "appimage"
    ) {
        DownloadKind::Installer
    } else if matches!(
        extension.as_str(),
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "tgz" | "tbz2"
    ) {
        DownloadKind::Archive
    } else if matches!(extension.as_str(), "iso" | "dmg" | "img") {
        DownloadKind::DiskImage
    } else {
        DownloadKind::Other
    }
}

pub fn is_incomplete_download(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || [
            ".crdownload",
            ".part",
            ".partial",
            ".download",
            ".tmp",
            ".temp",
        ]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

pub fn validate_download_trash_request(
    scan_id: &str,
    ids: &[String],
    confirmation: &str,
) -> Result<(), String> {
    if scan_id.is_empty() {
        return Err("下载目录扫描会话无效。".to_owned());
    }
    if confirmation != DOWNLOADS_TRASH_CONFIRMATION {
        return Err("下载文件回收确认短语不匹配。".to_owned());
    }
    if ids.is_empty() || ids.len() > 10_000 || ids.iter().any(|id| id.is_empty()) {
        return Err("下载文件选择无效。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        classify_download, is_incomplete_download, validate_download_trash_request, DownloadKind,
        DOWNLOADS_TRASH_CONFIRMATION,
    };

    #[test]
    fn classifies_downloads_using_the_kudu_extension_contract() {
        assert_eq!(classify_download("setup.MSI"), DownloadKind::Installer);
        assert_eq!(classify_download("archive.tbz2"), DownloadKind::Archive);
        assert_eq!(classify_download("disk.iso"), DownloadKind::DiskImage);
        assert_eq!(classify_download("readme.pdf"), DownloadKind::Other);
        assert_eq!(classify_download("no-extension"), DownloadKind::Other);
    }

    #[test]
    fn skips_hidden_and_partial_download_names() {
        for name in [
            ".hidden",
            "file.crdownload",
            "file.PART",
            "file.partial",
            "file.download",
            "file.tmp",
            "file.temp",
        ] {
            assert!(is_incomplete_download(name), "{name}");
        }
        assert!(!is_incomplete_download("final.tmpx"));
        assert!(!is_incomplete_download("document.pdf"));
    }

    #[test]
    fn trash_requires_session_ids_bounded_selection_and_exact_phrase() {
        let ids = vec!["opaque-id".to_owned()];
        assert!(
            validate_download_trash_request("scan", &ids, DOWNLOADS_TRASH_CONFIRMATION).is_ok()
        );
        assert!(validate_download_trash_request("scan", &ids, "").is_err());
        assert!(validate_download_trash_request("", &ids, DOWNLOADS_TRASH_CONFIRMATION).is_err());
        assert!(validate_download_trash_request(
            "scan",
            &vec!["id".to_owned(); 10_001],
            DOWNLOADS_TRASH_CONFIRMATION
        )
        .is_err());
    }
}
