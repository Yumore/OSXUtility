use app_core::error::AppError;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash,
    BCryptGetProperty, BCryptHashData, BCryptOpenAlgorithmProvider, BCRYPT_ALG_HANDLE,
    BCRYPT_HASH_HANDLE, BCRYPT_OBJECT_LENGTH, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS,
    BCRYPT_SHA256_ALGORITHM,
};

pub fn sha256_file(path: &Path) -> Result<String, AppError> {
    sha256_file_cancellable(path, None)?
        .ok_or_else(|| AppError::new("文件哈希计算被取消。").at_stage("校验文件"))
}

pub fn sha256_file_cancellable(
    path: &Path,
    cancellation: Option<&app_core::cancellation::CancellationToken>,
) -> Result<Option<String>, AppError> {
    let mut file = File::open(path)
        .map_err(|error| AppError::new(format!("打开文件失败：{error}")).at_stage("校验文件"))?;
    let mut algorithm = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut algorithm,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .map_err(|error| crypto_error("打开 SHA-256 算法失败", error))?;
    }

    let result = hash_reader_cancellable(&mut file, algorithm, cancellation);
    unsafe {
        let _ = BCryptCloseAlgorithmProvider(algorithm, 0);
    }
    result
}

pub fn sha256_bytes(bytes: &[u8]) -> Result<String, AppError> {
    let mut algorithm = BCRYPT_ALG_HANDLE::default();
    unsafe {
        BCryptOpenAlgorithmProvider(
            &mut algorithm,
            BCRYPT_SHA256_ALGORITHM,
            None,
            BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
        )
        .map_err(|error| crypto_error("打开 SHA-256 算法失败", error))?;
    }
    let result = hash_reader_cancellable(&mut Cursor::new(bytes), algorithm, None)?
        .ok_or_else(|| AppError::new("内存哈希计算被取消。"))?;
    unsafe {
        let _ = BCryptCloseAlgorithmProvider(algorithm, 0);
    }
    Ok(result)
}

fn hash_reader_cancellable(
    reader: &mut impl Read,
    algorithm: BCRYPT_ALG_HANDLE,
    cancellation: Option<&app_core::cancellation::CancellationToken>,
) -> Result<Option<String>, AppError> {
    let mut object_length_bytes = [0u8; 4];
    let mut bytes_written = 0u32;
    unsafe {
        BCryptGetProperty(
            algorithm,
            BCRYPT_OBJECT_LENGTH,
            Some(&mut object_length_bytes),
            &mut bytes_written,
            0,
        )
        .map_err(|error| crypto_error("读取 SHA-256 对象大小失败", error))?;
    }
    if bytes_written != object_length_bytes.len() as u32 {
        return Err(AppError::new("SHA-256 对象大小无效。").at_stage("校验文件"));
    }
    let object_length = u32::from_le_bytes(object_length_bytes) as usize;
    let mut object = vec![0u8; object_length];
    let mut hash = BCRYPT_HASH_HANDLE::default();
    unsafe {
        BCryptCreateHash(algorithm, &mut hash, Some(&mut object), None, 0)
            .map_err(|error| crypto_error("创建 SHA-256 哈希失败", error))?;
    }

    let hash_result = feed_and_finish_hash(reader, hash, cancellation);
    unsafe {
        let _ = BCryptDestroyHash(hash);
    }
    hash_result
}

fn feed_and_finish_hash(
    reader: &mut impl Read,
    hash: BCRYPT_HASH_HANDLE,
    cancellation: Option<&app_core::cancellation::CancellationToken>,
) -> Result<Option<String>, AppError> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancellation.is_some_and(app_core::cancellation::CancellationToken::is_cancelled) {
            return Ok(None);
        }
        let count = reader.read(&mut buffer).map_err(|error| {
            AppError::new(format!("读取文件失败：{error}")).at_stage("校验文件")
        })?;
        if count == 0 {
            break;
        }
        unsafe {
            BCryptHashData(hash, &buffer[..count], 0)
                .map_err(|error| crypto_error("计算 SHA-256 哈希失败", error))?;
        }
    }

    let mut digest = [0u8; 32];
    unsafe {
        BCryptFinishHash(hash, &mut digest, 0)
            .map_err(|error| crypto_error("完成 SHA-256 哈希失败", error))?;
    }
    Ok(Some(
        digest.iter().map(|byte| format!("{byte:02x}")).collect(),
    ))
}

fn crypto_error(message: &str, error: windows::core::Error) -> AppError {
    AppError::new(format!("{message}：{error}")).with_native_code(error.code().0 as i64)
}

#[cfg(test)]
mod tests {
    use super::{sha256_bytes, sha256_file};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_file_path() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after Unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("antidefender-sha256-{stamp}.tmp"))
    }

    #[test]
    fn computes_known_sha256_digest() {
        let path = temporary_file_path();
        fs::write(&path, b"abc").expect("write fixture");
        let digest = sha256_file(&path).expect("hash fixture");
        fs::remove_file(path).expect("remove fixture");
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn computes_known_sha256_digest_for_bytes() {
        assert_eq!(
            sha256_bytes(b"abc").expect("hash bytes"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
