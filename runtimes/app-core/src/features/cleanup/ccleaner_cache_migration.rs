use crate::cancellation::CancellationToken;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const CCLEANER_CACHE_MIGRATION_CONFIRMATION: &str = "MOVE-CCLEANER-CACHE";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum CcleanerCacheCandidateStatus {
    Migratable,
    AlreadyLinked,
    Incomplete,
    EstimateFailed,
}

impl CcleanerCacheCandidateStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Migratable => "可迁移",
            Self::AlreadyLinked => "已是链接",
            Self::Incomplete => "读取不完整",
            Self::EstimateFailed => "估算失败",
        }
    }

    pub fn is_migratable(self) -> bool {
        self == Self::Migratable
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCachePreset {
    pub id: String,
    pub category: String,
    pub name: String,
    pub template_path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCacheCandidate {
    pub preset_id: String,
    pub category: String,
    pub name: String,
    pub path: String,
    pub reason: String,
    pub size_bytes: u64,
    pub is_directory: bool,
    pub status: CcleanerCacheCandidateStatus,
    pub status_message: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCacheScanResult {
    pub candidates: Vec<CcleanerCacheCandidate>,
    pub summary: String,
    pub cancelled: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCacheScanProgress {
    pub completed: usize,
    pub total: usize,
    pub current_path: String,
    pub message: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCacheMigrationRequest {
    pub preset_ids: Vec<String>,
    pub destination_root: String,
    pub confirmed: bool,
    pub confirmation: String,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum CcleanerCacheMigrationStatus {
    Succeeded,
    #[default]
    Failed,
    Cancelled,
    Skipped,
}

impl CcleanerCacheMigrationStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Succeeded => "已迁移",
            Self::Failed => "失败",
            Self::Cancelled => "已暂停",
            Self::Skipped => "已跳过",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCacheMigrationItemResult {
    pub preset_id: String,
    pub name: String,
    pub source: String,
    pub target: String,
    pub status: CcleanerCacheMigrationStatus,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCacheMigrationProgress {
    pub completed: usize,
    pub total: usize,
    pub preset_id: String,
    pub current_path: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CcleanerCacheMigrationResult {
    pub items: Vec<CcleanerCacheMigrationItemResult>,
    pub summary: String,
    pub cancelled: bool,
}

pub trait CcleanerCacheMigrationProvider: Send + Sync {
    fn presets(&self) -> Vec<CcleanerCachePreset>;

    fn scan(
        &self,
        category: Option<&str>,
        min_size_bytes: u64,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerCacheScanProgress),
    ) -> Result<CcleanerCacheScanResult, String>;

    fn migrate_batch(
        &self,
        request: &CcleanerCacheMigrationRequest,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerCacheMigrationProgress),
    ) -> Result<CcleanerCacheMigrationResult, String>;
}

pub fn ccleaner_cache_presets() -> Vec<CcleanerCachePreset> {
    [
        (
            "wechat_documents",
            "聊天软件",
            "微信聊天文件",
            r"%USERPROFILE%\Documents\WeChat Files",
            "聊天文件与缓存容易持续增长",
        ),
        (
            "wxwork_documents",
            "聊天软件",
            "企业微信文件",
            r"%USERPROFILE%\Documents\WXWork",
            "企业微信文件与缓存通常占用较大",
        ),
        (
            "qq_received_files",
            "聊天软件",
            "QQ 接收文件",
            r"%USERPROFILE%\Documents\Tencent Files",
            "QQ 接收文件和缓存可迁移到数据盘",
        ),
        (
            "chrome_cache",
            "浏览器",
            "Chrome 缓存",
            r"%LOCALAPPDATA%\Google\Chrome\User Data\Default\Cache",
            "浏览器缓存可重新生成，适合迁移",
        ),
        (
            "chrome_code_cache",
            "浏览器",
            "Chrome Code Cache",
            r"%LOCALAPPDATA%\Google\Chrome\User Data\Default\Code Cache",
            "脚本缓存可重新生成",
        ),
        (
            "edge_cache",
            "浏览器",
            "Edge 缓存",
            r"%LOCALAPPDATA%\Microsoft\Edge\User Data\Default\Cache",
            "浏览器缓存可重新生成，适合迁移",
        ),
        (
            "edge_code_cache",
            "浏览器",
            "Edge Code Cache",
            r"%LOCALAPPDATA%\Microsoft\Edge\User Data\Default\Code Cache",
            "脚本缓存可重新生成",
        ),
        (
            "npm_cache",
            "开发工具",
            "npm 缓存",
            r"%APPDATA%\npm-cache",
            "包管理缓存体积较大，可重新下载",
        ),
        (
            "yarn_cache",
            "开发工具",
            "Yarn 缓存",
            r"%LOCALAPPDATA%\Yarn\Cache",
            "包管理缓存体积较大，可重新下载",
        ),
        (
            "pnpm_store",
            "开发工具",
            "pnpm Store",
            r"%LOCALAPPDATA%\pnpm\store",
            "依赖包仓库通常增长很快",
        ),
        (
            "pip_cache",
            "开发工具",
            "pip 缓存",
            r"%LOCALAPPDATA%\pip\Cache",
            "Python 包缓存可重新下载",
        ),
        (
            "uv_cache",
            "开发工具",
            "uv 缓存",
            r"%LOCALAPPDATA%\uv\cache",
            "Python 依赖缓存可迁移",
        ),
        (
            "conda_packages",
            "开发工具",
            "Conda 包缓存",
            r"%USERPROFILE%\.conda\pkgs",
            "Conda 包缓存体积通常较大",
        ),
        (
            "gradle_caches",
            "开发工具",
            "Gradle 缓存",
            r"%USERPROFILE%\.gradle\caches",
            "Gradle 依赖缓存可重新下载",
        ),
        (
            "maven_repository",
            "开发工具",
            "Maven 仓库",
            r"%USERPROFILE%\.m2\repository",
            "Maven 依赖仓库常占用大量空间",
        ),
        (
            "nuget_packages",
            "开发工具",
            "NuGet 包",
            r"%USERPROFILE%\.nuget\packages",
            "NuGet 全局包目录适合迁移",
        ),
        (
            "cargo_registry",
            "开发工具",
            "Cargo Registry",
            r"%USERPROFILE%\.cargo\registry",
            "Rust 依赖缓存可重新获取",
        ),
        (
            "huggingface_cache",
            "AI 模型",
            "HuggingFace 缓存",
            r"%USERPROFILE%\.cache\huggingface",
            "模型与数据集缓存体积通常很大",
        ),
        (
            "torch_cache",
            "AI 模型",
            "Torch 缓存",
            r"%USERPROFILE%\.cache\torch",
            "模型权重缓存适合迁移",
        ),
        (
            "docker_wsl_data",
            "容器虚拟化",
            "Docker WSL 数据",
            r"%LOCALAPPDATA%\Docker\wsl",
            "容器数据占用可能很大，迁移前请确认 Docker 已退出",
        ),
    ]
    .into_iter()
    .map(
        |(id, category, name, template_path, reason)| CcleanerCachePreset {
            id: id.to_owned(),
            category: category.to_owned(),
            name: name.to_owned(),
            template_path: template_path.to_owned(),
            reason: reason.to_owned(),
        },
    )
    .collect()
}

pub fn build_ccleaner_cache_migration_target(
    source: &str,
    destination_root: &str,
) -> Option<String> {
    let source = normalize_windows_path_display(source);
    let destination = normalize_windows_path_display(destination_root);
    if source.starts_with("\\\\.\\") || destination.starts_with("\\\\.\\") {
        return None;
    }
    if !is_windows_absolute_path(&source) || !is_windows_absolute_path(&destination) {
        return None;
    }
    if has_dot_components(&source) || has_dot_components(&destination) {
        return None;
    }

    let relative = if source.starts_with("\\\\") {
        let unc_parts = source
            .trim_start_matches('\\')
            .split('\\')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        if unc_parts.len() < 3 {
            return None;
        }
        let mut parts = vec!["_UNC".to_owned()];
        parts.extend(unc_parts.into_iter().map(str::to_owned));
        parts.join("\\")
    } else {
        let tail = source.get(3..)?.trim_start_matches('\\');
        if tail.is_empty() {
            return None;
        }
        tail.to_owned()
    };
    if relative.split('\\').any(|part| part == ".." || part == ".") {
        return None;
    }
    let target = format!("{}\\{}", destination.trim_end_matches('\\'), relative);
    let destination_key = normalize_windows_path(&destination);
    let target_key = normalize_windows_path(&target);
    is_same_or_child(&target_key, &destination_key).then_some(target)
}

pub fn validate_ccleaner_cache_migration_paths(
    source: &str,
    destination_root: &str,
    target: &str,
) -> Result<(), String> {
    let expected = build_ccleaner_cache_migration_target(source, destination_root)
        .ok_or_else(|| "无法根据源盘路径计算安全的目标目录。".to_owned())?;
    if normalize_windows_path(target) != normalize_windows_path(&expected) {
        return Err("目标路径与源路径或目标根目录不匹配，请重新扫描。".to_owned());
    }
    if windows_paths_overlap(source, target) {
        return Err("缓存源路径与目标路径不能相同、互相包含或重叠。".to_owned());
    }
    Ok(())
}

pub fn authorize_ccleaner_cache_migration(
    request: &CcleanerCacheMigrationRequest,
) -> Result<(), String> {
    if request.preset_ids.is_empty() {
        return Err("请至少选择一个可迁移缓存项。".to_owned());
    }
    if !is_windows_absolute_path(&normalize_windows_path_display(&request.destination_root)) {
        return Err("目标根目录必须是绝对 Windows 路径。".to_owned());
    }
    let destination = normalize_windows_path_display(&request.destination_root);
    if destination.starts_with("\\\\.\\") || has_dot_components(&destination) {
        return Err("目标根目录不能使用设备路径或包含 . / .. 路径段。".to_owned());
    }
    if !request.confirmed || request.confirmation != CCLEANER_CACHE_MIGRATION_CONFIRMATION {
        return Err("迁移需要确认风险并输入准确的确认短语。".to_owned());
    }
    let known_ids = ccleaner_cache_presets()
        .into_iter()
        .map(|preset| preset.id)
        .collect::<BTreeSet<_>>();
    let mut unique_ids = BTreeSet::new();
    for id in &request.preset_ids {
        if !known_ids.contains(id) {
            return Err(format!("缓存预设标识无效：{id}"));
        }
        if !unique_ids.insert(id) {
            return Err("所选缓存项包含重复预设。".to_owned());
        }
    }
    Ok(())
}

fn normalize_windows_path_display(path: &str) -> String {
    let mut value = path.trim().replace('/', "\\");
    if let Some(rest) = value.strip_prefix("\\\\?\\UNC\\") {
        value = format!("\\\\{rest}");
    } else if let Some(rest) = value.strip_prefix("\\\\?\\") {
        value = rest.to_owned();
    }
    while value.len() > 3 && value.ends_with('\\') {
        value.pop();
    }
    value
}

fn normalize_windows_path(path: &str) -> String {
    let normalized = normalize_windows_path_display(path).to_lowercase();
    if normalized.len() == 3 && normalized.as_bytes().get(1) == Some(&b':') {
        normalized
    } else {
        normalized.trim_end_matches('\\').to_owned()
    }
}

fn is_windows_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\')
        || path.starts_with("\\\\")
}

fn has_dot_components(path: &str) -> bool {
    path.split('\\').any(|part| part == "." || part == "..")
}

fn is_same_or_child(path: &str, root: &str) -> bool {
    let root = root.trim_end_matches('\\');
    path == root || path.starts_with(&(root.to_owned() + "\\"))
}

fn windows_paths_overlap(left: &str, right: &str) -> bool {
    let left = normalize_windows_path(left);
    let right = normalize_windows_path(right);
    is_same_or_child(&left, &right) || is_same_or_child(&right, &left)
}

#[cfg(test)]
mod tests {
    use super::{
        authorize_ccleaner_cache_migration, build_ccleaner_cache_migration_target,
        ccleaner_cache_presets, validate_ccleaner_cache_migration_paths,
        CcleanerCacheMigrationRequest, CCLEANER_CACHE_MIGRATION_CONFIRMATION,
    };

    #[test]
    fn catalog_matches_legacy_twenty_presets_and_categories() {
        let presets = ccleaner_cache_presets();
        assert_eq!(presets.len(), 20);
        assert_eq!(presets[0].name, "微信聊天文件");
        assert_eq!(presets[19].name, "Docker WSL 数据");
        let categories = presets
            .iter()
            .map(|preset| preset.category.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(categories.len(), 5);
    }

    #[test]
    fn mirrors_drive_and_unc_paths_beneath_destination_root() {
        assert_eq!(
            build_ccleaner_cache_migration_target(
                r"C:\Users\Alice\AppData\Local\Chrome\Cache",
                r"D:\CacheStore",
            ),
            Some(r"D:\CacheStore\Users\Alice\AppData\Local\Chrome\Cache".to_owned())
        );
        assert_eq!(
            build_ccleaner_cache_migration_target(r"\\server\share\Cache", r"D:\Data"),
            Some(r"D:\Data\_UNC\server\share\Cache".to_owned())
        );
        assert_eq!(
            build_ccleaner_cache_migration_target(r"\\server\share", r"D:\Data"),
            None
        );
        assert_eq!(
            build_ccleaner_cache_migration_target(r"C:\", r"D:\Data"),
            None
        );
        assert_eq!(
            build_ccleaner_cache_migration_target(r"C:\Cache\..\Data", r"D:\Data"),
            None
        );
        assert_eq!(
            build_ccleaner_cache_migration_target(r"C:\Cache", r"D:\Data\..\Outside"),
            None
        );
        assert_eq!(
            build_ccleaner_cache_migration_target(r"C:\Cache", r"\\.\D:\Data"),
            None
        );
    }

    #[test]
    fn rejects_overlapping_source_and_target() {
        assert!(validate_ccleaner_cache_migration_paths(
            r"C:\Cache\One",
            r"C:\Cache\One\Dest",
            r"C:\Cache\One\Dest\Cache\One",
        )
        .is_err());
        assert!(validate_ccleaner_cache_migration_paths(
            r"C:\Cache\One",
            r"D:\Data",
            r"D:\Data\Cache\One",
        )
        .is_ok());
    }

    #[test]
    fn migration_authorization_rejects_unknown_or_repeated_presets() {
        let request = |preset_ids: Vec<&str>| CcleanerCacheMigrationRequest {
            preset_ids: preset_ids.into_iter().map(str::to_owned).collect(),
            destination_root: r"D:\Data".to_owned(),
            confirmed: true,
            confirmation: CCLEANER_CACHE_MIGRATION_CONFIRMATION.to_owned(),
        };
        assert!(authorize_ccleaner_cache_migration(&request(vec!["chrome_cache"])).is_ok());
        assert!(authorize_ccleaner_cache_migration(&request(vec!["unknown"])).is_err());
        assert!(
            authorize_ccleaner_cache_migration(&request(vec!["chrome_cache", "chrome_cache"]))
                .is_err()
        );
    }
}
