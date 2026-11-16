#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PanelOperation {
    InventoryScan,
    Uninstall,
    ForceUninstall,
    ResidueScan,
    Quarantine,
    Restore,
}

impl PanelOperation {
    pub(super) fn is_cancellable(self) -> bool {
        matches!(
            self,
            Self::Uninstall | Self::ForceUninstall | Self::ResidueScan | Self::Quarantine
        )
    }

    pub(super) fn history_label(self, language: crate::language::Language) -> &'static str {
        let key = match self {
            Self::InventoryScan => "windows_uninstaller_action_scan",
            Self::Uninstall => "windows_uninstaller_action_uninstall",
            Self::ForceUninstall => "windows_uninstaller_action_force_uninstall",
            Self::ResidueScan => "windows_uninstaller_action_audit_residues",
            Self::Quarantine => "windows_uninstaller_action_quarantine_residues",
            Self::Restore => "windows_uninstaller_action_restore_residues",
        };
        crate::language::text(language, key)
    }
}
