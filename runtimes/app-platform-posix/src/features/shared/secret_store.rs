use std::fmt;
use zeroize::Zeroizing;

const MAX_SECRET_NAME_BYTES: usize = 96;
const MAX_SECRET_BYTES: usize = 4 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PosixSecretStoreError {
    InvalidName,
    EmptySecret,
    SecretTooLarge,
    InvalidStoredSecret,
    BackendUnavailable,
    UnsupportedPlatform,
}

impl fmt::Display for PosixSecretStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidName => "Secret name is invalid.",
            Self::EmptySecret => "Secret value cannot be empty.",
            Self::SecretTooLarge => "Secret value exceeds the size limit.",
            Self::InvalidStoredSecret => "Stored secret is invalid or exceeds the size limit.",
            Self::BackendUnavailable => "The operating system secret store is unavailable.",
            Self::UnsupportedPlatform => {
                "The operating system secret store is unsupported on this platform."
            }
        })
    }
}

impl std::error::Error for PosixSecretStoreError {}

/// Stores small secrets in the current user's native secret service.
///
/// Values are returned in zeroizing memory. This adapter never falls back to a file or plaintext
/// configuration storage. Secret names are bounded identifiers, not secret values.
#[derive(Clone, Copy, Debug, Default)]
pub struct PosixSecretStore;

impl PosixSecretStore {
    pub fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, PosixSecretStoreError> {
        validate_name(name)?;
        #[cfg(target_os = "macos")]
        {
            return macos::get(name);
        }
        #[cfg(target_os = "linux")]
        {
            return linux::get(name);
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = name;
            Err(PosixSecretStoreError::UnsupportedPlatform)
        }
    }

    pub fn set(&self, name: &str, value: &[u8]) -> Result<(), PosixSecretStoreError> {
        validate_name(name)?;
        if value.is_empty() {
            return Err(PosixSecretStoreError::EmptySecret);
        }
        if value.len() > MAX_SECRET_BYTES {
            return Err(PosixSecretStoreError::SecretTooLarge);
        }
        #[cfg(target_os = "macos")]
        {
            return macos::set(name, value);
        }
        #[cfg(target_os = "linux")]
        {
            return linux::set(name, value);
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = (name, value);
            Err(PosixSecretStoreError::UnsupportedPlatform)
        }
    }

    pub fn delete(&self, name: &str) -> Result<(), PosixSecretStoreError> {
        validate_name(name)?;
        #[cfg(target_os = "macos")]
        {
            return macos::delete(name);
        }
        #[cfg(target_os = "linux")]
        {
            return linux::delete(name);
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = name;
            Err(PosixSecretStoreError::UnsupportedPlatform)
        }
    }
}

fn validate_name(name: &str) -> Result<(), PosixSecretStoreError> {
    let bytes = name.as_bytes();
    if bytes.is_empty()
        || bytes.len() > MAX_SECRET_NAME_BYTES
        || !bytes[0].is_ascii_alphanumeric()
        || !bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(PosixSecretStoreError::InvalidName);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{PosixSecretStoreError, MAX_SECRET_BYTES};
    use core_foundation_sys::base::{kCFAllocatorDefault, CFRelease, CFTypeRef};
    use core_foundation_sys::data::{CFDataCreate, CFDataGetBytePtr, CFDataGetLength};
    use core_foundation_sys::dictionary::{
        CFDictionaryCreateMutable, CFDictionaryRef, CFDictionarySetValue, CFMutableDictionaryRef,
    };
    use core_foundation_sys::number::kCFBooleanTrue;
    use core_foundation_sys::string::{
        kCFStringEncodingUTF8, CFStringCreateWithBytes, CFStringRef,
    };
    use std::ffi::c_void;
    use zeroize::Zeroizing;

    const SERVICE: &str = "com.yumore.OSXUtility.SecretStore";
    const ITEM_NOT_FOUND: i32 = -25300;
    const DUPLICATE_ITEM: i32 = -25299;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: CFStringRef;
        static kSecClassGenericPassword: CFStringRef;
        static kSecAttrService: CFStringRef;
        static kSecAttrAccount: CFStringRef;
        static kSecValueData: CFStringRef;
        static kSecReturnData: CFStringRef;
        static kSecMatchLimit: CFStringRef;
        static kSecMatchLimitOne: CFStringRef;
        static kSecUseAuthenticationUI: CFStringRef;
        static kSecUseAuthenticationUIFail: CFStringRef;

        fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> i32;
        fn SecItemAdd(attributes: CFDictionaryRef, result: *mut CFTypeRef) -> i32;
        fn SecItemUpdate(query: CFDictionaryRef, attributes: CFDictionaryRef) -> i32;
        fn SecItemDelete(query: CFDictionaryRef) -> i32;
    }

    struct CfOwned(CFTypeRef);

    impl CfOwned {
        fn new(value: CFTypeRef) -> Result<Self, PosixSecretStoreError> {
            if value.is_null() {
                Err(PosixSecretStoreError::BackendUnavailable)
            } else {
                Ok(Self(value))
            }
        }
    }

    impl Drop for CfOwned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    struct Dictionary(CFMutableDictionaryRef);

    impl Dictionary {
        fn new() -> Result<Self, PosixSecretStoreError> {
            let value = unsafe {
                CFDictionaryCreateMutable(
                    kCFAllocatorDefault,
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                )
            };
            if value.is_null() {
                Err(PosixSecretStoreError::BackendUnavailable)
            } else {
                Ok(Self(value))
            }
        }

        fn set(&self, key: CFStringRef, value: *const c_void) {
            unsafe { CFDictionarySetValue(self.0, key.cast(), value) };
        }

        fn as_ref(&self) -> CFDictionaryRef {
            self.0
        }
    }

    impl Drop for Dictionary {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0.cast()) };
        }
    }

    fn cf_string(value: &str) -> Result<CfOwned, PosixSecretStoreError> {
        let string = unsafe {
            CFStringCreateWithBytes(
                kCFAllocatorDefault,
                value.as_ptr(),
                value.len() as isize,
                kCFStringEncodingUTF8,
                0,
            )
        };
        CfOwned::new(string.cast())
    }

    fn cf_data(value: &[u8]) -> Result<CfOwned, PosixSecretStoreError> {
        let data =
            unsafe { CFDataCreate(kCFAllocatorDefault, value.as_ptr(), value.len() as isize) };
        CfOwned::new(data.cast())
    }

    fn item_query(name: &str) -> Result<(Dictionary, Vec<CfOwned>), PosixSecretStoreError> {
        let dictionary = Dictionary::new()?;
        let service = cf_string(SERVICE)?;
        let account = cf_string(name)?;
        unsafe {
            dictionary.set(kSecClass, kSecClassGenericPassword.cast());
            dictionary.set(kSecAttrService, service.0.cast());
            dictionary.set(kSecAttrAccount, account.0.cast());
        }
        Ok((dictionary, vec![service, account]))
    }

    pub(super) fn get(name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, PosixSecretStoreError> {
        let (query, _values) = item_query(name)?;
        unsafe {
            query.set(kSecReturnData, kCFBooleanTrue.cast());
            query.set(kSecMatchLimit, kSecMatchLimitOne.cast());
            query.set(kSecUseAuthenticationUI, kSecUseAuthenticationUIFail.cast());
        }
        let mut result: CFTypeRef = std::ptr::null();
        let status = unsafe { SecItemCopyMatching(query.as_ref(), &mut result) };
        if status == ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != 0 {
            return Err(PosixSecretStoreError::BackendUnavailable);
        }
        let result = CfOwned::new(result)?;
        let data = result.0.cast::<core_foundation_sys::data::__CFData>();
        let length = unsafe { CFDataGetLength(data) };
        if length <= 0 || length as usize > MAX_SECRET_BYTES {
            return Err(PosixSecretStoreError::InvalidStoredSecret);
        }
        let bytes = unsafe { CFDataGetBytePtr(data) };
        if bytes.is_null() {
            return Err(PosixSecretStoreError::BackendUnavailable);
        }
        let mut secret = Zeroizing::new(Vec::with_capacity(length as usize));
        secret.extend_from_slice(unsafe { std::slice::from_raw_parts(bytes, length as usize) });
        Ok(Some(secret))
    }

    pub(super) fn set(name: &str, value: &[u8]) -> Result<(), PosixSecretStoreError> {
        let (attributes, _attribute_values) = item_query(name)?;
        let value_data = cf_data(value)?;
        unsafe { attributes.set(kSecValueData, value_data.0.cast()) };
        unsafe { attributes.set(kSecUseAuthenticationUI, kSecUseAuthenticationUIFail.cast()) };
        let status = unsafe { SecItemAdd(attributes.as_ref(), std::ptr::null_mut()) };
        if status == 0 {
            return Ok(());
        }
        if status != DUPLICATE_ITEM {
            return Err(PosixSecretStoreError::BackendUnavailable);
        }

        let (query, _query_values) = item_query(name)?;
        let update = Dictionary::new()?;
        unsafe { update.set(kSecValueData, value_data.0.cast()) };
        unsafe { query.set(kSecUseAuthenticationUI, kSecUseAuthenticationUIFail.cast()) };
        if unsafe { SecItemUpdate(query.as_ref(), update.as_ref()) } == 0 {
            Ok(())
        } else {
            Err(PosixSecretStoreError::BackendUnavailable)
        }
    }

    pub(super) fn delete(name: &str) -> Result<(), PosixSecretStoreError> {
        let (query, _values) = item_query(name)?;
        unsafe { query.set(kSecUseAuthenticationUI, kSecUseAuthenticationUIFail.cast()) };
        match unsafe { SecItemDelete(query.as_ref()) } {
            0 | ITEM_NOT_FOUND => Ok(()),
            _ => Err(PosixSecretStoreError::BackendUnavailable),
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{PosixSecretStoreError, MAX_SECRET_BYTES};
    use std::io::{Read, Write};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};
    use zeroize::Zeroizing;

    const SECRET_TOOL: &str = "/usr/bin/secret-tool";
    const APPLICATION_ATTRIBUTE: &str = "application";
    const APPLICATION_ID: &str = "com.yumore.OSXUtility";
    const NAME_ATTRIBUTE: &str = "name";
    const LABEL_ARGUMENT: &str = "--label=OSXUtility secret";
    const OPERATION_TIMEOUT: Duration = Duration::from_secs(15);
    const STDERR_LIMIT: usize = 16 * 1024;

    struct ToolOutput {
        status: ExitStatus,
        stdout: Zeroizing<Vec<u8>>,
        stdout_overflow: bool,
        stderr_nonempty: bool,
    }

    pub(super) fn get(name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, PosixSecretStoreError> {
        let result = run(
            &[
                "lookup",
                APPLICATION_ATTRIBUTE,
                APPLICATION_ID,
                NAME_ATTRIBUTE,
                name,
            ],
            None,
            MAX_SECRET_BYTES.saturating_mul(2),
        )?;
        if result.stdout_overflow {
            return Err(PosixSecretStoreError::InvalidStoredSecret);
        }
        match result.status.code() {
            Some(0) if !result.stderr_nonempty => decode_hex(&result.stdout).map(Some),
            Some(1) if result.stdout.is_empty() && !result.stderr_nonempty => Ok(None),
            _ => Err(PosixSecretStoreError::BackendUnavailable),
        }
    }

    pub(super) fn set(name: &str, value: &[u8]) -> Result<(), PosixSecretStoreError> {
        let encoded = encode_hex(value);
        let result = run(
            &[
                "store",
                LABEL_ARGUMENT,
                APPLICATION_ATTRIBUTE,
                APPLICATION_ID,
                NAME_ATTRIBUTE,
                name,
            ],
            Some(&encoded),
            1024,
        )?;
        if result.status.success() && !result.stdout_overflow {
            Ok(())
        } else {
            Err(PosixSecretStoreError::BackendUnavailable)
        }
    }

    pub(super) fn delete(name: &str) -> Result<(), PosixSecretStoreError> {
        let Some(mut existing) = get(name)? else {
            return Ok(());
        };
        existing.fill(0);
        let result = run(
            &[
                "clear",
                APPLICATION_ATTRIBUTE,
                APPLICATION_ID,
                NAME_ATTRIBUTE,
                name,
            ],
            None,
            1024,
        )?;
        if !result.status.success() {
            return Err(PosixSecretStoreError::BackendUnavailable);
        }
        // `secret-tool clear` can succeed while a locked item remains. Confirm removal rather
        // than reporting success unless a follow-up lookup sees no matching secret.
        match get(name)? {
            None => Ok(()),
            Some(mut value) => {
                value.fill(0);
                Err(PosixSecretStoreError::BackendUnavailable)
            }
        }
    }

    fn run(
        arguments: &[&str],
        stdin_bytes: Option<&[u8]>,
        stdout_limit: usize,
    ) -> Result<ToolOutput, PosixSecretStoreError> {
        let mut child = Command::new(SECRET_TOOL)
            .args(arguments)
            .stdin(if stdin_bytes.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| PosixSecretStoreError::BackendUnavailable)?;

        let mut input_writer = if let Some(bytes) = stdin_bytes {
            let Some(mut stdin) = child.stdin.take() else {
                terminate(&mut child);
                return Err(PosixSecretStoreError::BackendUnavailable);
            };
            let input = Zeroizing::new(bytes.to_vec());
            Some(thread::spawn(move || {
                let success = stdin.write_all(&input).is_ok();
                drop(stdin);
                success
            }))
        } else {
            None
        };

        let Some(stdout) = child.stdout.take() else {
            terminate(&mut child);
            return Err(PosixSecretStoreError::BackendUnavailable);
        };
        let Some(stderr) = child.stderr.take() else {
            terminate(&mut child);
            return Err(PosixSecretStoreError::BackendUnavailable);
        };
        let (stdout_sender, stdout_receiver) = mpsc::sync_channel(1);
        let (stderr_sender, stderr_receiver) = mpsc::sync_channel(1);
        let stdout_reader = thread::spawn(move || {
            let _ = stdout_sender.send(drain_output(stdout, stdout_limit));
        });
        let stderr_reader = thread::spawn(move || {
            let _ = stderr_sender.send(drain_stderr(stderr));
        });

        let deadline = Instant::now() + OPERATION_TIMEOUT;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
                Ok(None) => {
                    terminate(&mut child);
                    if let Some(writer) = input_writer.take() {
                        let _ = writer.join();
                    }
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(PosixSecretStoreError::BackendUnavailable);
                }
                Err(_) => {
                    terminate(&mut child);
                    if let Some(writer) = input_writer.take() {
                        let _ = writer.join();
                    }
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(PosixSecretStoreError::BackendUnavailable);
                }
            }
        };

        if let Some(writer) = input_writer.take() {
            if !writer.join().unwrap_or(false) {
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(PosixSecretStoreError::BackendUnavailable);
            }
        }

        let (stdout, stdout_overflow) = stdout_receiver
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_| PosixSecretStoreError::BackendUnavailable)??;
        let stderr_nonempty = stderr_receiver
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_| PosixSecretStoreError::BackendUnavailable)??;
        let _ = stdout_reader.join();
        let _ = stderr_reader.join();
        Ok(ToolOutput {
            status,
            stdout,
            stdout_overflow,
            stderr_nonempty,
        })
    }

    fn terminate(child: &mut Child) {
        let _ = child.kill();
        let _ = child.wait();
    }

    fn drain_output(
        mut stream: impl Read,
        maximum: usize,
    ) -> Result<(Zeroizing<Vec<u8>>, bool), PosixSecretStoreError> {
        let mut output = Zeroizing::new(Vec::with_capacity(maximum.min(4096)));
        let mut buffer = Zeroizing::new([0u8; 4096]);
        let mut overflow = false;
        loop {
            let count = stream
                .read(&mut buffer[..])
                .map_err(|_| PosixSecretStoreError::BackendUnavailable)?;
            if count == 0 {
                break;
            }
            let remaining = maximum.saturating_sub(output.len());
            output.extend_from_slice(&buffer[..count.min(remaining)]);
            overflow |= count > remaining;
        }
        Ok((output, overflow))
    }

    fn drain_stderr(mut stream: impl Read) -> Result<bool, PosixSecretStoreError> {
        let mut buffer = Zeroizing::new([0u8; 1024]);
        let mut total = 0usize;
        loop {
            let count = stream
                .read(&mut buffer[..])
                .map_err(|_| PosixSecretStoreError::BackendUnavailable)?;
            if count == 0 {
                break;
            }
            total = total.saturating_add(count);
            if total > STDERR_LIMIT {
                total = STDERR_LIMIT + 1;
            }
        }
        Ok(total != 0)
    }

    fn encode_hex(value: &[u8]) -> Zeroizing<Vec<u8>> {
        let mut output = Zeroizing::new(Vec::with_capacity(value.len() * 2));
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in value {
            output.push(HEX[(byte >> 4) as usize]);
            output.push(HEX[(byte & 0x0f) as usize]);
        }
        output
    }

    fn decode_hex(value: &[u8]) -> Result<Zeroizing<Vec<u8>>, PosixSecretStoreError> {
        if value.is_empty() || value.len() % 2 != 0 || value.len() > MAX_SECRET_BYTES * 2 {
            return Err(PosixSecretStoreError::InvalidStoredSecret);
        }
        let mut output = Zeroizing::new(Vec::with_capacity(value.len() / 2));
        for pair in value.chunks_exact(2) {
            output.push((hex_digit(pair[0])? << 4) | hex_digit(pair[1])?);
        }
        Ok(output)
    }

    fn hex_digit(value: u8) -> Result<u8, PosixSecretStoreError> {
        match value {
            b'0'..=b'9' => Ok(value - b'0'),
            b'a'..=b'f' => Ok(value - b'a' + 10),
            b'A'..=b'F' => Ok(value - b'A' + 10),
            _ => Err(PosixSecretStoreError::InvalidStoredSecret),
        }
    }

    #[test]
    fn drain_captures_only_the_limit_but_consumes_the_entire_stream() {
        let sample = vec![42; 4097];
        let mut stream = sample.as_slice();
        let (bytes, overflow) = drain_output(&mut stream, 4096).unwrap();
        assert_eq!(&bytes[..], &sample[..4096]);
        assert!(overflow && stream.is_empty());
        assert!(!drain_output(&sample[..], sample.len()).unwrap().1);
        assert!(!drain_stderr(&b""[..]).unwrap());
        assert!(drain_stderr(&sample[..]).unwrap());
    }
}
