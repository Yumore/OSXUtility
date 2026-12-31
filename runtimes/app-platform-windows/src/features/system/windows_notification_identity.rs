use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr;

use windows::core::{ComInterface, Error, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HANDLE};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, MoveFileW, BY_HANDLE_FILE_INFORMATION,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemAlloc, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READWRITE, VT_LPWSTR,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

pub const WINDOWS_NOTIFICATION_APP_ID: &str = "com.yumore.OSXUtility.Unified";

const START_MENU_SHORTCUT_NAME: &str = "OSXUtility Unified.lnk";
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

pub fn ensure_windows_notification_identity() -> Result<(), String> {
    let app_data = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("The current user's APPDATA folder is unavailable.")?;
    let programs = app_data.join("Microsoft/Windows/Start Menu/Programs");
    fs::create_dir_all(&programs)
        .map_err(|error| format!("Could not prepare the current user's Start Menu: {error}"))?;

    let executable = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|error| format!("Could not resolve the running executable: {error}"))?;
    let shortcut = programs.join(START_MENU_SHORTCUT_NAME);

    match fs::symlink_metadata(&shortcut) {
        Ok(_) => update_existing_shortcut(&shortcut, &executable),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match create_shortcut(&shortcut, &executable) {
                Ok(()) => Ok(()),
                Err(create_error) => match fs::symlink_metadata(&shortcut) {
                    Ok(_) => update_existing_shortcut(&shortcut, &executable),
                    Err(_) => Err(create_error),
                },
            }
        }
        Err(error) => Err(format!(
            "Could not inspect the Start Menu shortcut: {error}"
        )),
    }
}

fn is_single_link_shortcut(shortcut: &Path) -> std::io::Result<bool> {
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(shortcut)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let handle = HANDLE(file.as_raw_handle() as isize);
    if !unsafe { GetFileInformationByHandle(handle, &mut info) }.as_bool() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(info.nNumberOfLinks == 1 && info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

fn update_existing_shortcut(shortcut: &Path, executable: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(shortcut)
        .map_err(|error| format!("Could not inspect the existing shortcut: {error}"))?;
    if metadata.file_type().is_symlink()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(
            "The OSXUtility Start Menu shortcut is a reparse point; it was left unchanged.".into(),
        );
    }
    if !metadata.is_file()
        || !is_single_link_shortcut(shortcut)
            .map_err(|error| format!("Could not verify the shortcut link count: {error}"))?
    {
        return Err("The OSXUtility Start Menu path is not a single-link file.".into());
    }

    with_com(|| {
        let link = create_shell_link()?;
        let persist: IPersistFile = link.cast().map_err(|error| {
            format!("Could not open the shortcut persistence interface: {error}")
        })?;
        let shortcut_wide = wide_path(shortcut);
        unsafe { persist.Load(PCWSTR::from_raw(shortcut_wide.as_ptr()), STGM_READWRITE) }
            .map_err(|error| format!("Could not load the existing shortcut: {error}"))?;

        let mut target_wide = vec![0_u16; 32_768];
        unsafe { link.GetPath(&mut target_wide, ptr::null_mut(), 0) }
            .map_err(|error| format!("Could not read the existing shortcut target: {error}"))?;
        let target_end = target_wide
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(target_wide.len());
        let target = String::from_utf16_lossy(&target_wide[..target_end]);
        if !same_executable(&target, executable) {
            return Err(
                "An unrelated program already uses the OSXUtility Start Menu shortcut name.".into(),
            );
        }

        let properties: IPropertyStore = link
            .cast()
            .map_err(|error| format!("Could not open the shortcut property store: {error}"))?;
        set_notification_app_id(&properties)?;
        unsafe { persist.Save(PCWSTR::from_raw(shortcut_wide.as_ptr()), BOOL(1)) }
            .map_err(|error| format!("Could not save the OSXUtility shortcut identity: {error}"))
    })
}

fn create_shortcut(shortcut: &Path, executable: &Path) -> Result<(), String> {
    let directory = shortcut
        .parent()
        .ok_or("The Start Menu shortcut has no parent directory.")?;
    let temporary = temporary_shortcut_path(directory)?;
    let create_result = with_com(|| {
        let link = create_shell_link()?;
        let executable_wide = wide_path(executable);
        unsafe { link.SetPath(PCWSTR::from_raw(executable_wide.as_ptr())) }
            .map_err(|error| format!("Could not set the shortcut target: {error}"))?;

        let description = wide_string("OSXUtility unified application");
        unsafe { link.SetDescription(PCWSTR::from_raw(description.as_ptr())) }
            .map_err(|error| format!("Could not describe the shortcut: {error}"))?;

        let properties: IPropertyStore = link
            .cast()
            .map_err(|error| format!("Could not open the shortcut property store: {error}"))?;
        set_notification_app_id(&properties)?;
        let persist: IPersistFile = link.cast().map_err(|error| {
            format!("Could not open the shortcut persistence interface: {error}")
        })?;
        let temporary_wide = wide_path(&temporary);
        unsafe { persist.Save(PCWSTR::from_raw(temporary_wide.as_ptr()), BOOL(0)) }
            .map_err(|error| format!("Could not write the temporary shortcut: {error}"))?;

        let shortcut_wide = wide_path(shortcut);
        if !unsafe {
            MoveFileW(
                PCWSTR::from_raw(temporary_wide.as_ptr()),
                PCWSTR::from_raw(shortcut_wide.as_ptr()),
            )
        }
        .as_bool()
        {
            return Err(format!(
                "Could not publish the Start Menu shortcut: {}",
                Error::from_win32()
            ));
        }
        Ok(())
    });
    if create_result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    create_result
}

fn create_shell_link() -> Result<IShellLinkW, String> {
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|error| format!("Could not create a Windows shortcut: {error}"))
}

fn set_notification_app_id(properties: &IPropertyStore) -> Result<(), String> {
    let app_id = wide_string(WINDOWS_NOTIFICATION_APP_ID);
    let allocation_size = app_id
        .len()
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or("The Windows notification identity is too large.")?;
    let allocated = unsafe { CoTaskMemAlloc(allocation_size) }.cast::<u16>();
    if allocated.is_null() {
        return Err("Could not allocate memory for the Windows notification identity.".into());
    }
    unsafe { ptr::copy_nonoverlapping(app_id.as_ptr(), allocated, app_id.len()) };

    let mut value = PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    pwszVal: PWSTR(allocated),
                },
            }),
        },
    };

    let update_result = unsafe {
        properties
            .SetValue(&PKEY_AppUserModel_ID, &value)
            .and_then(|()| properties.Commit())
    };
    let clear_result = unsafe { PropVariantClear(&mut value) };
    update_result
        .map_err(|error| format!("Could not set the Windows notification identity: {error}"))?;
    clear_result
        .map_err(|error| format!("Could not release the notification identity value: {error}"))
}

fn same_executable(target: &str, executable: &Path) -> bool {
    let target = fs::canonicalize(target);
    let executable = fs::canonicalize(executable);
    match (target, executable) {
        (Ok(target), Ok(executable)) => target
            .to_string_lossy()
            .eq_ignore_ascii_case(&executable.to_string_lossy()),
        _ => false,
    }
}

fn temporary_shortcut_path(directory: &Path) -> Result<PathBuf, String> {
    for _ in 0..8 {
        let mut random = [0_u8; 16];
        getrandom::fill(&mut random)
            .map_err(|error| format!("Could not create a temporary shortcut name: {error}"))?;
        let suffix = random
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let candidate = directory.join(format!(".osxutility-notify-{suffix}.tmp.lnk"));
        match fs::symlink_metadata(&candidate) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Ok(_) => continue,
            Err(error) => {
                return Err(format!(
                    "Could not inspect a temporary shortcut path: {error}"
                ))
            }
        }
    }
    Err("Could not find an unused temporary shortcut name.".into())
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn wide_string(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

fn with_com<T>(action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .map_err(|error| format!("Could not initialize the shortcut COM apartment: {error}"))?;
    let _apartment = ComApartment;
    action()
}

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}
