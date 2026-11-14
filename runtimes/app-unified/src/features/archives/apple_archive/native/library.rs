use std::ffi::CString;
use std::ptr::NonNull;

use libc::{c_void, RTLD_LOCAL, RTLD_NOW};

const APPLE_ARCHIVE_DYLIB: &str = "/usr/lib/libAppleArchive.dylib";

pub(super) struct LibraryHandle(NonNull<c_void>);

impl LibraryHandle {
    pub(super) fn open() -> Result<Self, String> {
        let path = CString::new(APPLE_ARCHIVE_DYLIB).expect("static library path has no NUL");
        let handle = unsafe { libc::dlopen(path.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
        NonNull::new(handle)
            .map(Self)
            .ok_or_else(|| "Apple Archive support is unavailable on this macOS version.".to_owned())
    }

    pub(super) fn as_ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

impl Drop for LibraryHandle {
    fn drop(&mut self) {
        unsafe {
            libc::dlclose(self.0.as_ptr());
        }
    }
}
