use crate::cancellation::CancellationToken;
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KuduContextMenuKind {
    Verb,
    Handler,
}

impl KuduContextMenuKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verb => "命令",
            Self::Handler => "处理程序",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KuduContextMenuScope {
    AllFiles,
    Directory,
    DirectoryBackground,
    Folder,
    Drive,
    AllFilesystemObjects,
    ProgId,
}

impl KuduContextMenuScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AllFiles => "所有文件",
            Self::Directory => "文件夹",
            Self::DirectoryBackground => "文件夹背景",
            Self::Folder => "文件夹 Shell",
            Self::Drive => "驱动器",
            Self::AllFilesystemObjects => "所有文件系统对象",
            Self::ProgId => "文件类型",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KuduContextMenuHive {
    ClassesRoot,
    CurrentUser,
}

impl KuduContextMenuHive {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ClassesRoot => "HKCR",
            Self::CurrentUser => "HKCU",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KuduContextMenuSource {
    SevenZip,
    WinRar,
    OneDrive,
    NotepadPlusPlus,
    VsCode,
    Defender,
    Git,
    Dropbox,
    GoogleDrive,
    PowerToys,
    Microsoft,
    Windows,
    Unknown,
}

impl KuduContextMenuSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SevenZip => "7-Zip",
            Self::WinRar => "WinRAR",
            Self::OneDrive => "OneDrive",
            Self::NotepadPlusPlus => "Notepad++",
            Self::VsCode => "VSCode",
            Self::Defender => "Defender",
            Self::Git => "Git",
            Self::Dropbox => "Dropbox",
            Self::GoogleDrive => "Google Drive",
            Self::PowerToys => "PowerToys",
            Self::Microsoft => "Microsoft",
            Self::Windows => "Windows",
            Self::Unknown => "Unknown",
        }
    }

    pub fn is_hidden_by_default(self) -> bool {
        matches!(self, Self::Microsoft | Self::Windows | Self::Defender)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KuduContextMenuStatus {
    Enabled,
    Disabled,
}

impl KuduContextMenuStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enabled => "已启用",
            Self::Disabled => "已禁用",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuEntry {
    pub id: String,
    pub kind: KuduContextMenuKind,
    /// Canonical path without the leading `-` used to mark a disabled handler.
    pub key_path: String,
    pub name: String,
    pub display_name: String,
    pub scope: KuduContextMenuScope,
    pub hive: KuduContextMenuHive,
    pub clsid: Option<String>,
    pub dll_path: Option<String>,
    pub command: Option<String>,
    pub source: KuduContextMenuSource,
    pub status: KuduContextMenuStatus,
    pub protected: bool,
    pub requires_admin: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduContextMenuScanResult {
    pub entries: Vec<KuduContextMenuEntry>,
    pub scan_duration_ms: u64,
    pub scanned: usize,
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduContextMenuAction {
    Disable,
    Enable,
    Delete,
}

impl KuduContextMenuAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disable => "禁用",
            Self::Enable => "启用",
            Self::Delete => "删除",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuActionRequest {
    pub entry_id: String,
    pub action: KuduContextMenuAction,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuApplyRequest {
    pub actions: Vec<KuduContextMenuActionRequest>,
    pub delete_confirmed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuApplyProgress {
    pub current: usize,
    pub total: usize,
    pub current_label: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuApplyError {
    pub entry_id: String,
    pub display_name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuEntryUpdate {
    pub entry_id: String,
    pub status: KuduContextMenuStatus,
    pub deleted: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduContextMenuApplyResult {
    pub succeeded: usize,
    pub failed: usize,
    pub errors: Vec<KuduContextMenuApplyError>,
    pub updates: Vec<KuduContextMenuEntryUpdate>,
    pub cancelled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuScanProgress {
    pub current: usize,
    pub total: usize,
    pub current_label: String,
}

pub trait KuduContextMenuProvider: Send + Sync {
    fn scan(
        &self,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduContextMenuScanProgress),
    ) -> Result<KuduContextMenuScanResult, String>;

    fn apply(
        &self,
        request: &KuduContextMenuApplyRequest,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduContextMenuApplyProgress),
    ) -> Result<KuduContextMenuApplyResult, String>;

    fn is_elevated(&self) -> bool;

    fn relaunch_as_admin(&self) -> Result<(), String>;
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduContextMenuFilters {
    pub search: String,
    pub scope: Option<KuduContextMenuScope>,
    pub source: Option<KuduContextMenuSource>,
    pub status: Option<KuduContextMenuStatus>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduContextMenuGroup {
    pub binary: String,
    pub entries: Vec<KuduContextMenuEntry>,
}

/// Hide the same entries as the frozen Kudu page before exposing its filters.
pub fn kudu_context_menu_base_entries(
    entries: &[KuduContextMenuEntry],
) -> Vec<KuduContextMenuEntry> {
    entries
        .iter()
        .filter(|entry| {
            if entry.protected || entry.source.is_hidden_by_default() {
                return false;
            }
            if entry.hive == KuduContextMenuHive::ClassesRoot
                && entry.command.is_none()
                && entry.dll_path.is_none()
            {
                return false;
            }
            !entry
                .name
                .chars()
                .any(|character| matches!(character, '&' | '|' | '<' | '>' | '^'))
        })
        .cloned()
        .collect()
}

pub fn filter_kudu_context_menu_entries<'a>(
    entries: &'a [KuduContextMenuEntry],
    filters: &KuduContextMenuFilters,
) -> Vec<&'a KuduContextMenuEntry> {
    let search = filters.search.trim().to_lowercase();
    entries
        .iter()
        .filter(|entry| filters.scope.map_or(true, |scope| entry.scope == scope))
        .filter(|entry| filters.source.map_or(true, |source| entry.source == source))
        .filter(|entry| filters.status.map_or(true, |status| entry.status == status))
        .filter(|entry| {
            search.is_empty()
                || [
                    entry.display_name.as_str(),
                    entry.name.as_str(),
                    entry.command.as_deref().unwrap_or_default(),
                    entry.dll_path.as_deref().unwrap_or_default(),
                    entry.clsid.as_deref().unwrap_or_default(),
                ]
                .into_iter()
                .any(|value| value.to_lowercase().contains(&search))
        })
        .collect()
}

pub fn group_kudu_context_menu_entries(
    entries: &[&KuduContextMenuEntry],
) -> Vec<KuduContextMenuGroup> {
    let mut groups = HashMap::<String, Vec<KuduContextMenuEntry>>::new();
    for entry in entries {
        groups
            .entry(context_menu_binary_name(entry))
            .or_default()
            .push((*entry).clone());
    }
    let mut groups = groups
        .into_iter()
        .map(|(binary, entries)| KuduContextMenuGroup { binary, entries })
        .collect::<Vec<_>>();
    groups.sort_by_key(|group| group.binary.to_lowercase());
    groups
}

pub fn context_menu_binary_name(entry: &KuduContextMenuEntry) -> String {
    if let Some(command) = entry.command.as_deref() {
        if let Some(path) = first_command_token(command) {
            if let Some(base) = path
                .rsplit(['\\', '/'])
                .next()
                .filter(|name| !name.is_empty())
            {
                return base.to_owned();
            }
        }
    }
    if let Some(path) = entry.dll_path.as_deref() {
        if let Some(base) = path
            .rsplit(['\\', '/'])
            .next()
            .filter(|name| !name.is_empty())
        {
            return base.to_owned();
        }
    }
    if entry.name.is_empty() {
        "(unknown)".to_owned()
    } else {
        entry.name.clone()
    }
}

fn first_command_token(command: &str) -> Option<&str> {
    let command = command.trim_start();
    if let Some(quoted) = command.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(&quoted[..end])
    } else {
        command.split_whitespace().next()
    }
}

pub fn prepare_kudu_context_menu_apply(
    scan: &KuduContextMenuScanResult,
    actions: &[KuduContextMenuActionRequest],
    delete_confirmed: bool,
) -> Result<KuduContextMenuApplyRequest, String> {
    if actions.is_empty() {
        return Err("请至少选择一个右键菜单项。".to_owned());
    }
    if scan.cancelled {
        return Err("扫描已取消，请完成一次完整扫描后再操作。".to_owned());
    }
    if actions
        .iter()
        .any(|request| request.action == KuduContextMenuAction::Delete)
        && !delete_confirmed
    {
        return Err("删除右键菜单项需要先确认不可逆操作。".to_owned());
    }
    let entries = scan
        .entries
        .iter()
        .map(|entry| (entry.id.as_str(), entry))
        .collect::<HashMap<_, _>>();
    let mut seen = BTreeSet::new();
    for request in actions {
        if !seen.insert(request.entry_id.to_lowercase()) {
            return Err("右键菜单操作列表包含重复项目。".to_owned());
        }
        let entry = entries
            .get(request.entry_id.as_str())
            .ok_or_else(|| "所选项目已不在本次扫描结果中，请重新扫描。".to_owned())?;
        if entry.protected && request.action != KuduContextMenuAction::Enable {
            return Err("受保护的右键菜单项不能禁用或删除。".to_owned());
        }
    }
    Ok(KuduContextMenuApplyRequest {
        actions: actions.to_vec(),
        delete_confirmed,
    })
}

pub fn apply_kudu_context_menu_updates(
    scan: &mut KuduContextMenuScanResult,
    result: &KuduContextMenuApplyResult,
) {
    let updates = result
        .updates
        .iter()
        .map(|update| (update.entry_id.as_str(), update))
        .collect::<HashMap<_, _>>();
    scan.entries.retain_mut(|entry| {
        let Some(update) = updates.get(entry.id.as_str()) else {
            return true;
        };
        if update.deleted {
            false
        } else {
            entry.status = update.status;
            true
        }
    });
}

pub fn selected_kudu_context_menu_actions(
    entries: &[KuduContextMenuEntry],
    selected_ids: &HashSet<String>,
    action: KuduContextMenuAction,
) -> Vec<KuduContextMenuActionRequest> {
    entries
        .iter()
        .filter(|entry| selected_ids.contains(&entry.id) && !entry.protected)
        .map(|entry| KuduContextMenuActionRequest {
            entry_id: entry.id.clone(),
            action,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        apply_kudu_context_menu_updates, context_menu_binary_name,
        filter_kudu_context_menu_entries, group_kudu_context_menu_entries,
        kudu_context_menu_base_entries, prepare_kudu_context_menu_apply,
        selected_kudu_context_menu_actions, KuduContextMenuAction, KuduContextMenuActionRequest,
        KuduContextMenuApplyResult, KuduContextMenuEntry, KuduContextMenuEntryUpdate,
        KuduContextMenuFilters, KuduContextMenuHive, KuduContextMenuKind,
        KuduContextMenuScanResult, KuduContextMenuScope, KuduContextMenuSource,
        KuduContextMenuStatus,
    };
    use std::collections::HashSet;

    fn entry(id: &str, name: &str) -> KuduContextMenuEntry {
        KuduContextMenuEntry {
            id: id.to_owned(),
            kind: KuduContextMenuKind::Verb,
            key_path: format!(r"HKCU\Software\Classes\*\shell\{name}"),
            name: name.to_owned(),
            display_name: name.to_owned(),
            scope: KuduContextMenuScope::AllFiles,
            hive: KuduContextMenuHive::CurrentUser,
            clsid: None,
            dll_path: None,
            command: Some(r#""C:\Apps\Tool\tool.exe" "%1""#.to_owned()),
            source: KuduContextMenuSource::Unknown,
            status: KuduContextMenuStatus::Enabled,
            protected: false,
            requires_admin: false,
        }
    }

    #[test]
    fn base_entries_match_frozen_page_hidden_and_unsafe_rules() {
        let mut hidden_source = entry("microsoft", "vendor");
        hidden_source.source = KuduContextMenuSource::Microsoft;
        let mut protected = entry("protected", "vendor");
        protected.protected = true;
        let mut no_target = entry("no-target", "vendor");
        no_target.hive = KuduContextMenuHive::ClassesRoot;
        no_target.command = None;
        let unsafe_name = entry("unsafe", "vendor&tool");
        let visible = entry("visible", "vendor");
        assert_eq!(
            kudu_context_menu_base_entries(&[
                hidden_source,
                protected,
                no_target,
                unsafe_name,
                visible.clone()
            ]),
            vec![visible]
        );
    }

    #[test]
    fn search_matches_display_name_command_dll_and_clsid_case_insensitively() {
        let mut item = entry("x", "verb");
        item.display_name = "Menu Label".to_owned();
        item.command = Some(r#""C:\Apps\Tool\tool.exe" "%1""#.to_owned());
        item.dll_path = Some(r"C:\Apps\Vendor\shell.dll".to_owned());
        item.clsid = Some("{ABCD}".to_owned());
        for term in ["menu label", "TOOL.EXE", "vendor", "abcd"] {
            let filtered = filter_kudu_context_menu_entries(
                std::slice::from_ref(&item),
                &KuduContextMenuFilters {
                    search: term.to_owned(),
                    ..KuduContextMenuFilters::default()
                },
            );
            assert_eq!(filtered.len(), 1, "term: {term}");
        }
        assert_eq!(context_menu_binary_name(&item), "tool.exe");
    }

    #[test]
    fn groups_by_command_binary_and_sorts_group_names() {
        let mut first = entry("a", "one");
        first.command = Some(r#""C:\Zed\z.exe" %1"#.to_owned());
        let mut second = entry("b", "two");
        second.command = Some(r#"C:\Alpha\a.exe %1"#.to_owned());
        let refs = [&first, &second];
        let groups = group_kudu_context_menu_entries(&refs);
        assert_eq!(
            groups
                .iter()
                .map(|group| group.binary.as_str())
                .collect::<Vec<_>>(),
            vec!["a.exe", "z.exe"]
        );
    }

    #[test]
    fn deletes_require_confirmation_and_actions_must_reference_scanned_unprotected_entries() {
        let item = entry("id", "name");
        let scan = KuduContextMenuScanResult {
            entries: vec![item.clone()],
            ..KuduContextMenuScanResult::default()
        };
        let delete = [KuduContextMenuActionRequest {
            entry_id: "id".to_owned(),
            action: KuduContextMenuAction::Delete,
        }];
        assert!(prepare_kudu_context_menu_apply(&scan, &delete, false).is_err());
        assert!(prepare_kudu_context_menu_apply(&scan, &delete, true).is_ok());
        assert!(prepare_kudu_context_menu_apply(&scan, &[], true).is_err());
        assert!(prepare_kudu_context_menu_apply(
            &scan,
            &[KuduContextMenuActionRequest {
                entry_id: "missing".to_owned(),
                action: KuduContextMenuAction::Disable,
            }],
            false,
        )
        .is_err());
        assert!(prepare_kudu_context_menu_apply(
            &scan,
            &[delete[0].clone(), delete[0].clone()],
            true,
        )
        .is_err());
        let mut protected_scan = scan;
        protected_scan.entries[0].protected = true;
        assert!(prepare_kudu_context_menu_apply(
            &protected_scan,
            &[KuduContextMenuActionRequest {
                entry_id: "id".to_owned(),
                action: KuduContextMenuAction::Disable,
            }],
            false,
        )
        .is_err());
    }

    #[test]
    fn filtered_bulk_actions_exclude_protected_and_updates_remove_only_deleted_entries() {
        let mut items = vec![entry("first", "first"), entry("second", "second")];
        items[1].protected = true;
        let selected = HashSet::from(["first".to_owned(), "second".to_owned()]);
        let actions =
            selected_kudu_context_menu_actions(&items, &selected, KuduContextMenuAction::Disable);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].entry_id, "first");
        let mut scan = KuduContextMenuScanResult {
            entries: items,
            scanned: 2,
            ..KuduContextMenuScanResult::default()
        };
        apply_kudu_context_menu_updates(
            &mut scan,
            &KuduContextMenuApplyResult {
                succeeded: 2,
                updates: vec![
                    KuduContextMenuEntryUpdate {
                        entry_id: "first".to_owned(),
                        status: KuduContextMenuStatus::Disabled,
                        deleted: false,
                    },
                    KuduContextMenuEntryUpdate {
                        entry_id: "second".to_owned(),
                        status: KuduContextMenuStatus::Enabled,
                        deleted: true,
                    },
                ],
                ..KuduContextMenuApplyResult::default()
            },
        );
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.entries[0].status, KuduContextMenuStatus::Disabled);
        assert_eq!(scan.scanned, 2);
    }
}
