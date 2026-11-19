use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const ENCRYPTED_PREFIX: &str = "v1:enc:";
const MAX_LOCAL_STATE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_SESSION_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;
const NONCE_LENGTH: usize = 12;
const TAG_LENGTH: usize = 16;
const MAX_SESSION_PAYLOAD_ENCODED_BYTES: usize =
    (3 + NONCE_LENGTH + MAX_SESSION_PAYLOAD_BYTES + TAG_LENGTH + 2) / 3 * 4;

struct ElectronV10Parts<'a> {
    nonce: &'a [u8],
    ciphertext: &'a [u8],
    tag: &'a [u8],
}

pub fn decrypt_api_key(stored: &str, electron_user_data: &Path) -> Result<String, String> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    let Some(encoded) = stored.strip_prefix(ENCRYPTED_PREFIX) else {
        // Kudu's settings-store preserves legacy plaintext values and encrypts them on next write.
        return Ok(stored.to_owned());
    };
    // Upstream settings-store treats an unreadable encrypted value as unset, which allows
    // the user to link again and replace a damaged or profile-incompatible saved key.
    let result = (|| {
        let sealed = decode_base64(encoded)?;
        let parts = split_electron_v10(&sealed)?;
        let master_key = load_master_key(electron_user_data, false)?;
        let plaintext = aes_gcm_decrypt(&master_key, parts.nonce, parts.ciphertext, parts.tag)?;
        String::from_utf8(plaintext)
            .map_err(|_| "Kudu Cloud safeStorage 密钥不是有效 UTF-8。".to_owned())
    })();
    Ok(result.unwrap_or_default())
}

pub fn encrypt_api_key(plain: &str, electron_user_data: &Path) -> Result<String, String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    let master_key = load_master_key(electron_user_data, true)?;
    let mut nonce = [0u8; NONCE_LENGTH];
    getrandom::fill(&mut nonce)
        .map_err(|error| format!("生成 Kudu Cloud 加密随机数失败：{error}"))?;
    let (ciphertext, tag) = aes_gcm_encrypt(&master_key, &nonce, plain.as_bytes())?;
    let mut sealed = Vec::with_capacity(3 + nonce.len() + ciphertext.len() + tag.len());
    sealed.extend_from_slice(b"v10");
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(&ciphertext);
    sealed.extend_from_slice(&tag);
    Ok(format!("{ENCRYPTED_PREFIX}{}", encode_base64(&sealed)))
}

pub fn decrypt_session_payload(stored: &str, electron_user_data: &Path) -> Result<String, String> {
    let encoded = stored
        .strip_prefix(ENCRYPTED_PREFIX)
        .ok_or_else(invalid_session_payload)?;
    if encoded.len() > MAX_SESSION_PAYLOAD_ENCODED_BYTES {
        return Err(invalid_session_payload());
    }
    let sealed = decode_base64(encoded).map_err(|_| invalid_session_payload())?;
    let parts = split_electron_v10(&sealed).map_err(|_| invalid_session_payload())?;
    if parts.ciphertext.len() > MAX_SESSION_PAYLOAD_BYTES {
        return Err(invalid_session_payload());
    }
    let master_key = load_master_key(electron_user_data, false)?;
    let plaintext = aes_gcm_decrypt(&master_key, parts.nonce, parts.ciphertext, parts.tag)?;
    if plaintext.len() > MAX_SESSION_PAYLOAD_BYTES {
        return Err(invalid_session_payload());
    }
    String::from_utf8(plaintext).map_err(|_| invalid_session_payload())
}

pub fn encrypt_session_payload(
    plaintext: &str,
    electron_user_data: &Path,
) -> Result<String, String> {
    let bytes = plaintext.as_bytes();
    if bytes.len() > MAX_SESSION_PAYLOAD_BYTES {
        return Err(invalid_session_payload());
    }
    let master_key = load_master_key(electron_user_data, true)?;
    let mut nonce = [0u8; NONCE_LENGTH];
    getrandom::fill(&mut nonce)
        .map_err(|error| format!("生成 Kudu session payload 加密随机数失败：{error}"))?;
    let (ciphertext, tag) = aes_gcm_encrypt(&master_key, &nonce, bytes)?;
    let mut sealed = Vec::with_capacity(3 + nonce.len() + ciphertext.len() + tag.len());
    sealed.extend_from_slice(b"v10");
    sealed.extend_from_slice(&nonce);
    sealed.extend_from_slice(&ciphertext);
    sealed.extend_from_slice(&tag);
    Ok(format!("{ENCRYPTED_PREFIX}{}", encode_base64(&sealed)))
}

fn invalid_session_payload() -> String {
    "Kudu session payload 格式无效或超过 2 MiB。".to_owned()
}

fn split_electron_v10(sealed: &[u8]) -> Result<ElectronV10Parts<'_>, String> {
    if sealed.len() < 3 + NONCE_LENGTH + TAG_LENGTH || &sealed[..3] != b"v10" {
        return Err("Kudu Cloud 加密密钥格式不兼容；请重新关联设备。".to_owned());
    }
    let nonce_end = 3 + NONCE_LENGTH;
    let tag_start = sealed.len() - TAG_LENGTH;
    Ok(ElectronV10Parts {
        nonce: &sealed[3..nonce_end],
        ciphertext: &sealed[nonce_end..tag_start],
        tag: &sealed[tag_start..],
    })
}

fn load_master_key(user_data: &Path, create_if_missing: bool) -> Result<Vec<u8>, String> {
    let path = user_data.join("Local State");
    let mut state = read_local_state(&path, create_if_missing)?;
    let stored_key = state
        .pointer("/os_crypt/encrypted_key")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    if let Some(stored_key) = stored_key {
        let decoded = decode_base64(stored_key)?;
        let protected = decoded
            .strip_prefix(b"DPAPI")
            .ok_or_else(|| "Kudu Local State 中的 Electron DPAPI 密钥格式无效。".to_owned())?;
        let key = dpapi_unprotect(protected)?;
        if key.len() != 32 {
            return Err("Kudu Local State 中的 Electron AES 密钥长度无效。".to_owned());
        }
        return Ok(key);
    }
    if !create_if_missing {
        return Err(
            "找不到 Kudu Electron safeStorage 主密钥；请在原 Kudu 用户配置下重新关联。".to_owned(),
        );
    }

    let mut key = vec![0u8; 32];
    getrandom::fill(&mut key)
        .map_err(|error| format!("生成 Electron safeStorage 主密钥失败：{error}"))?;
    let protected = dpapi_protect(&key)?;
    let mut chromium_key = b"DPAPI".to_vec();
    chromium_key.extend_from_slice(&protected);
    set_nested_string(
        &mut state,
        &["os_crypt", "encrypted_key"],
        &encode_base64(&chromium_key),
    )?;
    write_local_state(&path, &state)?;
    Ok(key)
}

fn read_local_state(path: &Path, missing_is_empty: bool) -> Result<Value, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && missing_is_empty => {
            return Ok(json!({}));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err("找不到 Kudu Electron Local State 文件。".to_owned());
        }
        Err(error) => return Err(format!("读取 Kudu Electron Local State 失败：{error}")),
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_LOCAL_STATE_BYTES
    {
        return Err("Kudu Electron Local State 不是受支持的普通文件或超过 16 MiB。".to_owned());
    }
    let bytes =
        fs::read(path).map_err(|error| format!("读取 Kudu Electron Local State 失败：{error}"))?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Kudu Electron Local State JSON 无效：{error}"))?;
    if !value.is_object() {
        return Err("Kudu Electron Local State 顶层必须是对象。".to_owned());
    }
    Ok(value)
}

fn write_local_state(path: &Path, state: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|error| format!("序列化 Kudu Electron Local State 失败：{error}"))?;
    if bytes.len() as u64 > MAX_LOCAL_STATE_BYTES {
        return Err("Kudu Electron Local State 超过 16 MiB，拒绝写入。".to_owned());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Kudu Electron Local State 缺少父目录。".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("创建 Kudu 用户数据目录失败：{error}"))?;
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("Kudu Electron Local State 不是受支持的普通文件。".to_owned());
        }
    }
    let temp = PathBuf::from(format!("{}.{}.tmp", path.display(), std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|error| format!("创建 Electron Local State 临时文件失败：{error}"))?;
    let result = (|| {
        file.write_all(&bytes)
            .map_err(|error| format!("写入 Electron Local State 失败：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("同步 Electron Local State 失败：{error}"))?;
        drop(file);
        fs::rename(&temp, path).map_err(|error| format!("替换 Electron Local State 失败：{error}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn set_nested_string(root: &mut Value, keys: &[&str], value: &str) -> Result<(), String> {
    let mut current = root
        .as_object_mut()
        .ok_or_else(|| "Kudu Electron Local State 顶层必须是对象。".to_owned())?;
    for key in &keys[..keys.len() - 1] {
        let entry = current
            .entry((*key).to_owned())
            .or_insert_with(|| json!({}));
        current = entry
            .as_object_mut()
            .ok_or_else(|| format!("Kudu Electron Local State 的 {key} 字段不是对象。"))?;
    }
    current.insert(
        keys[keys.len() - 1].to_owned(),
        Value::String(value.to_owned()),
    );
    Ok(())
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        output.push(TABLE[(a >> 2) as usize] as char);
        output.push(TABLE[(((a & 0x03) << 4) | (b >> 4)) as usize] as char);
        output.push(if chunk.len() > 1 {
            TABLE[(((b & 0x0f) << 2) | (c >> 6)) as usize] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            TABLE[(c & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    output
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    if input.len() % 4 != 0 || input.len() > 32 * 1024 * 1024 {
        return Err("Electron safeStorage Base64 密钥长度无效。".to_owned());
    }
    let mut output = Vec::with_capacity(input.len() / 4 * 3);
    for (index, chunk) in input.as_bytes().chunks_exact(4).enumerate() {
        let final_chunk = index + 1 == input.len() / 4;
        let a = base64_value(chunk[0]).ok_or_else(invalid_base64)?;
        let b = base64_value(chunk[1]).ok_or_else(invalid_base64)?;
        let c = if chunk[2] == b'=' {
            if !final_chunk || chunk[3] != b'=' || b & 0x0f != 0 {
                return Err(invalid_base64());
            }
            0
        } else {
            base64_value(chunk[2]).ok_or_else(invalid_base64)?
        };
        let d = if chunk[3] == b'=' {
            if !final_chunk || c & 0x03 != 0 {
                return Err(invalid_base64());
            }
            0
        } else {
            base64_value(chunk[3]).ok_or_else(invalid_base64)?
        };
        output.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            output.push((b << 4) | (c >> 2));
        }
        if chunk[3] != b'=' {
            output.push((c << 6) | d);
        }
    }
    Ok(output)
}

fn base64_value(value: u8) -> Option<u8> {
    match value {
        b'A'..=b'Z' => Some(value - b'A'),
        b'a'..=b'z' => Some(value - b'a' + 26),
        b'0'..=b'9' => Some(value - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn invalid_base64() -> String {
    "Electron safeStorage Base64 密钥无效。".to_owned()
}

#[cfg(windows)]
fn cng_error(operation: &str, error: windows::core::Error) -> String {
    format!("{operation} (CNG status 0x{:08X})", error.code().0 as u32)
}

#[cfg(windows)]
fn dpapi_unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows::Win32::System::Memory::LocalFree;

    if ciphertext.is_empty() || ciphertext.len() > u32::MAX as usize {
        return Err("Electron DPAPI 主密钥数据长度无效。".to_owned());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if !ok.as_bool() {
        return Err(format!(
            "无法解密 Kudu Electron DPAPI 主密钥：{}",
            windows::core::Error::from_win32()
        ));
    }
    let result =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    let _ = unsafe { LocalFree(windows::Win32::Foundation::HLOCAL(output.pbData as isize)) };
    Ok(result)
}

#[cfg(not(windows))]
fn dpapi_unprotect(_ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    Err("Electron Windows safeStorage 密钥仅支持 Windows DPAPI。".to_owned())
}

#[cfg(windows)]
fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows::Win32::System::Memory::LocalFree;

    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext
            .len()
            .try_into()
            .map_err(|_| "Electron DPAPI 主密钥数据过大。")?,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if !ok.as_bool() {
        return Err(format!(
            "无法保护 Kudu Electron DPAPI 主密钥：{}",
            windows::core::Error::from_win32()
        ));
    }
    let result =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    let _ = unsafe { LocalFree(windows::Win32::Foundation::HLOCAL(output.pbData as isize)) };
    Ok(result)
}

#[cfg(not(windows))]
fn dpapi_protect(_plaintext: &[u8]) -> Result<Vec<u8>, String> {
    Err("Electron Windows safeStorage 密钥仅支持 Windows DPAPI。".to_owned())
}

#[cfg(windows)]
fn aes_gcm_encrypt(
    key: &[u8],
    nonce: &[u8],
    plaintext: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), String> {
    use windows::Win32::Security::Cryptography::*;
    if key.len() != 32 || nonce.len() != NONCE_LENGTH || plaintext.len() > u32::MAX as usize {
        return Err("Electron AES-GCM 密钥、随机数或明文长度无效。".to_owned());
    }
    let mut algorithm = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut algorithm,
            BCRYPT_AES_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
    }
    .map_err(|error| cng_error("打开 Windows AES-GCM 加密器失败", error))?;
    let mut mode = "ChainingModeGCM\0"
        .encode_utf16()
        .flat_map(u16::to_ne_bytes)
        .collect::<Vec<_>>();
    let mode_result = unsafe { BCryptSetProperty(algorithm, BCRYPT_CHAINING_MODE, &mode, 0) }
        .map_err(|error| cng_error("设置 Windows AES-GCM 模式失败", error));
    mode.fill(0);
    if let Err(error) = mode_result {
        let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
        return Err(error);
    }
    let mut key_handle = BCRYPT_KEY_HANDLE::default();
    let key_result =
        unsafe { BCryptGenerateSymmetricKey(algorithm, &mut key_handle, None, key, 0) }
            .map_err(|error| cng_error("创建 Electron AES-GCM 密钥失败", error));
    if let Err(error) = key_result {
        let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
        return Err(error);
    }
    let mut tag = vec![0u8; TAG_LENGTH];
    let auth = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_ptr() as *mut u8,
        cbNonce: nonce.len() as u32,
        pbAuthData: std::ptr::null_mut(),
        cbAuthData: 0,
        pbTag: tag.as_mut_ptr(),
        cbTag: tag.len() as u32,
        pbMacContext: std::ptr::null_mut(),
        cbMacContext: 0,
        cbAAD: 0,
        cbData: 0,
        dwFlags: 0,
    };
    let mut ciphertext = vec![0u8; plaintext.len()];
    let mut written = 0u32;
    let result = unsafe {
        BCryptEncrypt(
            key_handle,
            Some(plaintext),
            Some((&auth as *const BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO).cast()),
            None,
            Some(&mut ciphertext),
            &mut written,
            BCRYPT_FLAGS(0),
        )
    }
    .map_err(|error| cng_error("Electron AES-GCM 加密失败", error));
    let _ = unsafe { BCryptDestroyKey(key_handle) };
    let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
    result?;
    ciphertext.truncate(written as usize);
    Ok((ciphertext, tag))
}

#[cfg(not(windows))]
fn aes_gcm_encrypt(
    _key: &[u8],
    _nonce: &[u8],
    _plaintext: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), String> {
    Err("Electron Windows safeStorage AES-GCM 仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn aes_gcm_decrypt(
    key: &[u8],
    nonce: &[u8],
    ciphertext: &[u8],
    tag: &[u8],
) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::*;
    if key.len() != 32
        || nonce.len() != NONCE_LENGTH
        || tag.len() != TAG_LENGTH
        || ciphertext.len() > u32::MAX as usize
    {
        return Err("Electron AES-GCM 密钥、随机数、标签或密文长度无效。".to_owned());
    }
    let mut algorithm = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut algorithm,
            BCRYPT_AES_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
    }
    .map_err(|error| cng_error("打开 Windows AES-GCM 解密器失败", error))?;
    let mut mode = "ChainingModeGCM\0"
        .encode_utf16()
        .flat_map(u16::to_ne_bytes)
        .collect::<Vec<_>>();
    let mode_result = unsafe { BCryptSetProperty(algorithm, BCRYPT_CHAINING_MODE, &mode, 0) }
        .map_err(|error| cng_error("设置 Windows AES-GCM 模式失败", error));
    mode.fill(0);
    if let Err(error) = mode_result {
        let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
        return Err(error);
    }
    let mut key_handle = BCRYPT_KEY_HANDLE::default();
    let key_result =
        unsafe { BCryptGenerateSymmetricKey(algorithm, &mut key_handle, None, key, 0) }
            .map_err(|error| cng_error("打开 Electron AES-GCM 密钥失败", error));
    if let Err(error) = key_result {
        let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
        return Err(error);
    }
    let mut tag = tag.to_vec();
    let mut plaintext = vec![0u8; ciphertext.len()];
    let auth = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_ptr() as *mut u8,
        cbNonce: nonce.len() as u32,
        pbAuthData: std::ptr::null_mut(),
        cbAuthData: 0,
        pbTag: tag.as_mut_ptr(),
        cbTag: tag.len() as u32,
        pbMacContext: std::ptr::null_mut(),
        cbMacContext: 0,
        cbAAD: 0,
        cbData: 0,
        dwFlags: 0,
    };
    let mut written = 0u32;
    let result = unsafe {
        BCryptDecrypt(
            key_handle,
            Some(ciphertext),
            Some((&auth as *const BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO).cast()),
            None,
            Some(&mut plaintext),
            &mut written,
            BCRYPT_FLAGS(0),
        )
    }
    .map_err(|error| cng_error("Electron AES-GCM 解密或认证失败", error));
    let _ = unsafe { BCryptDestroyKey(key_handle) };
    let _ = unsafe { BCryptCloseAlgorithmProvider(algorithm, 0) };
    tag.fill(0);
    result?;
    plaintext.truncate(written as usize);
    Ok(plaintext)
}

#[cfg(not(windows))]
fn aes_gcm_decrypt(
    _key: &[u8],
    _nonce: &[u8],
    _ciphertext: &[u8],
    _tag: &[u8],
) -> Result<Vec<u8>, String> {
    Err("Electron Windows safeStorage AES-GCM 仅支持 Windows。".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{decode_base64, encode_base64, split_electron_v10};
    use std::path::Path;

    #[cfg(windows)]
    use super::{aes_gcm_decrypt, aes_gcm_encrypt, decrypt_api_key, encrypt_api_key};

    #[test]
    fn damaged_electron_ciphertext_matches_upstream_unset_behavior() {
        assert_eq!(
            super::decrypt_api_key("v1:enc:not-base64", Path::new("unused")).unwrap(),
            ""
        );
    }

    #[test]
    fn safe_storage_base64_matches_node_buffer_encoding() {
        for bytes in [b"abc".as_slice(), b"f", b"fo", b"hello electron"] {
            let encoded = encode_base64(bytes);
            assert_eq!(
                decode_base64(&encoded).unwrap_or_else(|error| panic!("{encoded}: {error}")),
                bytes
            );
        }
        assert_eq!(encode_base64(b"abc"), "YWJj");
        assert_eq!(encode_base64(b"f"), "Zg==");
    }

    #[test]
    fn rejects_noncanonical_or_malformed_base64() {
        assert!(decode_base64("YW=J").is_err());
        assert!(decode_base64("Zg=A").is_err());
        assert!(decode_base64("Zh==").is_err());
        assert!(decode_base64("not base64").is_err());
    }

    #[test]
    fn electron_v10_envelope_is_nonce_ciphertext_then_gcm_tag() {
        let mut value = b"v10".to_vec();
        value.extend_from_slice(&[1; 12]);
        value.extend_from_slice(b"ciphertext");
        value.extend_from_slice(&[2; 16]);
        let parts = split_electron_v10(&value).unwrap();
        assert_eq!(parts.nonce, &[1; 12]);
        assert_eq!(parts.ciphertext, b"ciphertext");
        assert_eq!(parts.tag, &[2; 16]);
        assert!(split_electron_v10(b"v11abcdefghijklmno").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_cng_aes_gcm_round_trips_and_rejects_a_tampered_tag() {
        let key = [0x31; 32];
        let nonce = [0x42; 12];
        let plaintext = b"Kudu Electron safeStorage compatibility";
        let (ciphertext, mut tag) = aes_gcm_encrypt(&key, &nonce, plaintext).unwrap();
        assert_eq!(
            aes_gcm_decrypt(&key, &nonce, &ciphertext, &tag).unwrap(),
            plaintext
        );
        tag[0] ^= 1;
        assert!(aes_gcm_decrypt(&key, &nonce, &ciphertext, &tag).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn safe_storage_round_trips_through_dpapi_and_preserves_local_state_fields() {
        use serde_json::json;
        use std::fs;
        use std::time::{SystemTime, UNIX_EPOCH};

        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "antidefender-kudu-safe-storage-{}-{suffix}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("Local State"),
            serde_json::to_vec(&json!({"profile":{"preserve":true}})).unwrap(),
        )
        .unwrap();

        let encrypted = encrypt_api_key("kudu_live_1234567890", &root).unwrap();
        assert!(encrypted.starts_with("v1:enc:"));
        assert_eq!(
            decrypt_api_key(&encrypted, &root).unwrap(),
            "kudu_live_1234567890"
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(
                &fs::read(root.join("Local State")).unwrap()
            )
            .unwrap()["profile"]["preserve"],
            true
        );

        fs::remove_dir_all(root).unwrap();
    }
}
