use std::ffi::{c_char, c_int, c_void, CString};

use super::field_key::FieldKey;
use super::library::LibraryHandle;

type ByteStream = *mut c_void;
type ArchiveStream = *mut c_void;
type Header = *mut c_void;
pub(super) type EntryMessageProc =
    unsafe extern "C" fn(*mut c_void, u32, *const c_char, *mut c_void) -> c_int;

pub(super) type FileStreamOpen =
    unsafe extern "C" fn(*const c_char, c_int, libc::mode_t) -> ByteStream;
pub(super) type DecompressionStreamOpen =
    unsafe extern "C" fn(ByteStream, u64, c_int) -> ByteStream;
pub(super) type DecodeArchiveStreamOpen = unsafe extern "C" fn(
    ByteStream,
    *mut c_void,
    Option<EntryMessageProc>,
    u64,
    c_int,
) -> ArchiveStream;
pub(super) type ByteStreamClose = unsafe extern "C" fn(ByteStream) -> c_int;
pub(super) type ArchiveStreamClose = unsafe extern "C" fn(ArchiveStream) -> c_int;
pub(super) type ReadHeader = unsafe extern "C" fn(ArchiveStream, *mut Header) -> c_int;
pub(super) type ReadBlob =
    unsafe extern "C" fn(ArchiveStream, FieldKey, *mut c_void, usize) -> c_int;
pub(super) type HeaderDestroy = unsafe extern "C" fn(Header);
pub(super) type HeaderFieldCount = unsafe extern "C" fn(Header) -> u32;
pub(super) type HeaderFieldKey = unsafe extern "C" fn(Header, u32) -> FieldKey;
pub(super) type HeaderFieldType = unsafe extern "C" fn(Header, u32) -> c_int;
pub(super) type HeaderGetString =
    unsafe extern "C" fn(Header, u32, usize, *mut c_char, *mut usize) -> c_int;
pub(super) type HeaderGetUInt = unsafe extern "C" fn(Header, u32, *mut u64) -> c_int;
pub(super) type HeaderGetBlob = unsafe extern "C" fn(Header, u32, *mut u64, *mut u64) -> c_int;
pub(super) type HeaderGetPayloadSize = unsafe extern "C" fn(Header) -> u64;

pub(super) struct Api {
    pub(super) file_stream_open: FileStreamOpen,
    pub(super) decompression_stream_open: DecompressionStreamOpen,
    pub(super) decode_archive_stream_open: DecodeArchiveStreamOpen,
    pub(super) byte_stream_close: ByteStreamClose,
    pub(super) archive_stream_close: ArchiveStreamClose,
    pub(super) read_header: ReadHeader,
    pub(super) read_blob: ReadBlob,
    pub(super) header_destroy: HeaderDestroy,
    pub(super) header_field_count: HeaderFieldCount,
    pub(super) header_field_key: HeaderFieldKey,
    pub(super) header_field_type: HeaderFieldType,
    pub(super) header_get_string: HeaderGetString,
    pub(super) header_get_uint: HeaderGetUInt,
    pub(super) header_get_blob: HeaderGetBlob,
    pub(super) header_get_payload_size: HeaderGetPayloadSize,
    _library: LibraryHandle,
}

macro_rules! load_symbol {
    ($handle:expr, $name:literal, $type:ty) => {{
        let name = CString::new($name).expect("static symbol name has no NUL");
        let symbol = unsafe { libc::dlsym($handle, name.as_ptr()) };
        if symbol.is_null() {
            return Err("Apple Archive support is unavailable on this macOS version.".to_owned());
        }
        unsafe { std::mem::transmute::<*mut c_void, $type>(symbol) }
    }};
}

impl Api {
    pub(super) fn load() -> Result<Self, String> {
        let library = LibraryHandle::open()?;
        let handle = library.as_ptr();
        Ok(Self {
            file_stream_open: load_symbol!(handle, "AAFileStreamOpenWithPath", FileStreamOpen),
            decompression_stream_open: load_symbol!(
                handle,
                "AADecompressionInputStreamOpen",
                DecompressionStreamOpen
            ),
            decode_archive_stream_open: load_symbol!(
                handle,
                "AADecodeArchiveInputStreamOpen",
                DecodeArchiveStreamOpen
            ),
            byte_stream_close: load_symbol!(handle, "AAByteStreamClose", ByteStreamClose),
            archive_stream_close: load_symbol!(handle, "AAArchiveStreamClose", ArchiveStreamClose),
            read_header: load_symbol!(handle, "AAArchiveStreamReadHeader", ReadHeader),
            read_blob: load_symbol!(handle, "AAArchiveStreamReadBlob", ReadBlob),
            header_destroy: load_symbol!(handle, "AAHeaderDestroy", HeaderDestroy),
            header_field_count: load_symbol!(handle, "AAHeaderGetFieldCount", HeaderFieldCount),
            header_field_key: load_symbol!(handle, "AAHeaderGetFieldKey", HeaderFieldKey),
            header_field_type: load_symbol!(handle, "AAHeaderGetFieldType", HeaderFieldType),
            header_get_string: load_symbol!(handle, "AAHeaderGetFieldString", HeaderGetString),
            header_get_uint: load_symbol!(handle, "AAHeaderGetFieldUInt", HeaderGetUInt),
            header_get_blob: load_symbol!(handle, "AAHeaderGetFieldBlob", HeaderGetBlob),
            header_get_payload_size: load_symbol!(
                handle,
                "AAHeaderGetPayloadSize",
                HeaderGetPayloadSize
            ),
            _library: library,
        })
    }
}
