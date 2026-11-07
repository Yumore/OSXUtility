use app_core::drive_roots::DriveRootsProvider;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsDriveRoots;

impl DriveRootsProvider for WindowsDriveRoots {
    fn available_roots(&self) -> Vec<String> {
        #[cfg(windows)]
        {
            use windows::core::PCWSTR;
            use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
            use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
            let mask = unsafe { GetLogicalDrives() };
            (0..26)
                .filter(|index| mask & (1 << index) != 0)
                .filter_map(|index| {
                    let root = format!("{}:\\\0", char::from(b'A' + index as u8));
                    let wide = root.encode_utf16().collect::<Vec<_>>();
                    let kind = unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) };
                    (kind == DRIVE_FIXED || kind == DRIVE_REMOVABLE)
                        .then(|| root.trim_end_matches('\0').to_owned())
                })
                .collect()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }
}
