use std::ptr::NonNull;

use libc::c_void;

use super::api::Api;

pub(super) struct Header<'a> {
    api: &'a Api,
    pointer: NonNull<c_void>,
}

impl<'a> Header<'a> {
    pub(super) fn new(api: &'a Api, pointer: NonNull<c_void>) -> Self {
        Self { api, pointer }
    }

    pub(super) fn as_ptr(&self) -> *mut c_void {
        self.pointer.as_ptr()
    }
}

impl Drop for Header<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.api.header_destroy)(self.pointer.as_ptr());
        }
    }
}
