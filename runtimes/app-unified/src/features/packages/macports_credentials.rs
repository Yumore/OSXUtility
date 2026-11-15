use core_foundation_sys::base::{CFRelease, CFTypeRef, kCFAllocatorDefault};
use core_foundation_sys::data::{CFDataCreate, CFDataGetBytePtr, CFDataGetLength};
use core_foundation_sys::dictionary::{
    CFDictionaryCreateMutable, CFDictionaryRef, CFDictionarySetValue, CFMutableDictionaryRef,
};
use core_foundation_sys::number::kCFBooleanTrue;
use core_foundation_sys::string::{CFStringCreateWithBytes, CFStringRef, kCFStringEncodingUTF8};
use std::ffi::CStr;
use std::io::Write;
use std::os::raw::c_void;
use std::process::{Command, Output, Stdio};
use zeroize::{Zeroize, Zeroizing};

const LEGACY_KEYCHAIN_SERVICE: &str = "com.yumore.OSXUtility";
const ITEM_NOT_FOUND: i32 = -25300;
const DUPLICATE_ITEM: i32 = -25299;
const MAX_PASSWORD_BYTES: usize = 4096;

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

    fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> i32;
    fn SecItemAdd(attributes: CFDictionaryRef, result: *mut CFTypeRef) -> i32;
    fn SecItemUpdate(query: CFDictionaryRef, attributes: CFDictionaryRef) -> i32;
    fn SecItemDelete(query: CFDictionaryRef) -> i32;
}

struct CfOwned(CFTypeRef);

impl CfOwned {
    fn new(value: CFTypeRef) -> Result<Self, CredentialError> {
        if value.is_null() {
            Err(CredentialError::Keychain)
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
    fn new() -> Result<Self, CredentialError> {
        let dictionary = unsafe {
            CFDictionaryCreateMutable(kCFAllocatorDefault, 0, std::ptr::null(), std::ptr::null())
        };
        if dictionary.is_null() {
            Err(CredentialError::Keychain)
        } else {
            Ok(Self(dictionary))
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

fn cf_string(value: &str) -> Result<CfOwned, CredentialError> {
    let value = unsafe {
        CFStringCreateWithBytes(
            kCFAllocatorDefault,
            value.as_ptr(),
            value.len() as isize,
            kCFStringEncodingUTF8,
            0,
        )
    };
    CfOwned::new(value.cast())
}

fn cf_data(value: &[u8]) -> Result<CfOwned, CredentialError> {
    let value = unsafe { CFDataCreate(kCFAllocatorDefault, value.as_ptr(), value.len() as isize) };
    CfOwned::new(value.cast())
}

fn keychain_query(account: &str) -> Result<(Dictionary, Vec<CfOwned>), CredentialError> {
    let dictionary = Dictionary::new()?;
    let service = cf_string(LEGACY_KEYCHAIN_SERVICE)?;
    let account = cf_string(account)?;
    unsafe {
        dictionary.set(kSecClass, kSecClassGenericPassword.cast());
        dictionary.set(kSecAttrService, service.0.cast());
        dictionary.set(kSecAttrAccount, account.0.cast());
    }
    Ok((dictionary, vec![service, account]))
}

fn keychain_password() -> Result<Option<Zeroizing<String>>, CredentialError> {
    let account = current_user_name().ok_or(CredentialError::UserNameUnavailable)?;
    let (query, _query_values) = keychain_query(&account)?;
    unsafe {
        query.set(kSecReturnData, kCFBooleanTrue.cast());
        query.set(kSecMatchLimit, kSecMatchLimitOne.cast());
    }
    let mut result: CFTypeRef = std::ptr::null();
    let status = unsafe { SecItemCopyMatching(query.as_ref(), &mut result) };
    if status == ITEM_NOT_FOUND {
        return Ok(None);
    }
    if status != 0 {
        return Err(CredentialError::Keychain);
    }
    let result = CfOwned::new(result)?;
    let data = result.0.cast::<core_foundation_sys::data::__CFData>();
    let length = unsafe { CFDataGetLength(data) };
    if length <= 0 || length as usize > MAX_PASSWORD_BYTES {
        return Err(CredentialError::InvalidStoredPassword);
    }
    let bytes = unsafe { CFDataGetBytePtr(data) };
    if bytes.is_null() {
        return Err(CredentialError::Keychain);
    }
    let mut password_bytes = Zeroizing::new(Vec::with_capacity(length as usize));
    password_bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(bytes, length as usize) });
    let password =
        std::str::from_utf8(&password_bytes).map_err(|_| CredentialError::InvalidStoredPassword)?;
    if password.chars().any(char::is_control) {
        return Err(CredentialError::InvalidStoredPassword);
    }
    Ok(Some(Zeroizing::new(password.to_owned())))
}

fn store_password(password: &str) -> Result<(), CredentialError> {
    let account = current_user_name().ok_or(CredentialError::UserNameUnavailable)?;
    let (attributes, _attribute_values) = keychain_query(&account)?;
    let value_data = cf_data(password.as_bytes())?;
    unsafe { attributes.set(kSecValueData, value_data.0.cast()) };
    let status = unsafe { SecItemAdd(attributes.as_ref(), std::ptr::null_mut()) };
    if status == 0 {
        return Ok(());
    }
    if status != DUPLICATE_ITEM {
        return Err(CredentialError::Keychain);
    }

    let (query, _query_values) = keychain_query(&account)?;
    let update = Dictionary::new()?;
    unsafe { update.set(kSecValueData, value_data.0.cast()) };
    if unsafe { SecItemUpdate(query.as_ref(), update.as_ref()) } == 0 {
        Ok(())
    } else {
        Err(CredentialError::Keychain)
    }
}

pub fn status() -> Result<bool, CredentialError> {
    let mut password = keychain_password()?;
    let exists = password.is_some();
    if let Some(password) = password.as_mut() {
        password.zeroize();
    }
    Ok(exists)
}

pub fn save_password(password: &str) -> Result<(), CredentialError> {
    if password.is_empty()
        || password.len() > MAX_PASSWORD_BYTES
        || password.chars().any(char::is_control)
    {
        return Err(CredentialError::InvalidPassword);
    }
    let username = current_user_name().ok_or(CredentialError::UserNameUnavailable)?;
    let command = crate::macports::applescript_escape("/usr/bin/id -u");
    let username = crate::macports::applescript_escape(&username);
    let secret = Zeroizing::new(crate::macports::applescript_escape(password));
    let script = Zeroizing::new(format!(
        "do shell script \"{command}\" user name \"{username}\" password \"{}\" with administrator privileges",
        secret.as_str()
    ));
    drop(secret);
    let output =
        run_osascript(script, Some(password)).map_err(|_| CredentialError::InvalidPassword)?;
    if !output.status.success() || String::from_utf8_lossy(&output.stdout).trim() != "0" {
        return Err(CredentialError::InvalidPassword);
    }
    store_password(password)
}

pub fn forget_password() -> Result<(), CredentialError> {
    let account = current_user_name().ok_or(CredentialError::UserNameUnavailable)?;
    let (query, _query_values) = keychain_query(&account)?;
    let status = unsafe { SecItemDelete(query.as_ref()) };
    if status == 0 || status == ITEM_NOT_FOUND {
        Ok(())
    } else {
        Err(CredentialError::Keychain)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CredentialError {
    InvalidPassword,
    InvalidStoredPassword,
    UserNameUnavailable,
    Keychain,
}

pub fn run_privileged_command(command: &str) -> Result<Output, String> {
    let credential = keychain_password().ok().flatten();
    let username = current_user_name().ok_or_else(|| {
        "Could not determine the current macOS account for administrator authorization.".to_owned()
    })?;
    let command = crate::macports::applescript_escape(command);
    let username = crate::macports::applescript_escape(&username);
    let script = if let Some(password) = credential.as_deref() {
        let password_literal = Zeroizing::new(crate::macports::applescript_escape(password));
        let script = Zeroizing::new(format!(
            "do shell script \"{command}\" user name \"{username}\" password \"{}\" with administrator privileges",
            password_literal.as_str()
        ));
        drop(password_literal);
        script
    } else {
        Zeroizing::new(format!(
            "do shell script \"{command}\" with administrator privileges"
        ))
    };
    run_osascript(script, credential.as_deref().map(String::as_str))
}

fn run_osascript(script: Zeroizing<String>, secret: Option<&str>) -> Result<Output, String> {
    let mut child = Command::new("/usr/bin/osascript")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not request administrator access: {error}"))?;
    let write_result = match child.stdin.take() {
        Some(mut input) => input.write_all(script.as_bytes()),
        None => Err(std::io::Error::other("osascript stdin is unavailable")),
    };
    if let Err(error) = write_result {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("Could not provide authorization script: {error}"));
    }
    let mut output = child
        .wait_with_output()
        .map_err(|error| format!("Could not wait for administrator authorization: {error}"))?;
    let raw_stderr = std::mem::take(&mut output.stderr);
    let mut stderr = Zeroizing::new(String::from_utf8_lossy(&raw_stderr).into_owned());
    let mut raw_stderr = raw_stderr;
    raw_stderr.zeroize();
    let sanitized = if let Some(secret) = secret {
        let escaped_secret = Zeroizing::new(crate::macports::applescript_escape(secret));
        let mut raw_replaced = Zeroizing::new(stderr.replace(secret, "[redacted]"));
        let escaped_replaced = raw_replaced
            .as_str()
            .replace(escaped_secret.as_str(), "[redacted]");
        raw_replaced.zeroize();
        Zeroizing::new(escaped_replaced)
    } else {
        Zeroizing::new(stderr.to_string())
    };
    stderr.zeroize();
    output.stderr = sanitized.as_bytes().to_vec();
    Ok(output)
}

fn current_user_name() -> Option<String> {
    let mut buffer = vec![0; 16 * 1024];
    let mut record = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut result = std::ptr::null_mut();
    let status = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            record.as_mut_ptr(),
            buffer.as_mut_ptr(),
            buffer.len(),
            &mut result,
        )
    };
    if status != 0 || result.is_null() {
        return None;
    }
    let record = unsafe { record.assume_init() };
    let name = unsafe { CStr::from_ptr(record.pw_name) };
    let name = name.to_str().ok()?;
    if name.is_empty() || name.chars().any(char::is_control) {
        None
    } else {
        Some(name.to_owned())
    }
}
