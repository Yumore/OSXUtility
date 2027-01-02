//! Keep bytes read by codecs bound to the preview. Staging and publication share a filesystem.
use super::{check_cancelled, CancellationToken};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

pub(super) type Fingerprint = [u8; 32];

pub(super) struct CheckedReader {
    file: io::Take<File>,
    hash: Sha256,
    length: u64,
}

impl CheckedReader {
    pub(super) fn open(path: &Path, size: u64) -> Result<Self, String> {
        let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !meta.is_file()
            || meta.len() != size
            || path.canonicalize().map_err(|e| e.to_string())? != path
        {
            return Err(format!("Archive input changed: {}", path.display()));
        }
        let file = File::open(path).map_err(|e| e.to_string())?;
        let opened = file.metadata().map_err(|e| e.to_string())?;
        if !opened.is_file() || opened.len() != size {
            return Err("Archive input changed while opening.".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (opened.dev(), opened.ino()) != (meta.dev(), meta.ino()) {
                return Err("Archive input was replaced while opening.".into());
            }
        }
        Ok(Self {
            file: file.take(size.saturating_add(1)),
            hash: Sha256::new(),
            length: size,
        })
    }

    pub(super) fn finish(self) -> Result<Fingerprint, String> {
        if self.file.limit() != 1
            || self
                .file
                .get_ref()
                .metadata()
                .map_err(|e| e.to_string())?
                .len()
                != self.length
        {
            return Err("Archive input size changed while reading.".into());
        }
        Ok(self.hash.finalize().into())
    }

    pub(super) fn verify(self, expected: &Fingerprint) -> Result<(), String> {
        if &self.finish()? != expected {
            return Err("Input changed during compression. Preview it again.".into());
        }
        Ok(())
    }
}

impl Read for CheckedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
}

pub(super) fn fingerprint(
    path: &Path,
    cancel: Option<&CancellationToken>,
    mut output: impl Write,
) -> Result<Fingerprint, String> {
    let size = fs::symlink_metadata(path).map_err(|e| e.to_string())?.len();
    let mut reader = CheckedReader::open(path, size)?;
    let mut buffer = [0; 65536];
    loop {
        check_cancelled(cancel)?;
        let n = reader
            .read(&mut buffer)
            .map_err(|e| format!("Could not read archive input: {e}"))?;
        if n == 0 {
            break;
        }
        output
            .write_all(&buffer[..n])
            .map_err(|e| format!("Could not stage archive input: {e}"))?;
    }
    reader.finish()
}

pub(super) fn staging(parent: &Path) -> Result<tempfile::TempDir, String> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".osxutility-archive-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder
        .tempdir_in(parent)
        .map_err(|e| format!("Could not stage archive: {e}"))
}

// The destination may appear after the UI check. Never fall back to an overwriting rename.
pub(super) fn publish(
    source: &Path,
    target: &Path,
    cancel: &CancellationToken,
) -> Result<(), String> {
    check_cancelled(Some(cancel))?;
    #[cfg(unix)]
    let ok = {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let from = CString::new(source.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let to = CString::new(target.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: both NUL-terminated paths remain alive for the call.
        #[cfg(target_os = "macos")]
        let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
        #[cfg(target_os = "linux")]
        let result = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        result == 0
    };
    #[cfg(windows)]
    let ok = {
        use std::os::windows::ffi::OsStrExt;
        use windows::{core::PCWSTR, Win32::Storage::FileSystem::MoveFileW};
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let (from, to) = (wide(source), wide(target));
        // SAFETY: both buffers are live and terminated. MoveFileW rejects existing targets.
        unsafe { MoveFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr())).as_bool() }
    };
    if !ok {
        return Err(format!(
            "Could not publish archive output without replacement: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}
