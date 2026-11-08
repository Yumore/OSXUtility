#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PanelOperation {
    InventoryScan,
    Uninstall,
    ResidueScan,
    Quarantine,
    Restore,
}

impl PanelOperation {
    pub(super) fn history_label(self) -> &'static str {
        match self {
            Self::InventoryScan => "扫描已安装软件",
            Self::Uninstall => "标准软件卸载",
            Self::ResidueScan => "审计卸载残留",
            Self::Quarantine => "隔离卸载残留",
            Self::Restore => "还原卸载残留",
        }
    }
}
