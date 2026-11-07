use crate::cancellation::CancellationToken;
use crate::error::AppError;

pub const REMOVE_CONTEXT_MENU_CONFIRMATION: &str = "REMOVE-CONTEXT-MENU";
pub const RESTORE_CONTEXT_MENU_CONFIRMATION: &str = "RESTORE-CONTEXT-MENU";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextMenuCategory {
    System,
    ThirdParty,
    Unknown,
}

impl ContextMenuCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "系统",
            Self::ThirdParty => "外部",
            Self::Unknown => "未知",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContextMenuEntry {
    pub category: ContextMenuCategory,
    pub name: String,
    pub detail: String,
    pub registry_path: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ContextMenuAudit {
    pub entries: Vec<ContextMenuEntry>,
    pub scan_errors: Vec<String>,
}

pub trait ContextMenuScanner: Send + Sync {
    fn scan(&self) -> ContextMenuAudit;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContextMenuRemovalRequest {
    pub entries: Vec<ContextMenuEntry>,
    pub confirmation: String,
    pub system_entries_confirmed: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ContextMenuRemovalResult {
    pub removed_registry_paths: Vec<String>,
    pub backup_files: Vec<String>,
    pub failures: Vec<String>,
    pub cancelled: bool,
}

pub trait ContextMenuMaintenanceProvider: Send + Sync {
    fn remove_selected(
        &self,
        request: &ContextMenuRemovalRequest,
        cancellation: &CancellationToken,
    ) -> Result<ContextMenuRemovalResult, AppError>;

    fn restore_backup(&self, backup_file: &str, confirmation: &str) -> Result<String, AppError>;
}

pub fn prepare_context_menu_removal(
    audit: &ContextMenuAudit,
    selected_registry_paths: &[String],
    confirmation: &str,
    system_entries_confirmed: bool,
) -> Result<ContextMenuRemovalRequest, AppError> {
    if confirmation != REMOVE_CONTEXT_MENU_CONFIRMATION {
        return Err(AppError::new("右键菜单清理确认短语不匹配。"));
    }
    if !audit.scan_errors.is_empty() {
        return Err(AppError::new(
            "右键菜单扫描不完整；请重新扫描并解决错误后再清理。",
        ));
    }
    if selected_registry_paths.is_empty() {
        return Err(AppError::new("请至少选择一个右键菜单项。"));
    }
    let mut unique = std::collections::BTreeSet::new();
    let mut entries = Vec::with_capacity(selected_registry_paths.len());
    for path in selected_registry_paths {
        if !unique.insert(path.to_lowercase()) {
            return Err(AppError::new("右键菜单清理选择中包含重复注册表路径。"));
        }
        let entry = audit
            .entries
            .iter()
            .find(|entry| entry.registry_path.eq_ignore_ascii_case(path))
            .ok_or_else(|| AppError::new("所选右键菜单项不属于本次扫描结果。"))?;
        if entry.category == ContextMenuCategory::System && !system_entries_confirmed {
            return Err(AppError::new(
                "所选项目包含系统右键菜单项；必须单独勾选系统项风险确认。",
            ));
        }
        entries.push(entry.clone());
    }
    Ok(ContextMenuRemovalRequest {
        entries,
        confirmation: confirmation.to_owned(),
        system_entries_confirmed,
    })
}

pub fn classify_context_menu_entry(
    target: &str,
    name: &str,
    source: Option<&str>,
    system_root: &str,
) -> ContextMenuCategory {
    const SYSTEM_VERBS: &[&str] = &[
        "open",
        "opennewwindow",
        "openinnewprocess",
        "find",
        "runas",
        "cmd",
        "powershell",
        "pintohome",
        "pintohomefromtree",
        "sharing",
        "share",
        "properties",
        "includeinlibrary",
        "restorepreviousversions",
        "copyaspath",
        "giveaccessto",
        "takeownership",
        "openinsandbox",
    ];
    const SYSTEM_DLL_HINTS: &[&str] = &[
        "shell32.dll",
        "windows.storage.dll",
        "windows.ui.fileexplorer.dll",
        "propsys.dll",
        "shdocvw.dll",
        "zipfldr.dll",
    ];

    let name = name.trim().to_lowercase();
    let target = target.trim().to_lowercase();
    let source = source.map(str::trim).filter(|source| !source.is_empty());
    let source_lower = source.map(str::to_lowercase).unwrap_or_default();
    let system_root = system_root
        .trim()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    let source_is_under_system_root = !system_root.is_empty()
        && (source_lower == system_root
            || source_lower.starts_with(&(system_root.clone() + "\\"))
            || source_lower.starts_with(&(system_root.clone() + "/")));

    if SYSTEM_VERBS.contains(&name.as_str())
        || source_is_under_system_root
        || SYSTEM_DLL_HINTS
            .iter()
            .any(|hint| source_lower.contains(hint))
        || ((target.contains("directory\\shell")
            || target.contains("folder\\shell")
            || target.contains("drive\\shell"))
            && ["open", "find", "runas"].contains(&name.as_str()))
    {
        ContextMenuCategory::System
    } else if source.is_some() {
        ContextMenuCategory::ThirdParty
    } else {
        ContextMenuCategory::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::{
        classify_context_menu_entry, prepare_context_menu_removal, ContextMenuAudit,
        ContextMenuCategory, ContextMenuEntry, REMOVE_CONTEXT_MENU_CONFIRMATION,
    };

    #[test]
    fn classifies_builtin_verbs_system_sources_external_sources_and_unknowns() {
        assert_eq!(
            classify_context_menu_entry(r"Directory\shell", "OPEN", None, r"C:\Windows"),
            ContextMenuCategory::System
        );
        assert_eq!(
            classify_context_menu_entry(
                r"*\shellex\ContextMenuHandlers",
                "vendor",
                Some(r"C:\Windows\System32\shell32.dll"),
                r"C:\Windows"
            ),
            ContextMenuCategory::System
        );
        assert_eq!(
            classify_context_menu_entry(
                r"*\shell",
                "vendor",
                Some(r"D:\Apps\Vendor\extension.dll"),
                r"C:\Windows"
            ),
            ContextMenuCategory::ThirdParty
        );
        assert_eq!(
            classify_context_menu_entry(r"*\shell", "vendor", None, r"C:\Windows"),
            ContextMenuCategory::Unknown
        );
    }

    #[test]
    fn system_path_detection_requires_a_path_boundary() {
        assert_eq!(
            classify_context_menu_entry(
                r"*\shell",
                "vendor",
                Some(r"C:\WindowsApps\vendor.dll"),
                r"C:\Windows"
            ),
            ContextMenuCategory::ThirdParty
        );
    }

    #[test]
    fn removal_requires_confirmation_complete_audit_and_selected_entries() {
        let entry = ContextMenuEntry {
            category: ContextMenuCategory::ThirdParty,
            name: "vendor".into(),
            detail: "*\\shell | source".into(),
            registry_path: "HKCR\\*\\shell\\vendor".into(),
        };
        let audit = ContextMenuAudit {
            entries: vec![entry.clone()],
            scan_errors: vec![],
        };
        let request = prepare_context_menu_removal(
            &audit,
            std::slice::from_ref(&entry.registry_path),
            REMOVE_CONTEXT_MENU_CONFIRMATION,
            false,
        )
        .expect("valid selected entry is authorized");
        assert_eq!(request.entries.as_slice(), std::slice::from_ref(&entry));
        assert!(prepare_context_menu_removal(
            &audit,
            std::slice::from_ref(&entry.registry_path),
            "",
            false
        )
        .is_err());
        let mut partial_audit = audit.clone();
        partial_audit.scan_errors.push("fixture error".into());
        assert!(prepare_context_menu_removal(
            &partial_audit,
            std::slice::from_ref(&entry.registry_path),
            REMOVE_CONTEXT_MENU_CONFIRMATION,
            false,
        )
        .is_err());
        assert!(prepare_context_menu_removal(
            &audit,
            &["HKCR\\*\\shell\\other".into()],
            REMOVE_CONTEXT_MENU_CONFIRMATION,
            false,
        )
        .is_err());
    }

    #[test]
    fn system_entries_need_a_separate_risk_confirmation() {
        let entry = ContextMenuEntry {
            category: ContextMenuCategory::System,
            name: "open".into(),
            detail: "Directory\\shell".into(),
            registry_path: "HKCR\\Directory\\shell\\open".into(),
        };
        let audit = ContextMenuAudit {
            entries: vec![entry.clone()],
            scan_errors: vec![],
        };
        assert!(prepare_context_menu_removal(
            &audit,
            std::slice::from_ref(&entry.registry_path),
            REMOVE_CONTEXT_MENU_CONFIRMATION,
            false,
        )
        .is_err());
        assert!(prepare_context_menu_removal(
            &audit,
            &[entry.registry_path],
            REMOVE_CONTEXT_MENU_CONFIRMATION,
            true,
        )
        .is_ok());
    }
}
