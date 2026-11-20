use core_foundation_sys::base::{CFRelease, CFTypeRef};

pub(super) struct CfOwned(pub(super) CFTypeRef);

impl Drop for CfOwned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this wrapper owns one Create/Copy-rule Core Foundation reference.
            unsafe { CFRelease(self.0) };
        }
    }
}
