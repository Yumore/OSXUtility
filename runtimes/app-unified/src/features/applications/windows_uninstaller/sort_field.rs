#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SortField {
    Name,
    Size,
    InstallDate,
    Publisher,
    Risk,
}

impl SortField {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Name => "名称",
            Self::Size => "体积",
            Self::InstallDate => "安装日期",
            Self::Publisher => "发布者",
            Self::Risk => "本地风险提示",
        }
    }
}
