#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KuduPrivacyTraceKind {
    ShellHistory,
    GtkRecentFiles,
    KdeRecentDocuments,
    MacRecentItems,
    MacAppRecentDocuments,
    WindowsRecentDocuments,
    WindowsRunHistory,
    WindowsTypedPaths,
    WindowsSearchHistory,
    WindowsOpenSaveHistory,
    WindowsOpenSaveFolders,
    WindowsNetworkDriveHistory,
    WindowsRemoteDesktopHistory,
}
