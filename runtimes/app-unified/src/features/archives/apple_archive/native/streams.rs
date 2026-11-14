use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{self, NonNull};

use libc::{c_void, O_RDONLY};

use super::api::Api;
use super::field_key::FieldKey;

pub(super) struct Streams<'a> {
    api: &'a Api,
    source: Option<NonNull<c_void>>,
    decompressed: Option<NonNull<c_void>>,
    archive: Option<NonNull<c_void>>,
}

impl<'a> Streams<'a> {
    pub(super) fn open(api: &'a Api, path: &Path) -> Result<Self, String> {
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| "Apple Archive source path contains a NUL byte.".to_owned())?;
        let source = NonNull::new(unsafe { (api.file_stream_open)(path.as_ptr(), O_RDONLY, 0) })
            .ok_or_else(|| "Could not open Apple Archive input stream.".to_owned())?;
        let decompressed =
            match NonNull::new(unsafe { (api.decompression_stream_open)(source.as_ptr(), 0, 1) }) {
                Some(stream) => stream,
                None => {
                    unsafe {
                        (api.byte_stream_close)(source.as_ptr());
                    }
                    return Err("Could not decode Apple Archive compression.".to_owned());
                }
            };
        let archive = match NonNull::new(unsafe {
            (api.decode_archive_stream_open)(decompressed.as_ptr(), ptr::null_mut(), None, 0, 1)
        }) {
            Some(stream) => stream,
            None => {
                unsafe {
                    (api.byte_stream_close)(decompressed.as_ptr());
                    (api.byte_stream_close)(source.as_ptr());
                }
                return Err("Apple Archive stream is invalid or unsupported.".to_owned());
            }
        };
        Ok(Self {
            api,
            source: Some(source),
            decompressed: Some(decompressed),
            archive: Some(archive),
        })
    }

    pub(super) fn read_header(&mut self) -> Result<Option<NonNull<c_void>>, String> {
        let archive = self
            .archive
            .ok_or_else(|| "Apple Archive stream is closed.".to_owned())?;
        let mut header: *mut c_void = ptr::null_mut();
        let result = unsafe { (self.api.read_header)(archive.as_ptr(), &mut header) };
        match result {
            0 => Ok(None),
            1 => NonNull::new(header)
                .map(Some)
                .ok_or_else(|| "Apple Archive stream returned an invalid header.".to_owned()),
            _ => Err("Apple Archive stream is invalid or unsupported.".to_owned()),
        }
    }

    pub(super) fn read_blob(&mut self, key: FieldKey, buffer: &mut [u8]) -> Result<(), String> {
        let archive = self
            .archive
            .ok_or_else(|| "Apple Archive stream is closed.".to_owned())?;
        let result = unsafe {
            (self.api.read_blob)(
                archive.as_ptr(),
                key,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err("Apple Archive stream is invalid or unsupported.".to_owned())
        }
    }

    pub(super) fn close(&mut self) -> Result<(), String> {
        let mut failed = false;
        if let Some(archive) = self.archive.take() {
            failed |= unsafe { (self.api.archive_stream_close)(archive.as_ptr()) } < 0;
        }
        if let Some(decompressed) = self.decompressed.take() {
            failed |= unsafe { (self.api.byte_stream_close)(decompressed.as_ptr()) } < 0;
        }
        if let Some(source) = self.source.take() {
            failed |= unsafe { (self.api.byte_stream_close)(source.as_ptr()) } < 0;
        }
        if failed {
            Err("Apple Archive stream is invalid or unsupported.".to_owned())
        } else {
            Ok(())
        }
    }
}

impl Drop for Streams<'_> {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
