use app_core::android_adaptation::{
    validate_android_recipe_draft, AndroidExplorationReport, AndroidRecipeDiagnosticSeverity,
    AndroidRecipeDraft, ANDROID_CLEANAD_SOURCE_REVISION, ANDROID_RECIPE_DRAFT_SCHEMA_VERSION,
};
use app_core::error::AppError;
use app_core::operation_id::OperationId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const ANDROID_ADAPTATION_DRAFT_ENVELOPE_SCHEMA_VERSION: u32 = 1;
const MAX_DRAFT_ENVELOPE_BYTES: usize = 1024 * 1024;
const MAX_DRAFT_FILES: usize = 20_000;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidAdaptationDraftEnvelope {
    pub schema_version: u32,
    pub report: AndroidExplorationReport,
    pub draft: AndroidRecipeDraft,
}

impl AndroidAdaptationDraftEnvelope {
    pub fn new(
        report: AndroidExplorationReport,
        draft: AndroidRecipeDraft,
    ) -> Result<Self, AppError> {
        let envelope = Self {
            schema_version: ANDROID_ADAPTATION_DRAFT_ENVELOPE_SCHEMA_VERSION,
            report,
            draft,
        };
        envelope.validate()?;
        Ok(envelope)
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.schema_version != ANDROID_ADAPTATION_DRAFT_ENVELOPE_SCHEMA_VERSION {
            return Err(AppError::new("Android 机型草稿信封版本无效。"));
        }
        self.report
            .validate()
            .map_err(|message| AppError::new(message).at_stage("检查机型探路报告"))?;
        if self.draft.executable
            || self.draft.schema_version != ANDROID_RECIPE_DRAFT_SCHEMA_VERSION
            || self.draft.source_revision != ANDROID_CLEANAD_SOURCE_REVISION
        {
            return Err(AppError::new(
                "Android 机型草稿必须绑定当前上游版本且保持不可执行。",
            ));
        }
        let diagnostics = validate_android_recipe_draft(&self.report, &self.draft);
        if diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == AndroidRecipeDiagnosticSeverity::Error)
        {
            return Err(AppError::new(
                "Android 机型草稿自检失败；未保存或返回草稿。",
            ));
        }
        let bytes =
            serde_json::to_vec(self).map_err(|_| AppError::new("Android 机型草稿无法编码。"))?;
        if bytes.len() > MAX_DRAFT_ENVELOPE_BYTES {
            return Err(AppError::new("Android 机型草稿超过 1 MiB 限制。"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidAdaptationDraftSummary {
    pub draft_id: String,
    pub brand_family: String,
    pub model: String,
    pub android_release: String,
    pub source_revision: String,
    pub created_at_unix_ms: u64,
    pub step_count: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsAndroidAdaptationDraftStore;

impl WindowsAndroidAdaptationDraftStore {
    /// Persists a validated, non-executable draft without storing a serial or raw UI hierarchy.
    /// Existing draft IDs are never overwritten; create a new exploration snapshot to save again.
    pub fn create(
        &self,
        report: AndroidExplorationReport,
        draft: AndroidRecipeDraft,
    ) -> Result<AndroidAdaptationDraftSummary, AppError> {
        let envelope = AndroidAdaptationDraftEnvelope::new(report, draft)?;
        let root = android_adaptation_drafts_directory()?;
        ensure_path_safe(&root)?;
        std::fs::create_dir_all(&root)
            .map_err(|_| AppError::new("创建 Android 机型草稿目录失败。"))?;
        ensure_path_safe(&root)?;

        let stage = root.join(format!(".stage-{}", OperationId::new()));
        std::fs::create_dir(&stage)
            .map_err(|_| AppError::new("创建 Android 机型草稿暂存目录失败。"))?;
        let result = write_envelope(&stage.join("draft.json"), &envelope).and_then(|()| {
            ensure_path_safe(&stage)?;
            let destination = root.join(&envelope.draft.draft_id);
            ensure_path_safe(&destination)?;
            if destination.exists() {
                return Err(AppError::new(
                    "同 ID 的 Android 机型草稿已存在；未覆盖原草稿。",
                ));
            }
            std::fs::rename(&stage, &destination)
                .map_err(|_| AppError::new("提交 Android 机型草稿失败；未覆盖现有草稿。"))?;
            ensure_path_safe(&destination)?;
            Ok(summary(&envelope))
        });
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&stage);
        }
        result
    }

    pub fn inspect(&self, draft_id: &str) -> Result<AndroidAdaptationDraftEnvelope, AppError> {
        validate_draft_id(draft_id)?;
        let root = android_adaptation_drafts_directory()?;
        let directory = root.join(draft_id);
        ensure_path_safe(&directory)?;
        let path = directory.join("draft.json");
        ensure_path_safe(&path)?;
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|_| AppError::new("读取 Android 机型草稿失败。"))?;
        if !metadata.file_type().is_file() || metadata.len() > MAX_DRAFT_ENVELOPE_BYTES as u64 {
            return Err(AppError::new("Android 机型草稿不是有效的普通文件。"));
        }
        let bytes =
            std::fs::read(&path).map_err(|_| AppError::new("读取 Android 机型草稿失败。"))?;
        let envelope: AndroidAdaptationDraftEnvelope = serde_json::from_slice(&bytes)
            .map_err(|_| AppError::new("Android 机型草稿格式无效。"))?;
        envelope.validate()?;
        if envelope.draft.draft_id != draft_id {
            return Err(AppError::new("Android 机型草稿目录与 ID 不一致。"));
        }
        Ok(envelope)
    }

    pub fn list(&self) -> Result<Vec<AndroidAdaptationDraftSummary>, AppError> {
        let root = android_adaptation_drafts_directory()?;
        ensure_path_safe(&root)?;
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(AppError::new("读取 Android 机型草稿目录失败。")),
        };
        let mut summaries = Vec::new();
        for (count, entry) in entries.enumerate() {
            if count >= MAX_DRAFT_FILES {
                return Err(AppError::new("Android 机型草稿数量超过扫描上限。"));
            }
            let entry = entry.map_err(|_| AppError::new("读取 Android 机型草稿条目失败。"))?;
            let Some(draft_id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if validate_draft_id(&draft_id).is_err() {
                continue;
            }
            if let Ok(envelope) = self.inspect(&draft_id) {
                summaries.push(summary(&envelope));
            }
        }
        summaries.sort_by(|left, right| {
            right
                .created_at_unix_ms
                .cmp(&left.created_at_unix_ms)
                .then_with(|| left.draft_id.cmp(&right.draft_id))
        });
        Ok(summaries)
    }
}

fn summary(envelope: &AndroidAdaptationDraftEnvelope) -> AndroidAdaptationDraftSummary {
    AndroidAdaptationDraftSummary {
        draft_id: envelope.draft.draft_id.clone(),
        brand_family: envelope.draft.brand_family.clone(),
        model: envelope.report.model.clone(),
        android_release: envelope.report.android_release.clone(),
        source_revision: envelope.draft.source_revision.clone(),
        created_at_unix_ms: envelope.report.captured_at_unix_ms,
        step_count: envelope.draft.steps.len(),
    }
}

fn android_adaptation_drafts_directory() -> Result<PathBuf, AppError> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法保存 Android 机型草稿。"))?;
    let directory = PathBuf::from(local_app_data)
        .join("AntiDefender")
        .join("Android")
        .join("drafts");
    if !directory.is_absolute() {
        return Err(AppError::new("Android 机型草稿路径必须是绝对路径。"));
    }
    Ok(directory)
}

fn validate_draft_id(value: &str) -> Result<(), AppError> {
    if !value.starts_with("draft-")
        || value.len() > 128
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    {
        return Err(AppError::new("Android 机型草稿 ID 无效。"));
    }
    Ok(())
}

fn write_envelope(path: &Path, envelope: &AndroidAdaptationDraftEnvelope) -> Result<(), AppError> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(envelope)
        .map_err(|_| AppError::new("Android 机型草稿无法编码。"))?;
    if bytes.len() > MAX_DRAFT_ENVELOPE_BYTES {
        return Err(AppError::new("Android 机型草稿超过 1 MiB 限制。"));
    }
    ensure_path_safe(path)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| AppError::new("创建 Android 机型草稿文件失败。"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| AppError::new("写入 Android 机型草稿失败。"))
}

fn ensure_path_safe(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        let mut current = Some(path);
        while let Some(ancestor) = current {
            let wide = ancestor
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                let error = std::io::Error::last_os_error();
                if matches!(
                    error.raw_os_error(),
                    Some(code)
                        if code == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.0 as i32
                            || code == windows::Win32::Foundation::ERROR_PATH_NOT_FOUND.0 as i32
                ) {
                    current = ancestor.parent();
                    continue;
                }
                return Err(AppError::new("检查 Android 机型草稿路径失败。"));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(AppError::new(
                    "Android 机型草稿路径包含重解析点；为保护草稿已停止操作。",
                ));
            }
            current = ancestor.parent();
        }
    }
    #[cfg(not(windows))]
    {
        let mut current = Some(path);
        while let Some(ancestor) = current {
            if let Ok(metadata) = std::fs::symlink_metadata(ancestor) {
                if metadata.file_type().is_symlink() {
                    return Err(AppError::new(
                        "Android 机型草稿路径包含符号链接；为保护草稿已停止操作。",
                    ));
                }
            }
            current = ancestor.parent();
        }
    }
    Ok(())
}
