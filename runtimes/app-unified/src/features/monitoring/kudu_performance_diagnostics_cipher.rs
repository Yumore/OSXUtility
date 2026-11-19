use app_integration::DiagnosticSessionCipher;

#[cfg(unix)]
use zeroize::{Zeroize, Zeroizing};

#[cfg(windows)]
pub(crate) struct PlatformDiagnosticCipher;

#[cfg(windows)]
impl DiagnosticSessionCipher for PlatformDiagnosticCipher {
    fn seal(&self, plaintext_json: &str) -> Result<Vec<u8>, String> {
        app_platform_windows::WindowsKuduSettingsStore
            .encrypt_session_payload(plaintext_json)
            .map(String::into_bytes)
    }

    fn open(&self, ciphertext: &[u8]) -> Result<String, String> {
        let stored = std::str::from_utf8(ciphertext)
            .map_err(|_| "Encrypted diagnostic recording is invalid.".to_owned())?;
        app_platform_windows::WindowsKuduSettingsStore.decrypt_session_payload(stored)
    }
}

#[cfg(unix)]
pub(crate) struct PlatformDiagnosticCipher {
    gate: std::sync::Mutex<()>,
}

#[cfg(unix)]
impl PlatformDiagnosticCipher {
    pub(crate) fn new() -> Self {
        Self {
            gate: std::sync::Mutex::new(()),
        }
    }

    fn key(&self) -> Result<Zeroizing<Vec<u8>>, String> {
        const KEY_NAME: &str = "kudu-diagnostics-session-key";
        const KEY_BYTES: usize = 32;

        let _guard = self
            .gate
            .lock()
            .map_err(|_| "Diagnostic encryption key is unavailable.".to_owned())?;
        if let Some(key) = app_platform_posix::PosixSecretStore
            .get(KEY_NAME)
            .map_err(|_| "Diagnostic encryption key is unavailable.".to_owned())?
        {
            if key.len() != KEY_BYTES {
                return Err("Diagnostic encryption key is invalid.".to_owned());
            }
            return Ok(key);
        }

        let mut key = Zeroizing::new(vec![0_u8; KEY_BYTES]);
        getrandom::fill(&mut key)
            .map_err(|_| "Could not create a diagnostic encryption key.".to_owned())?;
        app_platform_posix::PosixSecretStore
            .set(KEY_NAME, &key)
            .map_err(|_| "The operating system could not store the diagnostic key.".to_owned())?;
        let saved = app_platform_posix::PosixSecretStore
            .get(KEY_NAME)
            .map_err(|_| "Could not verify the diagnostic encryption key.".to_owned())?
            .ok_or_else(|| "Could not verify the diagnostic encryption key.".to_owned())?;
        if saved.len() != KEY_BYTES {
            return Err("Diagnostic encryption key is invalid.".to_owned());
        }
        Ok(saved)
    }
}

#[cfg(unix)]
impl Default for PlatformDiagnosticCipher {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(unix)]
impl DiagnosticSessionCipher for PlatformDiagnosticCipher {
    fn seal(&self, plaintext_json: &str) -> Result<Vec<u8>, String> {
        use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};

        const MAGIC: &[u8; 8] = b"ODIAG001";
        const AAD: &[u8] = b"OSXUtility-KuduDiagnostics-v1";
        let key = self.key()?;
        let unbound = UnboundKey::new(&aead::AES_256_GCM, &key)
            .map_err(|_| "Diagnostic encryption key is invalid.".to_owned())?;
        let cipher = LessSafeKey::new(unbound);
        let mut nonce = [0_u8; 12];
        getrandom::fill(&mut nonce)
            .map_err(|_| "Could not create a diagnostic encryption nonce.".to_owned())?;
        let mut ciphertext = plaintext_json.as_bytes().to_vec();
        cipher
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(AAD),
                &mut ciphertext,
            )
            .map_err(|_| "Could not encrypt the diagnostic recording.".to_owned())?;

        let mut envelope = Vec::with_capacity(MAGIC.len() + nonce.len() + ciphertext.len());
        envelope.extend_from_slice(MAGIC);
        envelope.extend_from_slice(&nonce);
        envelope.extend_from_slice(&ciphertext);
        Ok(envelope)
    }

    fn open(&self, ciphertext: &[u8]) -> Result<String, String> {
        use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};

        const MAGIC: &[u8; 8] = b"ODIAG001";
        const AAD: &[u8] = b"OSXUtility-KuduDiagnostics-v1";
        const NONCE_BYTES: usize = 12;
        const TAG_BYTES: usize = 16;
        if ciphertext.len() < MAGIC.len() + NONCE_BYTES + TAG_BYTES
            || ciphertext.get(..MAGIC.len()) != Some(MAGIC)
        {
            return Err("Encrypted diagnostic recording is invalid.".to_owned());
        }
        let key = self.key()?;
        let unbound = UnboundKey::new(&aead::AES_256_GCM, &key)
            .map_err(|_| "Diagnostic encryption key is invalid.".to_owned())?;
        let cipher = LessSafeKey::new(unbound);
        let nonce_start = MAGIC.len();
        let nonce_end = nonce_start + NONCE_BYTES;
        let mut nonce = [0_u8; NONCE_BYTES];
        nonce.copy_from_slice(&ciphertext[nonce_start..nonce_end]);
        let mut plaintext = Zeroizing::new(ciphertext[nonce_end..].to_vec());
        let opened = cipher
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(AAD),
                &mut plaintext,
            )
            .map_err(|_| "Could not decrypt the diagnostic recording.".to_owned())?;
        let result = std::str::from_utf8(opened)
            .map(str::to_owned)
            .map_err(|_| "Decrypted diagnostic recording is invalid.".to_owned());
        plaintext.zeroize();
        result
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) struct PlatformDiagnosticCipher;

#[cfg(not(any(unix, windows)))]
impl DiagnosticSessionCipher for PlatformDiagnosticCipher {
    fn seal(&self, _plaintext_json: &str) -> Result<Vec<u8>, String> {
        Err("Encrypted diagnostic storage is unsupported on this platform.".to_owned())
    }

    fn open(&self, _ciphertext: &[u8]) -> Result<String, String> {
        Err("Encrypted diagnostic storage is unsupported on this platform.".to_owned())
    }
}
