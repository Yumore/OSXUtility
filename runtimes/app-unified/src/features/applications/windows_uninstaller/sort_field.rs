#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SortField {
    Name,
    Size,
    InstallDate,
    Publisher,
    Risk,
}

impl SortField {
    pub(super) fn label(self, language: crate::language::Language) -> &'static str {
        let key = match self {
            Self::Name => "windows_uninstaller_sort_name",
            Self::Size => "windows_uninstaller_sort_size",
            Self::InstallDate => "windows_uninstaller_sort_install_date",
            Self::Publisher => "windows_uninstaller_sort_publisher",
            Self::Risk => "windows_uninstaller_sort_risk",
        };
        crate::language::text(language, key)
    }
}
