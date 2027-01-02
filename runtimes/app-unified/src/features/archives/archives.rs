use crate::zstd_reader::ZstdStreamReader;
pub use app_core::cancellation::CancellationToken;
use brotli_decompressor::Decompressor as BrotliDecoder;
use bzip2::read::MultiBzDecoder;
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use hadris_iso::file::EntryType as IsoEntryType;
use hadris_iso::read::{DirEntry as IsoDirEntry, IsoImage};
use lz4_flex::frame::FrameDecoder;
use lzma_rust2::{Action as LzipAction, LzipStream, LzmaReader, Status as LzipStatus, XzReader};
use rars::{
    ArchiveReadOptions as RarReadOptions, ArchiveReader as RarArchiveReader, ReadCancellation,
};
use sevenz_rust2::{
    ArchiveEntry as SevenZipEntry, ArchiveReader as SevenZipReader, Error as SevenZipError,
    Password as SevenZipPassword,
};
use snap::read::FrameDecoder as SnappyDecoder;
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Instant;
use zip::write::SimpleFileOptions;
use zip::ZipArchive;
use zip::ZipWriter;

#[path = "apple_archive.rs"]
mod apple_archive;
#[cfg(target_os = "macos")]
#[path = "default_handler_macos.rs"]
pub(crate) mod default_handler_macos;
#[path = "verified_io.rs"]
mod verified_io;
use verified_io::{fingerprint, CheckedReader, Fingerprint};
#[path = "wim.rs"]
mod wim;

const MAX_ENTRIES: usize = 100_000;
const MAX_COMPRESSION_INPUTS: usize = 256;
const MAX_EXPANDED_BYTES: u64 = 100 * 1024 * 1024 * 1024;
const MAX_CODEC_MEMORY_KIB: u32 = 256 * 1024;
const MAX_RAR_HEADER_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RAR_VOLUME_COUNT: usize = 64;
const MAX_RAR_VOLUME_INPUT_BYTES: u64 = 1024 * 1024 * 1024 * 1024;
const MAX_RAR_HEADER_COUNT: u64 = MAX_ENTRIES as u64 * 2 + 2;
const RAR15_END_NEXT_VOLUME: u16 = 0x0001;
const MAX_RAR_BUFFERED_DECODE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_RAR_READER_WORKSPACE_BYTES: u64 = MAX_CODEC_MEMORY_KIB as u64 * 1024;
const CODEC_INPUT_BUFFER_SIZE: usize = 32 * 1024;
const ISO_SECTOR_SIZE: u64 = 2048;
const MAX_ISO_PATH_TABLE_BYTES: u32 = 1024 * 1024;
const MAX_ISO_PATH_BYTES: usize = 4096;
const MAX_ISO_COMPONENT_UTF16_UNITS: usize = 255;
const MAX_ISO_DIRECTORY_DEPTH: usize = 256;
const MAX_ISO_MANIFEST_BYTES: usize = 16 * 1024 * 1024;
const ZIP_STAGING_FILE_ATTEMPTS: usize = 128;
const ZIP_AES_FIXED_OVERHEAD_BYTES: u64 = 12;

static NEXT_ZIP_STAGING_FILE_ID: AtomicU64 = AtomicU64::new(1);

struct StagedZipOutput {
    directory: PathBuf,
    path: PathBuf,
    file: Option<File>,
}

fn create_private_temp_directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn create_private_exclusive_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

impl StagedZipOutput {
    fn create() -> Result<Self, String> {
        let temp_dir = std::env::temp_dir();
        for _ in 0..ZIP_STAGING_FILE_ATTEMPTS {
            let id = NEXT_ZIP_STAGING_FILE_ID.fetch_add(1, Ordering::Relaxed);
            let directory =
                temp_dir.join(format!(".osxutility-zip-aes-{}-{id}", std::process::id()));
            match create_private_temp_directory(&directory) {
                Ok(()) => {
                    let path = directory.join("output.tmp");
                    match create_private_exclusive_file(&path) {
                        Ok(file) => {
                            return Ok(Self {
                                directory,
                                path,
                                file: Some(file),
                            });
                        }
                        Err(error) => {
                            let _ = fs::remove_dir(&directory);
                            return Err(format!(
                                "Could not create temporary ZIP output {}: {error}",
                                path.display()
                            ));
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!(
                        "Could not create private temporary ZIP directory {}: {error}",
                        directory.display()
                    ));
                }
            }
        }
        Err("Could not reserve a private temporary ZIP output directory.".to_owned())
    }

    fn file_mut(&mut self) -> &mut File {
        self.file.as_mut().expect("staged ZIP output file is open")
    }

    fn publish(mut self, output: &Path) -> Result<(), String> {
        drop(self.file.take());
        match fs::hard_link(&self.path, output) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(format!(
                "Could not create {}: output already exists.",
                output.display()
            )),
            Err(_) => {
                let mut source = File::open(&self.path)
                    .map_err(|error| format!("Could not reopen temporary ZIP output: {error}"))?;
                let mut destination = create_private_exclusive_file(output)
                    .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
                if let Err(error) = io::copy(&mut source, &mut destination) {
                    drop(destination);
                    let _ = fs::remove_file(output);
                    return Err(format!(
                        "Could not publish authenticated ZIP output {}: {error}",
                        output.display()
                    ));
                }
                if let Err(error) = destination.flush() {
                    drop(destination);
                    let _ = fs::remove_file(output);
                    return Err(format!(
                        "Could not flush authenticated ZIP output {}: {error}",
                        output.display()
                    ));
                }
                Ok(())
            }
        }
    }
}

impl Drop for StagedZipOutput {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.directory);
    }
}

#[derive(Clone, Debug, Default)]
pub struct TaskProgress {
    pub fraction: Option<f32>,
    pub message: String,
}

pub type SharedProgress = Arc<Mutex<TaskProgress>>;

fn check_cancelled(cancel: Option<&CancellationToken>) -> Result<(), String> {
    if cancel.is_some_and(CancellationToken::is_cancelled) {
        Err("Operation cancelled by user.".to_owned())
    } else {
        Ok(())
    }
}

struct ProgressTracker {
    total: u64,
    completed: u64,
    finished: bool,
    message: String,
    cancel: CancellationToken,
    shared: SharedProgress,
    last_publish: Instant,
}

impl ProgressTracker {
    fn new(total: u64, message: &str, cancel: CancellationToken, shared: SharedProgress) -> Self {
        let mut tracker = Self {
            total,
            completed: 0,
            finished: false,
            message: message.to_owned(),
            cancel,
            shared,
            last_publish: Instant::now(),
        };
        tracker.publish(true);
        tracker
    }

    fn set_message(&mut self, message: impl Into<String>) {
        self.message = message.into();
        self.publish(true);
    }

    fn advance(&mut self, bytes: u64) {
        self.completed = self.completed.saturating_add(bytes).min(self.total);
        if self.last_publish.elapsed().as_millis() >= 150 || self.completed == self.total {
            self.publish(true);
        }
    }

    fn check_cancelled(&self) -> io::Result<()> {
        if self.cancel.is_cancelled() {
            Err(io::Error::new(io::ErrorKind::Other, "cancelled by user"))
        } else {
            Ok(())
        }
    }

    fn finish(&mut self) {
        self.completed = self.total;
        self.finished = true;
        self.message = "Finishing operation...".to_owned();
        self.publish(true);
    }

    fn publish(&mut self, force: bool) {
        if !force && self.last_publish.elapsed().as_millis() < 150 {
            return;
        }
        let fraction = if self.total == 0 {
            None
        } else if self.finished {
            Some(1.0)
        } else {
            Some((self.completed as f64 / self.total as f64).min(0.99) as f32)
        };
        let mut progress = self
            .shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        progress.fraction = fraction;
        progress.message.clone_from(&self.message);
        self.last_publish = Instant::now();
    }
}

struct ProgressReader<'a, R> {
    reader: R,
    progress: &'a mut ProgressTracker,
}

impl<R: Read> Read for ProgressReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.progress.check_cancelled()?;
        let read = self.reader.read(buffer)?;
        self.progress.advance(read as u64);
        Ok(read)
    }
}

struct CancellationReader<R> {
    reader: R,
    cancel: Option<CancellationToken>,
}

impl<R> CancellationReader<R> {
    fn new(reader: R, cancel: Option<CancellationToken>) -> Self {
        Self { reader, cancel }
    }
}

impl<R: Read> Read for CancellationReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self
            .cancel
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
        {
            return Err(io::Error::new(io::ErrorKind::Other, "cancelled by user"));
        }
        self.reader.read(buffer)
    }
}

impl<R: Seek> Seek for CancellationReader<R> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.reader.seek(position)
    }
}

struct LzipStreamReader<R> {
    reader: R,
    decoder: LzipStream,
    input: [u8; CODEC_INPUT_BUFFER_SIZE],
    input_len: usize,
    input_pos: usize,
    input_finished: bool,
    finished: bool,
}

impl<R> LzipStreamReader<R> {
    fn new(reader: R) -> Self {
        Self {
            reader,
            decoder: LzipStream::new_mem_limit(true, MAX_CODEC_MEMORY_KIB),
            input: [0; CODEC_INPUT_BUFFER_SIZE],
            input_len: 0,
            input_pos: 0,
            input_finished: false,
            finished: false,
        }
    }
}

impl<R: Read> Read for LzipStreamReader<R> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.finished {
            return Ok(0);
        }
        loop {
            if self.input_pos == self.input_len && !self.input_finished {
                self.input_len = self.reader.read(&mut self.input)?;
                self.input_pos = 0;
                self.input_finished = self.input_len == 0;
            }
            let action = if self.input_finished {
                LzipAction::Finish
            } else {
                LzipAction::Run
            };
            let result = self.decoder.process(
                &self.input[self.input_pos..self.input_len],
                output,
                action,
            )?;
            self.input_pos += result.bytes_consumed;
            if result.status == LzipStatus::StreamEnd {
                self.finished = true;
                return Ok(result.bytes_produced);
            }
            if result.bytes_produced > 0 {
                return Ok(result.bytes_produced);
            }
            if self.input_pos == self.input_len {
                if self.input_finished {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "Incomplete LZIP stream.",
                    ));
                }
                continue;
            }
            if result.bytes_consumed == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "LZIP decoder made no progress.",
                ));
            }
        }
    }
}

#[derive(Clone)]
pub struct ArchivePreview {
    pub source: PathBuf,
    pub output_dir: PathBuf,
    pub entries: Vec<String>,
    pub declared_bytes: u64,
    pub requires_password: bool,
    format: ArchiveFormat,
    wim: Option<wim::Plan>,
    apple_archive: Option<apple_archive::Plan>,
    rar_volumes: Vec<PathBuf>,
    fingerprints: Vec<Fingerprint>,
}

impl ArchivePreview {
    fn inputs(&self) -> &[PathBuf] {
        if self.rar_volumes.is_empty() {
            std::slice::from_ref(&self.source)
        } else {
            &self.rar_volumes
        }
    }

    pub fn has_zip_aes_encryption(&self) -> bool {
        self.requires_password && self.format == ArchiveFormat::Zip
    }
}

pub fn set_extraction_parent(preview: &mut ArchivePreview, parent: &Path) -> Result<(), String> {
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("Could not open the extraction folder: {error}"))?;
    if !parent.is_dir() {
        return Err("Choose an existing extraction folder.".to_owned());
    }
    let name = extraction_folder_base_name(&preview.source, preview.format);
    let destination = (0..1000)
        .map(|index| {
            if index == 0 {
                parent.join(&name)
            } else {
                parent.join(format!("{name} ({index})"))
            }
        })
        .find(|candidate| match fs::symlink_metadata(candidate) {
            Ok(_) => false,
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        })
        .ok_or("Could not find an unused extraction folder name.")?;
    preview.output_dir = destination;
    Ok(())
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ArchiveFormat {
    Zip,
    Rar,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarLzma,
    TarZstd,
    TarBrotli,
    TarSnappy,
    Gzip,
    Bzip2,
    Xz,
    Lzip,
    Lz4,
    Zstd,
    Brotli,
    Snappy,
    SevenZip,
    Iso,
    Wim,
    AppleArchive,
}

#[derive(Clone)]
pub struct CompressionPreview {
    pub sources: Vec<PathBuf>,
    pub output: PathBuf,
    pub file_count: usize,
    pub total_bytes: u64,
    pub format: CompressionFormat,
    entries: Vec<CompressionEntry>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum CompressionFormat {
    Zip,
    TarGz,
}

impl CompressionFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::TarGz => "TAR.GZ",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::TarGz => "tar.gz",
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
enum CompressionEntry {
    Directory(String),
    File {
        path: PathBuf,
        digest: Fingerprint,
        name: String,
        size: u64,
    },
}

#[cfg(test)]
fn preview_compression(
    path: &str,
    format: CompressionFormat,
) -> Result<CompressionPreview, String> {
    preview_compression_inputs(&[PathBuf::from(path)], format)
}

#[cfg(test)]
fn preview_compression_inputs(
    paths: &[PathBuf],
    format: CompressionFormat,
) -> Result<CompressionPreview, String> {
    preview_compression_inputs_with_cancel(paths, format, None)
}

pub(crate) fn preview_compression_inputs_with_cancel(
    paths: &[PathBuf],
    format: CompressionFormat,
    cancel: Option<&CancellationToken>,
) -> Result<CompressionPreview, String> {
    if paths.is_empty() {
        return Err("Choose at least one file or directory to compress.".to_owned());
    }
    if paths.len() > MAX_COMPRESSION_INPUTS {
        return Err(format!(
            "Choose no more than {MAX_COMPRESSION_INPUTS} compression inputs."
        ));
    }
    let mut sources = Vec::with_capacity(paths.len());
    for path in paths {
        let metadata = fs::symlink_metadata(path).map_err(|error| {
            format!(
                "Could not inspect compression input {}: {error}",
                path.display()
            )
        })?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "Compression input is a symbolic link: {}",
                path.display()
            ));
        }
        let source = path.canonicalize().map_err(|error| {
            format!(
                "Could not read compression input {}: {error}",
                path.display()
            )
        })?;
        if !source.is_file() && !source.is_dir() {
            return Err(format!(
                "Choose an existing file or directory to compress: {}",
                path.display()
            ));
        }
        sources.push(source);
    }
    sources.sort();
    sources.dedup();
    let mut roots: Vec<PathBuf> = Vec::with_capacity(sources.len());
    for source in sources {
        let nested_in_selected_directory = roots
            .iter()
            .any(|root| root.is_dir() && source != *root && source.starts_with(root));
        if !nested_in_selected_directory {
            roots.push(source);
        }
    }
    let source = roots
        .first()
        .ok_or("Choose at least one file or directory to compress.")?;
    let parent = source
        .parent()
        .ok_or("Compression input has no parent directory.")?;
    let name = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("Compression input name is not valid UTF-8.")?;
    let mut entries = Vec::new();
    let mut entry_names = BTreeSet::new();
    let mut file_count = 0_usize;
    let mut total_bytes = 0_u64;
    for root in &roots {
        let root_parent = root
            .parent()
            .ok_or("Compression input has no parent directory.")?;
        let mut stack = vec![root.clone()];
        while let Some(current) = stack.pop() {
            check_cancelled(cancel)?;
            if entries.len() >= MAX_ENTRIES {
                return Err("Compression input has too many entries.".to_owned());
            }
            let metadata = fs::symlink_metadata(&current)
                .map_err(|error| format!("Could not inspect {}: {error}", current.display()))?;
            let archive_name = compression_entry_name(root_parent, &current)?;
            let entry_key = archive_name.trim_end_matches('/');
            if !entry_names.insert(entry_key.to_owned()) {
                return Err(format!(
                    "Selected inputs produce a duplicate archive entry: {entry_key}"
                ));
            }
            if metadata.file_type().is_symlink() {
                return Err(format!(
                    "Compression input contains a symbolic link: {}",
                    current.display()
                ));
            }
            if metadata.is_dir() {
                entries.push(CompressionEntry::Directory(format!("{archive_name}/")));
                let mut children = fs::read_dir(&current)
                    .map_err(|error| format!("Could not read {}: {error}", current.display()))?
                    .map(|entry| entry.map(|value| value.path()))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| format!("Could not list {}: {error}", current.display()))?;
                children.sort();
                stack.extend(children.into_iter().rev());
            } else if metadata.is_file() {
                total_bytes = total_bytes
                    .checked_add(metadata.len())
                    .filter(|total| *total <= MAX_EXPANDED_BYTES)
                    .ok_or("Compression input exceeds 100 GiB.")?;
                file_count += 1;
                entries.push(CompressionEntry::File {
                    digest: fingerprint(&current, cancel, io::sink())?,
                    path: current,
                    name: archive_name,
                    size: metadata.len(),
                });
            } else {
                return Err(format!(
                    "Compression input contains an unsupported item: {}",
                    current.display()
                ));
            }
        }
    }
    let output = (0..1000)
        .map(|index| {
            if index == 0 {
                parent.join(format!("{name}.{}", format.extension()))
            } else {
                parent.join(format!("{name} ({index}).{}", format.extension()))
            }
        })
        .find(|candidate| !candidate.exists())
        .ok_or("Could not find an unused archive output name.")?;
    Ok(CompressionPreview {
        sources: roots,
        output,
        file_count,
        total_bytes,
        format,
        entries,
    })
}

pub fn set_compression_output(preview: &mut CompressionPreview, path: &Path) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()
        .map_err(|error| format!("Could not open the output folder: {error}"))?;
    if !parent.is_dir() {
        return Err("Choose an existing output folder.".to_owned());
    }
    let mut name = path
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .ok_or("Choose a valid archive output filename.")?
        .to_owned();
    let extension = format!(".{}", preview.format.extension());
    if !name.to_ascii_lowercase().ends_with(&extension) {
        name.push_str(&extension);
    }
    let output = parent.join(name);
    for source in &preview.sources {
        if output == *source || (source.is_dir() && output.starts_with(source)) {
            return Err(
                "The archive output cannot replace or be inside a selected input.".to_owned(),
            );
        }
    }
    match fs::symlink_metadata(&output) {
        Ok(_) => return Err("The selected archive output already exists.".to_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not inspect archive output: {error}")),
    }
    preview.output = output;
    Ok(())
}

#[cfg(test)]
pub fn compress(prepared: &CompressionPreview) -> Result<String, String> {
    compress_with_progress(
        prepared,
        CancellationToken::default(),
        Arc::new(Mutex::new(TaskProgress::default())),
    )
}

pub fn compress_with_progress(
    prepared: &CompressionPreview,
    cancel: CancellationToken,
    shared: SharedProgress,
) -> Result<String, String> {
    let mut progress = ProgressTracker::new(
        prepared.total_bytes,
        "Preparing archive compression...",
        cancel.clone(),
        shared,
    );
    let current =
        preview_compression_inputs_with_cancel(&prepared.sources, prepared.format, Some(&cancel))?;
    check_cancelled(Some(&cancel))?;
    if current.entries != prepared.entries
        || current.total_bytes != prepared.total_bytes
        || current.sources != prepared.sources
    {
        return Err("Compression input changed since preview; preview it again.".to_owned());
    }
    let output_parent = prepared
        .output
        .parent()
        .ok_or("Archive output has no parent directory.")?
        .canonicalize()
        .map_err(|error| format!("Could not open archive output folder: {error}"))?;
    if output_parent != prepared.output.parent().unwrap_or_else(|| Path::new(".")) {
        return Err("Archive output folder changed since preview.".to_owned());
    }
    if prepared.output.exists() {
        return Err("Archive output already exists; choose another name.".to_owned());
    }
    let stage = verified_io::staging(&output_parent)?;
    let path = stage.path().join("payload");
    let output = create_private_exclusive_file(&path).map_err(|e| e.to_string())?;
    progress.set_message("Compressing archive...");
    match prepared.format {
        CompressionFormat::Zip => write_zip(output, &prepared.entries, &mut progress),
        CompressionFormat::TarGz => write_tar_gz(output, &prepared.entries, &mut progress),
    }?;
    verified_io::publish(&path, &prepared.output, &cancel)?;
    progress.finish();
    Ok(format!(
        "Compressed {} files to {}",
        prepared.file_count,
        prepared.output.display()
    ))
}

fn write_tar_gz(
    output: File,
    entries: &[CompressionEntry],
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let encoder = GzEncoder::new(output, Compression::default());
    let mut archive = tar::Builder::new(encoder);
    for entry in entries {
        progress
            .check_cancelled()
            .map_err(|error| format!("Could not continue compression: {error}"))?;
        let (name, size, mode) = match entry {
            CompressionEntry::Directory(name) => (name.as_str(), 0_u64, 0o755),
            CompressionEntry::File { name, size, .. } => (name.as_str(), *size, 0o644),
        };
        progress.set_message(format!("Compressing {name}"));
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(match entry {
            CompressionEntry::Directory(_) => tar::EntryType::Directory,
            CompressionEntry::File { .. } => tar::EntryType::Regular,
        });
        header.set_size(size);
        header.set_mode(mode);
        header.set_cksum();
        match entry {
            CompressionEntry::Directory(_) => {
                archive
                    .append_data(&mut header, name, io::empty())
                    .map_err(|error| format!("Could not add directory {name}: {error}"))?
            }
            CompressionEntry::File { path, digest, .. } => {
                let source = CheckedReader::open(path, size)?;
                let mut source = ProgressReader {
                    reader: source,
                    progress,
                };
                archive
                    .append_data(&mut header, name, &mut source)
                    .map_err(|error| format!("Could not add file {name}: {error}"))?;
                source.reader.verify(digest)?;
            }
        }
    }
    archive
        .finish()
        .map_err(|error| format!("Could not finish TAR: {error}"))?;
    progress
        .check_cancelled()
        .map_err(|error| format!("Could not finish compression: {error}"))?;
    archive
        .into_inner()
        .map_err(|error| format!("Could not close TAR: {error}"))?
        .finish()
        .map_err(|error| format!("Could not finish GZIP: {error}"))?
        .sync_all()
        .map_err(|error| format!("Could not sync TAR.GZ: {error}"))
}

fn write_zip(
    output: File,
    entries: &[CompressionEntry],
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let mut archive = ZipWriter::new(output);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for entry in entries {
        progress
            .check_cancelled()
            .map_err(|error| format!("Could not continue compression: {error}"))?;
        match entry {
            CompressionEntry::Directory(name) => {
                progress.set_message(format!("Adding directory {name}"));
                archive
                    .add_directory(name, options)
                    .map_err(|error| format!("Could not add directory {name}: {error}"))?;
            }
            CompressionEntry::File {
                path,
                name,
                size,
                digest,
            } => {
                progress.set_message(format!("Compressing {name}"));
                archive
                    .start_file(name, options)
                    .map_err(|error| format!("Could not add file {name}: {error}"))?;
                let source = CheckedReader::open(path, *size)?;
                let mut source = ProgressReader {
                    reader: source,
                    progress,
                };
                let copied = io::copy(&mut source, &mut archive)
                    .map_err(|error| format!("Could not compress {}: {error}", path.display()))?;
                source.reader.verify(digest)?;
                if copied != *size {
                    return Err(format!(
                        "Input changed during compression: {}",
                        path.display()
                    ));
                }
            }
        }
    }
    progress
        .check_cancelled()
        .map_err(|error| format!("Could not finish compression: {error}"))?;
    archive
        .finish()
        .map_err(|error| format!("Could not finish ZIP: {error}"))?
        .sync_all()
        .map_err(|error| format!("Could not sync ZIP: {error}"))
}

fn compression_entry_name(parent: &Path, path: &Path) -> Result<String, String> {
    let relative = path
        .strip_prefix(parent)
        .map_err(|error| error.to_string())?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let Component::Normal(value) = component else {
            return Err("Compression input has an unsafe relative path.".to_owned());
        };
        let text = value
            .to_str()
            .ok_or("Compression input path is not valid UTF-8.")?;
        if text.is_empty() || text.ends_with([' ', '.']) || text.contains(['\\', ':', '\0']) {
            return Err(format!("Compression input has an unsafe name: {text}"));
        }
        parts.push(text);
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
pub fn preview(path: &str) -> Result<ArchivePreview, String> {
    preview_with_cancel_and_password(path, None, &[])
}

pub(crate) fn supports_archive_path(path: &Path) -> bool {
    archive_format(path).is_some()
}

fn archive_format(path: &Path) -> Option<ArchiveFormat> {
    let lowercase = path.file_name()?.to_str()?.to_ascii_lowercase();
    Some(
        if lowercase.ends_with(".tar.lzma") || lowercase.ends_with(".tlz") {
            ArchiveFormat::TarLzma
        } else if lowercase.ends_with(".tar.xz") || lowercase.ends_with(".txz") {
            ArchiveFormat::TarXz
        } else if lowercase.ends_with(".tar.zstd")
            || lowercase.ends_with(".tar.zst")
            || lowercase.ends_with(".tzst")
        {
            ArchiveFormat::TarZstd
        } else if lowercase.ends_with(".tar.brotli") || lowercase.ends_with(".tar.br") {
            ArchiveFormat::TarBrotli
        } else if lowercase.ends_with(".tar.snappy") || lowercase.ends_with(".tar.sz") {
            ArchiveFormat::TarSnappy
        } else if lowercase.ends_with(".7z") {
            ArchiveFormat::SevenZip
        } else if lowercase.ends_with(".rar") {
            ArchiveFormat::Rar
        } else if lowercase.ends_with(".wim") || lowercase.ends_with(".esd") {
            ArchiveFormat::Wim
        } else if lowercase.ends_with(".aar") {
            ArchiveFormat::AppleArchive
        } else if lowercase.ends_with(".iso") {
            ArchiveFormat::Iso
        } else if lowercase.ends_with(".tar.gz") || lowercase.ends_with(".tgz") {
            ArchiveFormat::TarGz
        } else if lowercase.ends_with(".tar.bz2")
            || lowercase.ends_with(".tbz")
            || lowercase.ends_with(".tbz2")
        {
            ArchiveFormat::TarBz2
        } else if lowercase.ends_with(".tar") {
            ArchiveFormat::Tar
        } else if lowercase.ends_with(".xz") {
            ArchiveFormat::Xz
        } else if lowercase.ends_with(".lzip") || lowercase.ends_with(".lz") {
            ArchiveFormat::Lzip
        } else if lowercase.ends_with(".lz4") {
            ArchiveFormat::Lz4
        } else if lowercase.ends_with(".zstd") || lowercase.ends_with(".zst") {
            ArchiveFormat::Zstd
        } else if lowercase.ends_with(".brotli") || lowercase.ends_with(".br") {
            ArchiveFormat::Brotli
        } else if lowercase.ends_with(".snappy") || lowercase.ends_with(".sz") {
            ArchiveFormat::Snappy
        } else if lowercase.ends_with(".gzip") || lowercase.ends_with(".gz") {
            ArchiveFormat::Gzip
        } else if lowercase.ends_with(".bzip2") || lowercase.ends_with(".bz2") {
            ArchiveFormat::Bzip2
        } else if lowercase.ends_with(".zipx")
            || lowercase.ends_with(".zip")
            || lowercase.ends_with(".jar")
        {
            ArchiveFormat::Zip
        } else {
            return None;
        },
    )
}

pub(crate) fn preview_with_cancel_and_password(
    path: &str,
    cancel: Option<&CancellationToken>,
    password: &[u8],
) -> Result<ArchivePreview, String> {
    let mut plan = inspect_archive(path, cancel, password)?;
    plan.fingerprints = plan
        .inputs()
        .iter()
        .map(|p| fingerprint(p, cancel, io::sink()))
        .collect::<Result<_, _>>()?;
    Ok(plan)
}

fn inspect_archive(
    path: &str,
    cancel: Option<&CancellationToken>,
    password: &[u8],
) -> Result<ArchivePreview, String> {
    let source = Path::new(path)
        .canonicalize()
        .map_err(|error| format!("Could not open archive: {error}"))?;
    if !source.is_file() {
        return Err(
                "Choose an existing ZIP, ZIPX, JAR, RAR, WIM, ESD, AAR, GZIP, BZIP2, XZ, LZIP, LZ4, ZSTD, BROTLI, SNAPPY, 7Z, ISO, TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST, TAR.BR, or TAR.SZ file."
                .to_owned(),
        );
    }
    let format = archive_format(&source).ok_or_else(|| {
        "Only ZIP, ZIPX, JAR, RAR, WIM, ESD, AAR, GZIP, BZIP2, XZ, LZIP, LZ4, ZSTD, BROTLI, SNAPPY, 7Z, ISO, TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST, TAR.BR, and TAR.SZ archives are supported."
            .to_owned()
    })?;
    match format {
        ArchiveFormat::Zip => preview_zip(source, cancel),
        ArchiveFormat::Rar => {
            preview_rar(source, cancel, (!password.is_empty()).then_some(password))
        }
        ArchiveFormat::SevenZip => preview_sevenz(source, cancel),
        ArchiveFormat::Wim => {
            let (wim, entries, declared_bytes) = wim::preview(&source, cancel)?;
            Ok(ArchivePreview {
                output_dir: extraction_folder(&source, ArchiveFormat::Wim)?,
                source,
                entries,
                declared_bytes,
                requires_password: false,
                format: ArchiveFormat::Wim,
                wim: Some(wim),
                apple_archive: None,
                rar_volumes: Vec::new(),
                fingerprints: Vec::new(),
            })
        }
        ArchiveFormat::AppleArchive => {
            let (apple_archive, entries, declared_bytes) = apple_archive::preview(&source, cancel)?;
            Ok(ArchivePreview {
                output_dir: extraction_folder(&source, ArchiveFormat::AppleArchive)?,
                source,
                entries,
                declared_bytes,
                requires_password: false,
                format: ArchiveFormat::AppleArchive,
                wim: None,
                apple_archive: Some(apple_archive),
                rar_volumes: Vec::new(),
                fingerprints: Vec::new(),
            })
        }
        ArchiveFormat::Iso => preview_iso(source, cancel),
        ArchiveFormat::Tar
        | ArchiveFormat::TarGz
        | ArchiveFormat::TarBz2
        | ArchiveFormat::TarXz
        | ArchiveFormat::TarLzma
        | ArchiveFormat::TarZstd
        | ArchiveFormat::TarBrotli => preview_tar(source, format, cancel),
        ArchiveFormat::TarSnappy => preview_tar(source, format, cancel),
        ArchiveFormat::Gzip => preview_gzip(source, cancel),
        ArchiveFormat::Bzip2 => preview_bzip2(source, cancel),
        ArchiveFormat::Xz => preview_xz(source, cancel),
        ArchiveFormat::Lzip => preview_lzip(source, cancel),
        ArchiveFormat::Lz4 => preview_lz4(source, cancel),
        ArchiveFormat::Zstd => preview_zstd(source, cancel),
        ArchiveFormat::Brotli => preview_brotli(source, cancel),
        ArchiveFormat::Snappy => preview_snappy(source, cancel),
    }
}

fn preview_gzip(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = gzip_output_name(&source)?;
    let file =
        File::open(&source).map_err(|error| format!("Could not read GZIP archive: {error}"))?;
    preview_single_stream(
        source,
        ArchiveFormat::Gzip,
        name,
        MultiGzDecoder::new(file),
        cancel,
        "GZIP",
    )
}

fn preview_bzip2(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = bzip2_output_name(&source)?;
    let file =
        File::open(&source).map_err(|error| format!("Could not read BZIP2 archive: {error}"))?;
    preview_single_stream(
        source,
        ArchiveFormat::Bzip2,
        name,
        MultiBzDecoder::new(file),
        cancel,
        "BZIP2",
    )
}

fn preview_xz(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = xz_output_name(&source)?;
    let file =
        File::open(&source).map_err(|error| format!("Could not read XZ archive: {error}"))?;
    preview_single_stream(
        source,
        ArchiveFormat::Xz,
        name,
        XzReader::new_mem_limit(file, true, MAX_CODEC_MEMORY_KIB),
        cancel,
        "XZ",
    )
}

fn preview_lzip(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = lzip_output_name(&source)?;
    let file =
        File::open(&source).map_err(|error| format!("Could not read LZIP archive: {error}"))?;
    preview_single_stream(
        source,
        ArchiveFormat::Lzip,
        name,
        LzipStreamReader::new(file),
        cancel,
        "LZIP",
    )
}

fn preview_lz4(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = lz4_output_name(&source)?;
    let file =
        File::open(&source).map_err(|error| format!("Could not read LZ4 archive: {error}"))?;
    if file
        .metadata()
        .map_err(|error| format!("Could not inspect LZ4 archive: {error}"))?
        .len()
        == 0
    {
        return Err("Invalid LZ4 archive: the file is empty.".into());
    }
    preview_single_stream(
        source,
        ArchiveFormat::Lz4,
        name,
        FrameDecoder::new(file),
        cancel,
        "LZ4",
    )
}

fn preview_zstd(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = zstd_output_name(&source)?;
    let file = File::open(&source)
        .map_err(|error| format!("Could not read Zstandard archive: {error}"))?;
    if file
        .metadata()
        .map_err(|error| format!("Could not inspect Zstandard archive: {error}"))?
        .len()
        == 0
    {
        return Err("Invalid Zstandard archive: the file is empty.".into());
    }
    let decoder = ZstdStreamReader::new(
        file,
        u64::from(MAX_CODEC_MEMORY_KIB) * 1024,
        cancel.cloned(),
    )
    .map_err(|error| format!("Invalid Zstandard archive: {error}"))?;
    preview_single_stream(
        source,
        ArchiveFormat::Zstd,
        name,
        decoder,
        cancel,
        "Zstandard",
    )
}

fn preview_brotli(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = brotli_output_name(&source)?;
    let file =
        File::open(&source).map_err(|error| format!("Could not read Brotli archive: {error}"))?;
    if file
        .metadata()
        .map_err(|error| format!("Could not inspect Brotli archive: {error}"))?
        .len()
        == 0
    {
        return Err("Invalid Brotli archive: the file is empty.".into());
    }
    preview_single_stream(
        source,
        ArchiveFormat::Brotli,
        name,
        BrotliDecoder::new(file, CODEC_INPUT_BUFFER_SIZE),
        cancel,
        "Brotli",
    )
}

fn preview_snappy(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let name = snappy_output_name(&source)?;
    let file =
        File::open(&source).map_err(|error| format!("Could not read Snappy archive: {error}"))?;
    if file
        .metadata()
        .map_err(|error| format!("Could not inspect Snappy archive: {error}"))?
        .len()
        == 0
    {
        return Err("Invalid Snappy archive: the file is empty.".into());
    }
    preview_single_stream(
        source,
        ArchiveFormat::Snappy,
        name,
        SnappyDecoder::new(BufReader::with_capacity(CODEC_INPUT_BUFFER_SIZE, file)),
        cancel,
        "Snappy",
    )
}

fn preview_sevenz(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let reader = open_sevenz_reader(&source, cancel.cloned())?;
    let files = &reader.archive().files;
    if files.len() > MAX_ENTRIES {
        return Err("Archive has too many entries.".to_owned());
    }
    let mut entries = Vec::with_capacity(files.len());
    let mut names = BTreeSet::new();
    let mut declared_bytes = 0_u64;
    for entry in files {
        check_cancelled(cancel)?;
        if entry.is_anti_item() {
            return Err("Archive contains an unsupported anti-item.".to_owned());
        }
        if entry.is_directory() && (entry.has_stream() || entry.size() != 0) {
            return Err("Archive contains a directory with unexpected data.".to_owned());
        }
        let relative = safe_sevenz_path(entry)?;
        let key = relative.to_string_lossy().to_lowercase();
        if !names.insert(key) {
            return Err(format!(
                "Archive contains a duplicate path: {}",
                relative.display()
            ));
        }
        if !entry.is_directory() {
            declared_bytes = declared_bytes
                .checked_add(entry.size())
                .filter(|total| *total <= MAX_EXPANDED_BYTES)
                .ok_or("Archive expands beyond the 100 GiB limit.")?;
        }
        entries.push(relative.display().to_string());
    }
    Ok(ArchivePreview {
        output_dir: extraction_folder(&source, ArchiveFormat::SevenZip)?,
        source,
        entries,
        declared_bytes,
        requires_password: false,
        format: ArchiveFormat::SevenZip,
        wim: None,
        apple_archive: None,
        rar_volumes: Vec::new(),
        fingerprints: Vec::new(),
    })
}

struct RarCancellationBridge {
    cancellation: ReadCancellation,
    stop: ReadCancellation,
    watcher: Option<std::thread::JoinHandle<()>>,
}

impl RarCancellationBridge {
    fn new(cancel: Option<&CancellationToken>) -> Self {
        let cancellation = ReadCancellation::new();
        let stop = ReadCancellation::new();
        let watcher = cancel.map(|cancel| {
            let app_cancel = cancel.clone();
            let rar_cancel = cancellation.clone();
            let stop_watcher = stop.clone();
            std::thread::spawn(move || {
                while !stop_watcher.is_cancelled() {
                    if app_cancel.is_cancelled() {
                        rar_cancel.cancel();
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            })
        });
        Self {
            cancellation,
            stop,
            watcher,
        }
    }

    fn parse_options_with_password<'a>(
        &'a self,
        password: Option<&'a [u8]>,
        volume_count: usize,
    ) -> RarReadOptions<'a> {
        let volume_count = volume_count.max(1) as u64;
        RarReadOptions::with_optional_password(password)
            .with_cancellation(&self.cancellation)
            .with_max_header_count((MAX_RAR_HEADER_COUNT / volume_count).max(2))
            .with_max_header_bytes((MAX_RAR_HEADER_BYTES / volume_count).max(1024))
    }

    fn extraction_options<'a>(
        &'a self,
        password: Option<&'a [u8]>,
        volume_count: usize,
    ) -> RarReadOptions<'a> {
        self.parse_options_with_password(password, volume_count)
            .with_max_member_output_bytes(MAX_EXPANDED_BYTES)
            .with_max_total_output_bytes(MAX_EXPANDED_BYTES)
            .with_max_reader_workspace_bytes(MAX_RAR_READER_WORKSPACE_BYTES)
            .with_rar50_dictionary_size_limit(MAX_RAR_READER_WORKSPACE_BYTES)
            .with_rar50_buffered_decode_limit(MAX_RAR_BUFFERED_DECODE_BYTES)
    }
}

impl Drop for RarCancellationBridge {
    fn drop(&mut self) {
        self.stop.cancel();
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

fn read_rar_archive(
    source: &Path,
    bridge: &RarCancellationBridge,
    password: Option<&[u8]>,
) -> Result<rars::Archive, String> {
    read_rar_archive_with_volume_count(source, bridge, password, 1)
}

fn read_rar_archive_with_volume_count(
    source: &Path,
    bridge: &RarCancellationBridge,
    password: Option<&[u8]>,
    volume_count: usize,
) -> Result<rars::Archive, String> {
    RarArchiveReader::read_path_with_options(
        source,
        bridge.parse_options_with_password(password, volume_count),
    )
    .map_err(rar_error_message)
}

fn rar_error_message(error: rars::Error) -> String {
    match error.kind() {
        rars::ErrorKind::PasswordRequired => "RAR archive requires a password.".to_owned(),
        rars::ErrorKind::BadPassword => {
            "RAR password is incorrect or archive data is corrupt.".to_owned()
        }
        _ => format!("Could not read RAR archive: {error}"),
    }
}

fn rar_extraction_error_message(error: rars::Error) -> String {
    match error.kind() {
        rars::ErrorKind::PasswordRequired => "RAR archive requires a password.".to_owned(),
        rars::ErrorKind::BadPassword => {
            "RAR password is incorrect or archive data is corrupt.".to_owned()
        }
        _ => format!("Could not extract RAR archive: {error}"),
    }
}

fn rar_archive_is_multivolume(archive: &rars::Archive) -> bool {
    match archive {
        rars::Archive::Rar13(archive) => archive.main.is_volume(),
        rars::Archive::Rar15To40(archive) => archive.main.is_volume(),
        rars::Archive::Rar50Plus(archive) => archive.main.is_volume(),
        _ => true,
    }
}

fn rar_archive_has_next_volume(archive: &rars::Archive) -> Option<bool> {
    match archive {
        rars::Archive::Rar13(_) => None,
        rars::Archive::Rar15To40(archive) => {
            archive.blocks.iter().rev().find_map(|block| match block {
                rars::rar15_40::Block::End(end) => Some(end.flags & RAR15_END_NEXT_VOLUME != 0),
                _ => None,
            })
        }
        rars::Archive::Rar50Plus(archive) => {
            archive.blocks.iter().rev().find_map(|block| match block {
                rars::rar50::Block::End(end) => Some(end.has_next_volume()),
                _ => None,
            })
        }
        _ => None,
    }
}

fn rar_part_filename_pattern(filename: &str) -> Option<(String, String, usize, String, u32)> {
    if !filename.to_ascii_lowercase().ends_with(".rar") {
        return None;
    }
    let stem_end = filename.len().checked_sub(4)?;
    let stem = &filename[..stem_end];
    let marker = stem.to_ascii_lowercase().rfind(".part")?;
    let digits = &stem[marker + 5..];
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let index = digits.parse().ok()?;
    Some((
        stem[..marker].to_owned(),
        stem[marker..marker + 5].to_owned(),
        digits.len(),
        filename[stem_end..].to_owned(),
        index,
    ))
}

fn rar_volume_candidate_path(source: &Path, index: usize) -> Result<PathBuf, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("RAR volume filename cannot be represented safely as Unicode.")?;
    if let Some((prefix, marker, width, extension, _)) = rar_part_filename_pattern(filename) {
        let part_number = index + 2;
        return Ok(
            source.with_file_name(format!("{prefix}{marker}{part_number:0width$}{extension}"))
        );
    }
    let letter_offset = index / 100;
    let letter = b'r'
        .checked_add(u8::try_from(letter_offset).map_err(|_| "RAR volume sequence is too long.")?)
        .filter(|letter| *letter <= b'z')
        .ok_or("RAR volume sequence is too long.")?;
    let mut extension = format!("{}{number:02}", char::from(letter), number = index % 100);
    if source
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| {
            value
                .chars()
                .all(|character| character.is_ascii_uppercase())
        })
    {
        extension.make_ascii_uppercase();
    }
    Ok(source.with_extension(extension))
}

fn existing_rar_volume_path(source: &Path, candidate: &Path) -> Result<Option<PathBuf>, String> {
    let metadata = match fs::symlink_metadata(candidate) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not inspect RAR volume: {error}")),
    };
    if !metadata.file_type().is_file() {
        return Err("RAR volume is not a regular file.".to_owned());
    }
    if metadata.len() > MAX_RAR_VOLUME_INPUT_BYTES {
        return Err("RAR volume set exceeds the 1 TiB input limit.".to_owned());
    }
    let canonical = candidate
        .canonicalize()
        .map_err(|error| format!("Could not open RAR volume: {error}"))?;
    if canonical.parent() != source.parent() {
        return Err("RAR volume is outside the selected archive folder.".to_owned());
    }
    Ok(Some(canonical))
}

fn rar_volume_paths(source: &Path) -> Result<Vec<PathBuf>, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("RAR volume filename cannot be represented safely as Unicode.")?;
    if rar_part_filename_pattern(filename).is_some_and(|(_, _, _, _, index)| index != 1) {
        return Err("Select the first RAR volume to preview the archive.".to_owned());
    }
    if fs::metadata(source)
        .map_err(|error| format!("Could not inspect RAR volume: {error}"))?
        .len()
        > MAX_RAR_VOLUME_INPUT_BYTES
    {
        return Err("RAR volume set exceeds the 1 TiB input limit.".to_owned());
    }
    let mut paths = vec![source.to_path_buf()];
    let mut total_bytes = fs::metadata(source)
        .map_err(|error| format!("Could not inspect RAR volume: {error}"))?
        .len();
    for index in 0..MAX_RAR_VOLUME_COUNT.saturating_sub(1) {
        let candidate = rar_volume_candidate_path(source, index)?;
        let Some(path) = existing_rar_volume_path(source, &candidate)? else {
            break;
        };
        total_bytes = total_bytes
            .checked_add(
                fs::metadata(&path)
                    .map_err(|error| format!("Could not inspect RAR volume: {error}"))?
                    .len(),
            )
            .ok_or("RAR volume set exceeds the 1 TiB input limit.")?;
        if total_bytes > MAX_RAR_VOLUME_INPUT_BYTES {
            return Err("RAR volume set exceeds the 1 TiB input limit.".to_owned());
        }
        paths.push(path);
    }
    if paths.len() > MAX_RAR_VOLUME_COUNT {
        return Err("RAR volume set has too many parts.".to_owned());
    }
    let next_candidate = rar_volume_candidate_path(source, paths.len() - 1)?;
    if existing_rar_volume_path(source, &next_candidate)?.is_some() {
        return Err("RAR volume set has too many parts.".to_owned());
    }
    Ok(paths)
}

fn read_rar_volume_set(
    source: &Path,
    bridge: &RarCancellationBridge,
    password: Option<&[u8]>,
    cancel: Option<&CancellationToken>,
) -> Result<(Vec<PathBuf>, Vec<rars::Archive>), String> {
    let first = read_rar_archive(source, bridge, password)?;
    check_cancelled(cancel)?;
    if !rar_archive_is_multivolume(&first) {
        return Ok((vec![source.to_path_buf()], vec![first]));
    }
    drop(first);
    let paths = rar_volume_paths(source)?;
    let volume_count = paths.len();
    let mut archives = Vec::with_capacity(volume_count);
    for path in &paths {
        check_cancelled(cancel)?;
        archives.push(read_rar_archive_with_volume_count(
            path,
            bridge,
            password,
            volume_count,
        )?);
    }
    let first_family = archives
        .first()
        .map(rars::Archive::family)
        .ok_or("RAR volume set is empty.")?;
    if archives
        .iter()
        .any(|archive| archive.family() != first_family || !rar_archive_is_multivolume(archive))
    {
        return Err("RAR volume set contains an incompatible part.".to_owned());
    }
    match archives.first() {
        Some(rars::Archive::Rar15To40(first)) if !first.main.is_first_volume() => {
            return Err("Select the first RAR volume to preview the archive.".to_owned());
        }
        _ => {}
    }
    if let Some(rars::Archive::Rar15To40(_)) = archives.first() {
        if archives.iter().skip(1).any(|archive| match archive {
            rars::Archive::Rar15To40(archive) => archive.main.is_first_volume(),
            _ => true,
        }) {
            return Err("RAR volume set contains an incompatible part.".to_owned());
        }
    }
    if let Some(rars::Archive::Rar50Plus(first)) = archives.first() {
        if first.main.volume_number.is_some_and(|number| number != 0) {
            return Err("Select the first RAR volume to preview the archive.".to_owned());
        }
        for (index, archive) in archives.iter().enumerate() {
            let rars::Archive::Rar50Plus(archive) = archive else {
                return Err("RAR volume set contains an incompatible part.".to_owned());
            };
            let expected = first
                .main
                .volume_number
                .and_then(|number| number.checked_add(index as u64));
            if archive.main.volume_number != expected {
                return Err("RAR volume numbers are missing or out of order.".to_owned());
            }
        }
    }
    for (index, archive) in archives.iter().enumerate() {
        if let Some(has_next) = rar_archive_has_next_volume(archive) {
            if has_next != (index + 1 < archives.len()) {
                return Err(if has_next {
                    "RAR volume is missing; keep every part in the same folder.".to_owned()
                } else {
                    "RAR volume set contains an unexpected extra part.".to_owned()
                });
            }
        }
    }
    Ok((paths, archives))
}

fn rar_member_name(member: &rars::ArchiveMember) -> Result<Vec<u8>, String> {
    let decoded = member
        .decoded_name(None)
        .map_err(|error| format!("Could not decode RAR entry name: {error}"))?;
    let bytes = if member.meta.family == rars::ArchiveFamily::Rar50Plus
        && member.meta.attr_source() == rars::AttrSource::Unix
    {
        rars::filename::decode_rar50(&decoded).into_owned()
    } else {
        decoded.into_owned()
    };
    Ok(bytes)
}

fn rar_extracted_name(
    family: rars::ArchiveFamily,
    entry: &rars::ExtractedEntryMeta,
) -> Result<Vec<u8>, String> {
    let decoded = rars::filename::decoded_name(&entry.name, entry.name_is_unicode, None)
        .map_err(|error| format!("Could not decode RAR entry name: {error}"))?;
    let bytes = if family == rars::ArchiveFamily::Rar50Plus
        && entry.attr_source == rars::AttrSource::Unix
    {
        rars::filename::decode_rar50(&decoded).into_owned()
    } else {
        decoded.into_owned()
    };
    Ok(bytes)
}

fn safe_rar_attributes(source: rars::AttrSource, attributes: u64, directory: bool) -> bool {
    match source {
        rars::AttrSource::Dos => attributes & 0x0400 == 0,
        rars::AttrSource::Unix => {
            let file_type = attributes & 0o170000;
            file_type == 0 || file_type == if directory { 0o040000 } else { 0o100000 }
        }
        rars::AttrSource::Unknown => attributes == 0,
        _ => false,
    }
}

fn safe_rar_path(name: &[u8], directory: bool) -> Result<PathBuf, String> {
    let name = std::str::from_utf8(name)
        .map_err(|_| "RAR entry filename cannot be represented safely as Unicode.")?;
    if name.is_empty() || name.contains(['\\', ':', '\0']) || name.starts_with('/') {
        return Err(format!("RAR entry has an unsafe path: {name}"));
    }
    let trimmed = if directory {
        name.trim_end_matches('/')
    } else {
        name
    };
    let mut relative = PathBuf::new();
    for component in trimmed.split('/') {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.ends_with([' ', '.'])
            || is_reserved_windows_component(component)
        {
            return Err(format!("RAR entry has an unsafe path: {name}"));
        }
        relative.push(component);
    }
    if relative.as_os_str().is_empty() {
        return Err("RAR entry has an empty path.".to_owned());
    }
    Ok(relative)
}

fn rar_archive_entries(
    archives: &[rars::Archive],
    cancel: Option<&CancellationToken>,
) -> Result<(Vec<String>, u64, bool), String> {
    let members = if archives.len() > 1 || archives.first().is_some_and(rar_archive_is_multivolume)
    {
        rars::volume_members(archives).map_err(rar_error_message)?
    } else {
        archives
            .first()
            .ok_or("RAR archive is empty.")?
            .members()
            .collect()
    };
    if archives.len() > 1
        && members
            .iter()
            .any(|member| member.meta.is_split_before || member.meta.is_split_after)
    {
        return Err(
            "RAR entry continues in another volume, but the volume set is incomplete.".to_owned(),
        );
    }
    let mut entries = Vec::new();
    let mut names = BTreeSet::new();
    let mut declared_bytes = 0_u64;
    let mut requires_password = false;
    for member in members {
        check_cancelled(cancel)?;
        let meta = &member.meta;
        if meta.is_redirection {
            return Err(format!(
                "RAR archive contains a link or redirection: {}",
                member.meta.name_lossy()
            ));
        }
        if meta.is_encrypted {
            requires_password = true;
        }
        if meta.is_split_before || meta.is_split_after {
            return Err(
                "RAR entry continues in another volume, but the volume set is incomplete."
                    .to_owned(),
            );
        }
        if meta.is_directory && meta.unpacked_size != 0 {
            return Err("RAR archive contains a directory with unexpected data.".to_owned());
        }
        if !safe_rar_attributes(meta.attr_source(), meta.file_attr, meta.is_directory) {
            return Err(format!(
                "RAR archive contains a special filesystem entry: {}",
                member.meta.name_lossy()
            ));
        }
        if entries.len() >= MAX_ENTRIES {
            return Err("Archive has too many entries.".to_owned());
        }
        let name = rar_member_name(&member)?;
        let relative = safe_rar_path(&name, meta.is_directory)?;
        let display_name = relative.to_string_lossy().into_owned();
        let key = display_name.to_lowercase();
        if !names.insert(key) {
            return Err(format!("Archive contains a duplicate path: {display_name}"));
        }
        if !meta.is_directory {
            declared_bytes = declared_bytes
                .checked_add(meta.unpacked_size)
                .filter(|total| *total <= MAX_EXPANDED_BYTES)
                .ok_or("Archive expands beyond the 100 GiB limit.")?;
        }
        entries.push(display_name);
    }
    Ok((entries, declared_bytes, requires_password))
}

fn preview_rar(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
    password: Option<&[u8]>,
) -> Result<ArchivePreview, String> {
    let bridge = RarCancellationBridge::new(cancel);
    let (rar_volumes, archives) = read_rar_volume_set(&source, &bridge, password, cancel)?;
    check_cancelled(cancel)?;
    let (entries, declared_bytes, requires_password) = rar_archive_entries(&archives, cancel)?;
    Ok(ArchivePreview {
        output_dir: extraction_folder(&source, ArchiveFormat::Rar)?,
        source,
        entries,
        declared_bytes,
        requires_password,
        format: ArchiveFormat::Rar,
        wim: None,
        apple_archive: None,
        rar_volumes,
        fingerprints: Vec::new(),
    })
}

fn preview_iso(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let (entries, declared_bytes) = walk_iso_image(&source, cancel, |_, _, _, _, _| Ok(()))?;
    Ok(ArchivePreview {
        output_dir: extraction_folder(&source, ArchiveFormat::Iso)?,
        source,
        entries,
        declared_bytes,
        requires_password: false,
        format: ArchiveFormat::Iso,
        wim: None,
        apple_archive: None,
        rar_volumes: Vec::new(),
        fingerprints: Vec::new(),
    })
}

fn walk_iso_image<F>(
    source: &Path,
    cancel: Option<&CancellationToken>,
    mut on_entry: F,
) -> Result<(Vec<String>, u64), String>
where
    F: FnMut(&IsoImage<BufReader<File>>, &IsoDirEntry, &Path, bool, u64) -> Result<(), String>,
{
    check_cancelled(cancel)?;
    preflight_iso_path_table(source)?;
    let file = File::open(source).map_err(|error| format!("Could not read ISO image: {error}"))?;
    let image = IsoImage::open(BufReader::with_capacity(CODEC_INPUT_BUFFER_SIZE, file))
        .map_err(|error| format!("Invalid or unsupported ISO image: {error}"))?;
    let root = image
        .root_dirs()
        .try_best_choice()
        .ok_or("ISO image contains no readable directory tree.")?;
    let root_type = root.entry_type();
    let root_ref = root.dir_ref();
    let mut pending = vec![(root_ref, PathBuf::new(), 0_usize)];
    let mut scheduled_directories = BTreeSet::new();
    scheduled_directories.insert((root_ref.extent.0, root_ref.size));
    let mut path_keys = BTreeSet::new();
    let mut entries = Vec::new();
    let mut manifest_bytes = 0_usize;
    let mut declared_bytes = 0_u64;

    while let Some((directory_ref, parent, depth)) = pending.pop() {
        check_cancelled(cancel)?;
        let directory = image.open_dir(directory_ref);
        for item in directory.entries() {
            check_cancelled(cancel)?;
            let entry = item.map_err(|error| format!("Could not read ISO directory: {error}"))?;
            if entry.is_special() {
                continue;
            }
            if entries.len() >= MAX_ENTRIES {
                return Err("ISO image has too many entries.".to_owned());
            }
            if entry.has_associated_file() {
                return Err("ISO image contains an unsupported associated file.".to_owned());
            }
            let is_directory = entry.is_directory();
            validate_iso_entry_type(&entry, is_directory)?;
            let component = iso_component_name(&entry, root_type)?;
            let relative = parent.join(component);
            let relative_name = iso_relative_name(&relative)?;
            if relative_name.len() > MAX_ISO_PATH_BYTES {
                return Err("ISO image contains a path longer than 4096 bytes.".to_owned());
            }
            if !path_keys.insert(relative_name.to_lowercase()) {
                return Err(format!(
                    "ISO image contains a duplicate path: {relative_name}"
                ));
            }
            let manifest_name = if is_directory {
                format!("{relative_name}/")
            } else {
                relative_name
            };
            manifest_bytes = manifest_bytes
                .checked_add(manifest_name.len())
                .filter(|total| *total <= MAX_ISO_MANIFEST_BYTES)
                .ok_or("ISO image directory listing exceeds the 16 MiB safety limit.")?;
            let size = if is_directory { 0 } else { entry.total_size() };
            if !is_directory {
                declared_bytes = declared_bytes
                    .checked_add(size)
                    .filter(|total| *total <= MAX_EXPANDED_BYTES)
                    .ok_or("ISO image expands beyond the 100 GiB limit.")?;
            }
            let child_directory = if is_directory {
                let next_depth = depth + 1;
                if next_depth > MAX_ISO_DIRECTORY_DEPTH {
                    return Err("ISO image directory nesting exceeds 256 levels.".to_owned());
                }
                let child = entry
                    .as_dir_ref(&image)
                    .map_err(|error| format!("Could not open ISO directory: {error}"))?;
                if !scheduled_directories.insert((child.extent.0, child.size)) {
                    return Err(
                        "ISO image contains a cyclic or duplicate directory reference.".to_owned(),
                    );
                }
                Some((child, next_depth))
            } else {
                None
            };
            on_entry(&image, &entry, &relative, is_directory, size)?;
            entries.push(manifest_name);

            if let Some((child, next_depth)) = child_directory {
                pending.push((child, relative, next_depth));
            }
        }
    }

    Ok((entries, declared_bytes))
}

fn preflight_iso_path_table(source: &Path) -> Result<(), String> {
    const PVD_OFFSET: u64 = 16 * ISO_SECTOR_SIZE;
    const PATH_TABLE_SIZE_OFFSET: usize = 132;
    let mut file =
        File::open(source).map_err(|error| format!("Could not read ISO image: {error}"))?;
    file.seek(SeekFrom::Start(PVD_OFFSET))
        .map_err(|error| format!("Could not inspect ISO image: {error}"))?;
    let mut descriptor = [0_u8; ISO_SECTOR_SIZE as usize];
    file.read_exact(&mut descriptor)
        .map_err(|error| format!("Could not read ISO volume descriptor: {error}"))?;
    if descriptor[0] != 1 || &descriptor[1..6] != b"CD001" || descriptor[6] != 1 {
        return Err("ISO image has an invalid primary volume descriptor.".to_owned());
    }
    let little = u32::from_le_bytes(
        descriptor[PATH_TABLE_SIZE_OFFSET..PATH_TABLE_SIZE_OFFSET + 4]
            .try_into()
            .expect("fixed ISO descriptor field"),
    );
    let big = u32::from_be_bytes(
        descriptor[PATH_TABLE_SIZE_OFFSET + 4..PATH_TABLE_SIZE_OFFSET + 8]
            .try_into()
            .expect("fixed ISO descriptor field"),
    );
    if little != big {
        return Err("ISO image has an inconsistent path table size.".to_owned());
    }
    if little > MAX_ISO_PATH_TABLE_BYTES {
        return Err("ISO image path table exceeds the 1 MiB safety limit.".to_owned());
    }
    Ok(())
}

fn iso_component_name(entry: &IsoDirEntry, root_type: IsoEntryType) -> Result<String, String> {
    let name = if let Some(name) = entry
        .rrip
        .as_ref()
        .and_then(|metadata| metadata.alternate_name.as_ref())
    {
        name.clone()
    } else if matches!(root_type, IsoEntryType::Joliet { .. }) {
        let raw_name = entry.name();
        if raw_name.len() % 2 != 0 {
            return Err("ISO image contains a malformed Joliet filename.".to_owned());
        }
        let units = raw_name
            .chunks_exact(2)
            .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
            .collect::<Vec<_>>();
        String::from_utf16(&units)
            .map_err(|_| "ISO image contains an invalid Joliet filename.".to_owned())?
    } else {
        entry.display_name().into_owned()
    };
    let name = match name.rsplit_once(';') {
        Some((base, version))
            if !base.is_empty()
                && !version.is_empty()
                && version.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            base.to_owned()
        }
        _ => name,
    };
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', ':', '\0', '<', '>', '"', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || name.ends_with([' ', '.'])
        || name.encode_utf16().count() > MAX_ISO_COMPONENT_UTF16_UNITS
        || is_reserved_windows_component(&name)
    {
        return Err(format!("ISO image contains an unsafe filename: {name}"));
    }
    Ok(name)
}

fn iso_relative_name(path: &Path) -> Result<String, String> {
    let mut components = Vec::new();
    for component in path.components() {
        let Component::Normal(value) = component else {
            return Err("ISO image contains an unsafe relative path.".to_owned());
        };
        components.push(
            value
                .to_str()
                .ok_or("ISO image contains a filename that is not valid UTF-8.")?,
        );
    }
    if components.is_empty() {
        return Err("ISO image contains an empty filename.".to_owned());
    }
    Ok(components.join("/"))
}

fn validate_iso_entry_type(entry: &IsoDirEntry, is_directory: bool) -> Result<(), String> {
    if let Some(metadata) = &entry.rrip {
        if metadata.symlink_target.is_some() || metadata.device_number.is_some() {
            return Err("ISO image contains a symbolic link or device entry.".to_owned());
        }
        if let Some(attributes) = metadata.posix_attributes {
            let file_type = attributes.file_mode.read() & 0o170000;
            let matches_entry = match file_type {
                0 => true,
                0o040000 => is_directory,
                0o100000 => !is_directory,
                _ => false,
            };
            if !matches_entry {
                return Err("ISO image contains an unsupported POSIX entry type.".to_owned());
            }
        }
    }
    Ok(())
}

fn open_sevenz_reader(
    source: &Path,
    cancel: Option<CancellationToken>,
) -> Result<SevenZipReader<CancellationReader<File>>, String> {
    let file = File::open(source).map_err(|error| format!("Could not read 7Z archive: {error}"))?;
    let mut reader = SevenZipReader::new_with_memory_limit(
        CancellationReader::new(file, cancel),
        SevenZipPassword::empty(),
        MAX_CODEC_MEMORY_KIB as usize,
    )
    .map_err(|error| format!("Invalid or unsupported 7Z archive: {error}"))?;
    reader.set_thread_count(1);
    Ok(reader)
}

fn preview_single_stream<R: Read>(
    source: PathBuf,
    format: ArchiveFormat,
    name: String,
    mut decoder: R,
    cancel: Option<&CancellationToken>,
    format_name: &str,
) -> Result<ArchivePreview, String> {
    let mut buffer = [0_u8; 32 * 1024];
    let mut declared_bytes = 0_u64;
    loop {
        check_cancelled(cancel)?;
        let read = decoder
            .read(&mut buffer)
            .map_err(|error| format!("Invalid {format_name} archive: {error}"))?;
        if read == 0 {
            break;
        }
        declared_bytes = declared_bytes
            .checked_add(read as u64)
            .filter(|total| *total <= MAX_EXPANDED_BYTES)
            .ok_or("Archive expands beyond the 100 GiB limit.")?;
    }
    Ok(ArchivePreview {
        output_dir: extraction_folder(&source, format)?,
        source,
        entries: vec![name],
        declared_bytes,
        requires_password: false,
        format,
        wim: None,
        apple_archive: None,
        rar_volumes: Vec::new(),
        fingerprints: Vec::new(),
    })
}

fn gzip_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("GZIP file name is not valid UTF-8.")?;
    let lowercase = filename.to_ascii_lowercase();
    let suffix = if lowercase.ends_with(".gzip") {
        ".gzip"
    } else {
        ".gz"
    };
    let name = filename
        .get(..filename.len().saturating_sub(suffix.len()))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("GZIP output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn bzip2_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("BZIP2 file name is not valid UTF-8.")?;
    let lowercase = filename.to_ascii_lowercase();
    let suffix = if lowercase.ends_with(".bzip2") {
        ".bzip2"
    } else {
        ".bz2"
    };
    let name = filename
        .get(..filename.len().saturating_sub(suffix.len()))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("BZIP2 output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn xz_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("XZ file name is not valid UTF-8.")?;
    let name = filename
        .get(..filename.len().saturating_sub(3))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("XZ output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn lzip_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("LZIP file name is not valid UTF-8.")?;
    let lowercase = filename.to_ascii_lowercase();
    let suffix = if lowercase.ends_with(".lzip") {
        ".lzip"
    } else {
        ".lz"
    };
    let name = filename
        .get(..filename.len().saturating_sub(suffix.len()))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("LZIP output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn lz4_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("LZ4 file name is not valid UTF-8.")?;
    let name = filename
        .get(..filename.len().saturating_sub(4))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("LZ4 output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn zstd_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("Zstandard file name is not valid UTF-8.")?;
    let lowercase = filename.to_ascii_lowercase();
    let suffix_len = if lowercase.ends_with(".zstd") { 5 } else { 4 };
    let name = filename
        .get(..filename.len().saturating_sub(suffix_len))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("Zstandard output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn brotli_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("Brotli file name is not valid UTF-8.")?;
    let lowercase = filename.to_ascii_lowercase();
    let suffix_len = if lowercase.ends_with(".brotli") { 7 } else { 3 };
    let name = filename
        .get(..filename.len().saturating_sub(suffix_len))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("Brotli output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn snappy_output_name(source: &Path) -> Result<String, String> {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("Snappy file name is not valid UTF-8.")?;
    let lowercase = filename.to_ascii_lowercase();
    let suffix_len = if lowercase.ends_with(".snappy") { 7 } else { 3 };
    let name = filename
        .get(..filename.len().saturating_sub(suffix_len))
        .filter(|name| !name.is_empty())
        .unwrap_or("decompressed");
    if name.contains(['/', '\\', ':', '\0']) || name.ends_with([' ', '.']) {
        return Err("Snappy output name is unsafe for this platform.".into());
    }
    Ok(name.to_owned())
}

fn safe_sevenz_path(entry: &SevenZipEntry) -> Result<PathBuf, String> {
    let name = entry.name();
    if name.is_empty()
        || name.contains(['\\', ':', '\0'])
        || name.starts_with('/')
        || entry.is_anti_item()
    {
        return Err(format!("Archive entry has an unsafe path: {name}"));
    }
    let trimmed = if entry.is_directory() {
        name.trim_end_matches('/')
    } else {
        name
    };
    let mut relative = PathBuf::new();
    for component in trimmed.split('/') {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.ends_with([' ', '.'])
            || is_reserved_windows_component(component)
        {
            return Err(format!("Archive entry has an unsafe path: {name}"));
        }
        relative.push(component);
    }
    if relative.as_os_str().is_empty() {
        return Err("Archive entry has an empty path.".to_owned());
    }
    Ok(relative)
}

fn is_reserved_windows_component(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .trim_end_matches([' ', '.'])
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

fn preview_zip(
    source: PathBuf,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let file = File::open(&source).map_err(|error| format!("Could not read archive: {error}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|error| format!("Invalid ZIP archive: {error}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err("Archive has too many entries.".to_owned());
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut names = BTreeSet::new();
    let mut declared_bytes = 0_u64;
    let mut requires_password = false;
    for index in 0..archive.len() {
        check_cancelled(cancel)?;
        let aes_info = archive
            .get_aes_verification_key_and_salt(index)
            .map_err(|error| zip_entry_error_message(error, None))?;
        let raw_entry = archive
            .by_index_raw(index)
            .map_err(|error| zip_entry_error_message(error, None))?;
        let encrypted = raw_entry.encrypted();
        if encrypted
            && aes_info
                .as_ref()
                .is_some_and(|info| zip_aes_payload_is_empty(info, raw_entry.compressed_size()))
        {
            return Err("ZIP AES entry has no payload to authenticate.".to_owned());
        }
        let aes_encrypted = aes_info.is_some();
        if encrypted && !aes_encrypted {
            return Err("ZIP entry uses unsupported legacy ZipCrypto encryption.".to_owned());
        }
        let relative = safe_entry_path(&raw_entry)?;
        let key = relative.to_string_lossy().to_lowercase();
        if !names.insert(key) {
            return Err(format!(
                "Archive contains a duplicate path: {}",
                relative.display()
            ));
        }
        let is_dir = raw_entry.is_dir();
        let size = raw_entry.size();
        drop(raw_entry);
        if encrypted {
            requires_password = true;
            match archive.by_index(index) {
                Err(zip::result::ZipError::InvalidPassword) => {}
                Err(zip::result::ZipError::UnsupportedArchive(message))
                    if message == zip::result::ZipError::PASSWORD_REQUIRED => {}
                Err(error) => return Err(zip_entry_error_message(error, None)),
                Ok(entry) => drop(entry),
            }
        } else {
            let entry = archive
                .by_index(index)
                .map_err(|error| zip_entry_error_message(error, None))?;
            drop(entry);
        }
        if !is_dir {
            declared_bytes = declared_bytes
                .checked_add(size)
                .filter(|total| *total <= MAX_EXPANDED_BYTES)
                .ok_or("Archive expands beyond the 100 GiB limit.")?;
        }
        entries.push(relative.display().to_string());
    }
    let output_dir = extraction_folder(&source, ArchiveFormat::Zip)?;
    Ok(ArchivePreview {
        source,
        output_dir,
        entries,
        declared_bytes,
        requires_password,
        format: ArchiveFormat::Zip,
        wim: None,
        apple_archive: None,
        rar_volumes: Vec::new(),
        fingerprints: Vec::new(),
    })
}

fn zip_aes_payload_is_empty(info: &zip::read::AesInfo, compressed_size: u64) -> bool {
    let minimum_size = (info.salt.len() as u64).saturating_add(ZIP_AES_FIXED_OVERHEAD_BYTES);
    compressed_size <= minimum_size
}

fn zip_entry_error_message(error: zip::result::ZipError, entry_index: Option<usize>) -> String {
    match error {
        zip::result::ZipError::UnsupportedArchive(message)
            if message.contains("Compression method not supported") =>
        {
            "ZIP entry uses an unsupported compression method.".to_owned()
        }
        zip::result::ZipError::UnsupportedArchive(message)
            if message == zip::result::ZipError::PASSWORD_REQUIRED =>
        {
            "ZIP archive requires a password.".to_owned()
        }
        zip::result::ZipError::InvalidPassword => {
            "ZIP password is incorrect or archive data is corrupt.".to_owned()
        }
        error => match entry_index {
            Some(index) => format!("Could not read ZIP entry: {error} (entry {index})"),
            None => format!("Could not read ZIP entry: {error}"),
        },
    }
}

fn preview_tar(
    source: PathBuf,
    format: ArchiveFormat,
    cancel: Option<&CancellationToken>,
) -> Result<ArchivePreview, String> {
    let mut archive = open_tar(&source, format, cancel.cloned())?;
    let mut entries = Vec::new();
    let mut names = BTreeSet::new();
    let mut declared_bytes = 0_u64;
    for item in archive
        .entries()
        .map_err(|error| format!("Invalid TAR archive: {error}"))?
    {
        check_cancelled(cancel)?;
        let entry = item.map_err(|error| format!("Could not read TAR entry: {error}"))?;
        if entries.len() >= MAX_ENTRIES {
            return Err("Archive has too many entries.".to_owned());
        }
        let relative = safe_tar_path(&entry)?;
        let key = relative.to_string_lossy().to_lowercase();
        if !names.insert(key) {
            return Err(format!(
                "Archive contains a duplicate path: {}",
                relative.display()
            ));
        }
        if entry.header().entry_type().is_file() {
            declared_bytes = declared_bytes
                .checked_add(entry.size())
                .filter(|total| *total <= MAX_EXPANDED_BYTES)
                .ok_or("Archive expands beyond the 100 GiB limit.")?;
        }
        entries.push(relative.display().to_string());
    }
    if matches!(
        format,
        ArchiveFormat::TarLzma
            | ArchiveFormat::TarZstd
            | ArchiveFormat::TarBrotli
            | ArchiveFormat::TarSnappy
    ) {
        let mut reader = archive.into_inner();
        drain_archive_stream(&mut reader, cancel)?;
    }
    Ok(ArchivePreview {
        output_dir: extraction_folder(&source, format)?,
        source,
        entries,
        declared_bytes,
        requires_password: false,
        format,
        wim: None,
        apple_archive: None,
        rar_volumes: Vec::new(),
        fingerprints: Vec::new(),
    })
}

fn drain_archive_stream(
    reader: &mut dyn Read,
    cancel: Option<&CancellationToken>,
) -> Result<(), String> {
    let mut buffer = [0_u8; CODEC_INPUT_BUFFER_SIZE];
    loop {
        check_cancelled(cancel)?;
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("Could not validate compressed TAR stream: {error}"))?;
        if read == 0 {
            return Ok(());
        }
    }
}

fn extraction_folder(source: &Path, format: ArchiveFormat) -> Result<PathBuf, String> {
    let parent = source.parent().ok_or("Archive has no parent directory.")?;
    let stem = extraction_folder_base_name(source, format);
    (0..1000)
        .map(|index| {
            if index == 0 {
                parent.join(&stem)
            } else {
                parent.join(format!("{stem} ({index})"))
            }
        })
        .find(|candidate| !candidate.exists())
        .ok_or("Could not find an unused extraction folder name.".to_owned())
}

fn extraction_folder_base_name(source: &Path, format: ArchiveFormat) -> String {
    let filename = source
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("Archive");
    if format == ArchiveFormat::Rar {
        if let Some((prefix, _, _, _, 1)) = rar_part_filename_pattern(filename) {
            if !prefix.is_empty() {
                return prefix;
            }
        }
    }
    let suffix_len = match format {
        ArchiveFormat::Zip if filename.to_ascii_lowercase().ends_with(".zipx") => 5,
        ArchiveFormat::Zip => 4,
        ArchiveFormat::Rar => 4,
        ArchiveFormat::SevenZip => 3,
        ArchiveFormat::Wim if filename.to_ascii_lowercase().ends_with(".esd") => 4,
        ArchiveFormat::Wim => 4,
        ArchiveFormat::AppleArchive => 4,
        ArchiveFormat::Iso => 4,
        ArchiveFormat::Tar => 4,
        ArchiveFormat::TarXz if filename.to_ascii_lowercase().ends_with(".tar.xz") => 7,
        ArchiveFormat::TarXz => 4,
        ArchiveFormat::TarLzma if filename.to_ascii_lowercase().ends_with(".tar.lzma") => 9,
        ArchiveFormat::TarLzma => 3,
        ArchiveFormat::TarZstd if filename.to_ascii_lowercase().ends_with(".tar.zstd") => 9,
        ArchiveFormat::TarZstd if filename.to_ascii_lowercase().ends_with(".tar.zst") => 8,
        ArchiveFormat::TarZstd => 5,
        ArchiveFormat::TarBrotli if filename.to_ascii_lowercase().ends_with(".tar.brotli") => 11,
        ArchiveFormat::TarBrotli => 7,
        ArchiveFormat::TarSnappy if filename.to_ascii_lowercase().ends_with(".tar.snappy") => 11,
        ArchiveFormat::TarSnappy => 7,
        ArchiveFormat::TarGz if filename.to_ascii_lowercase().ends_with(".tgz") => 4,
        ArchiveFormat::TarGz => 7,
        ArchiveFormat::TarBz2 if filename.to_ascii_lowercase().ends_with(".tar.bz2") => 8,
        ArchiveFormat::TarBz2 if filename.to_ascii_lowercase().ends_with(".tbz2") => 5,
        ArchiveFormat::TarBz2 => 4,
        ArchiveFormat::Gzip if filename.to_ascii_lowercase().ends_with(".gzip") => 5,
        ArchiveFormat::Gzip => 3,
        ArchiveFormat::Bzip2 if filename.to_ascii_lowercase().ends_with(".bzip2") => 6,
        ArchiveFormat::Bzip2 => 4,
        ArchiveFormat::Xz => 3,
        ArchiveFormat::Lzip if filename.to_ascii_lowercase().ends_with(".lzip") => 5,
        ArchiveFormat::Lzip => 3,
        ArchiveFormat::Lz4 => 4,
        ArchiveFormat::Zstd if filename.to_ascii_lowercase().ends_with(".zstd") => 5,
        ArchiveFormat::Zstd => 4,
        ArchiveFormat::Brotli if filename.to_ascii_lowercase().ends_with(".brotli") => 7,
        ArchiveFormat::Brotli => 3,
        ArchiveFormat::Snappy if filename.to_ascii_lowercase().ends_with(".snappy") => 7,
        ArchiveFormat::Snappy => 3,
    };
    let stem = filename
        .get(..filename.len().saturating_sub(suffix_len))
        .filter(|value| !value.is_empty())
        .unwrap_or("Archive");
    stem.to_owned()
}

fn open_tar(
    source: &Path,
    format: ArchiveFormat,
    cancel: Option<CancellationToken>,
) -> Result<tar::Archive<Box<dyn Read>>, String> {
    let file = File::open(source).map_err(|error| format!("Could not read archive: {error}"))?;
    if format == ArchiveFormat::TarSnappy
        && file
            .metadata()
            .map_err(|error| format!("Could not inspect Snappy TAR: {error}"))?
            .len()
            == 0
    {
        return Err("Invalid Snappy TAR archive: the file is empty.".into());
    }
    let reader: Box<dyn Read> = match format {
        ArchiveFormat::TarGz => Box::new(MultiGzDecoder::new(file)),
        ArchiveFormat::TarBz2 => Box::new(MultiBzDecoder::new(file)),
        ArchiveFormat::TarXz => Box::new(XzReader::new_mem_limit(file, true, MAX_CODEC_MEMORY_KIB)),
        ArchiveFormat::TarLzma => Box::new(
            LzmaReader::new_mem_limit(
                CancellationReader::new(file, cancel),
                MAX_CODEC_MEMORY_KIB,
                None,
            )
            .map_err(|error| format!("Could not decode LZMA TAR: {error}"))?,
        ),
        ArchiveFormat::TarZstd => Box::new(
            ZstdStreamReader::new(file, u64::from(MAX_CODEC_MEMORY_KIB) * 1024, cancel)
                .map_err(|error| format!("Could not decode Zstandard TAR: {error}"))?,
        ),
        ArchiveFormat::TarBrotli => Box::new(BrotliDecoder::new(
            CancellationReader::new(file, cancel),
            CODEC_INPUT_BUFFER_SIZE,
        )),
        ArchiveFormat::TarSnappy => Box::new(SnappyDecoder::new(BufReader::with_capacity(
            CODEC_INPUT_BUFFER_SIZE,
            CancellationReader::new(file, cancel),
        ))),
        ArchiveFormat::Tar => Box::new(file),
        _ => return Err("Unsupported TAR compression format.".into()),
    };
    Ok(tar::Archive::new(reader))
}

#[cfg(test)]
pub fn extract(prepared: &ArchivePreview) -> Result<String, String> {
    extract_with_progress(
        prepared,
        CancellationToken::default(),
        Arc::new(Mutex::new(TaskProgress::default())),
    )
}

#[cfg(test)]
pub fn extract_with_progress(
    prepared: &ArchivePreview,
    cancel: CancellationToken,
    shared: SharedProgress,
) -> Result<String, String> {
    extract_with_password_progress(prepared, cancel, shared, "")
}

pub fn extract_with_password_progress(
    prepared: &ArchivePreview,
    cancel: CancellationToken,
    shared: SharedProgress,
    password: &str,
) -> Result<String, String> {
    let mut progress = ProgressTracker::new(
        prepared.declared_bytes,
        "Preparing archive extraction...",
        cancel.clone(),
        shared,
    );
    let password = password.as_bytes();
    let output_parent = prepared
        .output_dir
        .parent()
        .ok_or("Extraction folder has no parent directory.")?;
    let canonical_output_parent = output_parent
        .canonicalize()
        .map_err(|error| format!("Could not open extraction folder parent: {error}"))?;
    if canonical_output_parent != output_parent {
        return Err("Extraction folder parent changed since preview.".to_owned());
    }
    match fs::symlink_metadata(&prepared.output_dir) {
        Ok(_) => return Err("Extraction folder already exists; preview again.".to_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not inspect extraction folder: {error}")),
    }
    let stage = verified_io::staging(output_parent)?;
    let inputs = stage.path().join("inputs");
    create_private_temp_directory(&inputs).map_err(|e| e.to_string())?;
    progress.set_message("Verifying archive content...");
    let changed = "Archive contents changed since preview; preview it again.";
    if prepared.inputs().len() != prepared.fingerprints.len() {
        return Err(changed.into());
    }
    // Some codecs reopen paths or seek repeatedly. Only give them the verified copies,
    // retaining original names for single-stream formats and multi-volume RAR.
    for (path, digest) in prepared.inputs().iter().zip(&prepared.fingerprints) {
        let copy = inputs.join(path.file_name().ok_or(changed)?);
        let output = create_private_exclusive_file(&copy).map_err(|e| e.to_string())?;
        if fingerprint(path, Some(&cancel), output)? != *digest {
            return Err(changed.into());
        }
    }
    let source = inputs.join(prepared.source.file_name().ok_or(changed)?);
    let mut current = inspect_archive(source.to_str().ok_or(changed)?, Some(&cancel), password)?;
    if current.format != prepared.format
        || current.entries != prepared.entries
        || current.declared_bytes != prepared.declared_bytes
        || current.requires_password != prepared.requires_password
        || current.wim != prepared.wim
        || current.apple_archive != prepared.apple_archive
        || !current
            .inputs()
            .iter()
            .map(|p| p.file_name())
            .eq(prepared.inputs().iter().map(|p| p.file_name()))
    {
        return Err(changed.into());
    }
    check_cancelled(Some(&cancel))?;
    current.output_dir = stage.path().join("output");
    create_private_temp_directory(&current.output_dir).map_err(|e| e.to_string())?;
    progress.set_message("Extracting archive...");
    extract_into(
        &current,
        &mut progress,
        (!password.is_empty()).then_some(password),
    )?;
    verified_io::publish(&current.output_dir, &prepared.output_dir, &cancel)?;
    progress.finish();
    Ok(format!(
        "Extracted {} entries to {}",
        prepared.entries.len(),
        prepared.output_dir.display()
    ))
}

fn extract_into(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
    archive_password: Option<&[u8]>,
) -> Result<(), String> {
    if prepared.format == ArchiveFormat::Rar {
        return extract_rar_into(prepared, progress, archive_password);
    }
    if prepared.format == ArchiveFormat::SevenZip {
        return extract_sevenz_into(prepared, progress);
    }
    if prepared.format == ArchiveFormat::Iso {
        return extract_iso_into(prepared, progress);
    }
    if prepared.format == ArchiveFormat::Wim {
        return wim::extract(prepared, progress);
    }
    if prepared.format == ArchiveFormat::AppleArchive {
        let plan = prepared
            .apple_archive
            .as_ref()
            .ok_or("Apple Archive preview data is missing; preview the archive again.")?;
        return apple_archive::extract(&prepared.source, &prepared.output_dir, plan, progress);
    }
    if matches!(
        prepared.format,
        ArchiveFormat::Gzip
            | ArchiveFormat::Bzip2
            | ArchiveFormat::Xz
            | ArchiveFormat::Lzip
            | ArchiveFormat::Lz4
            | ArchiveFormat::Zstd
            | ArchiveFormat::Brotli
            | ArchiveFormat::Snappy
    ) {
        return extract_single_stream_into(prepared, progress);
    }
    if prepared.format != ArchiveFormat::Zip {
        return extract_tar_into(prepared, progress);
    }
    extract_zip_into(prepared, progress, archive_password)
}

fn extract_zip_into(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
    password: Option<&[u8]>,
) -> Result<(), String> {
    let file = File::open(&prepared.source)
        .map_err(|error| format!("Could not reopen archive: {error}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|error| format!("Could not reopen ZIP: {error}"))?;
    let mut written = 0_u64;
    for index in 0..archive.len() {
        progress
            .check_cancelled()
            .map_err(|error| format!("Could not continue extraction: {error}"))?;
        let aes_info = archive
            .get_aes_verification_key_and_salt(index)
            .map_err(|error| zip_entry_error_message(error, Some(index)))?;
        let raw_entry = archive
            .by_index_raw(index)
            .map_err(|error| zip_entry_error_message(error, Some(index)))?;
        let encrypted = raw_entry.encrypted();
        if encrypted
            && aes_info
                .as_ref()
                .is_some_and(|info| zip_aes_payload_is_empty(info, raw_entry.compressed_size()))
        {
            return Err("ZIP AES entry has no payload to authenticate.".to_owned());
        }
        let aes_encrypted = aes_info.is_some();
        if encrypted && !aes_encrypted {
            return Err("ZIP entry uses unsupported legacy ZipCrypto encryption.".to_owned());
        }
        drop(raw_entry);
        let entry = if encrypted {
            let password = password.ok_or("ZIP archive requires a password.")?;
            archive
                .by_index_decrypt(index, password)
                .map_err(|error| zip_entry_error_message(error, Some(index)))?
        } else {
            archive
                .by_index(index)
                .map_err(|error| zip_entry_error_message(error, Some(index)))?
        };
        let relative = safe_entry_path(&entry)?;
        let output = prepared.output_dir.join(relative);
        if entry.is_dir() {
            progress.set_message(format!("Creating {}", output.display()));
            fs::create_dir_all(&output)
                .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
        } else {
            progress.set_message(format!("Extracting {}", output.display()));
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
            }
            let mut staged_output = if encrypted {
                Some(StagedZipOutput::create()?)
            } else {
                None
            };
            let mut destination_file = if encrypted {
                None
            } else {
                Some(
                    OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&output)
                        .map_err(|error| {
                            format!("Could not create {}: {error}", output.display())
                        })?,
                )
            };
            let available = MAX_EXPANDED_BYTES.saturating_sub(written);
            let source = entry.take(available + 1);
            let mut source = ProgressReader {
                reader: source,
                progress,
            };
            let destination = match (&mut staged_output, &mut destination_file) {
                (Some(staged), _) => staged.file_mut(),
                (_, Some(destination)) => destination,
                _ => unreachable!("ZIP output must have either a staged or direct file"),
            };
            let copied = io::copy(&mut source, destination).map_err(|error| {
                if encrypted
                    && matches!(
                        error.kind(),
                        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
                    )
                {
                    "ZIP password is incorrect or archive data is corrupt.".to_owned()
                } else {
                    format!("Could not extract {}: {error}", output.display())
                }
            })?;
            written = written
                .checked_add(copied)
                .ok_or("Archive expansion counter overflowed.")?;
            if written > MAX_EXPANDED_BYTES {
                return Err("Archive exceeded 100 GiB.".to_owned());
            }
            if let Some(mut staged_output) = staged_output {
                staged_output.file_mut().flush().map_err(|error| {
                    format!("Could not flush authenticated ZIP output: {error}")
                })?;
                staged_output.publish(&output)?;
            }
        }
    }
    Ok(())
}

fn extract_iso_into(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let expected: BTreeSet<String> = prepared
        .entries
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let mut seen = BTreeSet::new();
    let mut written = 0_u64;
    let cancel = progress.cancel.clone();
    let (entries, declared_bytes) = walk_iso_image(
        &prepared.source,
        Some(&cancel),
        |image, entry, relative, is_directory, size| {
            progress
                .check_cancelled()
                .map_err(|error| format!("Could not continue extraction: {error}"))?;
            let relative_name = iso_relative_name(relative)?;
            let manifest_name = if is_directory {
                format!("{relative_name}/")
            } else {
                relative_name
            };
            let key = manifest_name.to_lowercase();
            if !expected.contains(&key) || !seen.insert(key) {
                return Err("ISO image contents changed since preview.".to_owned());
            }

            let output = prepared.output_dir.join(relative);
            if is_directory {
                progress.set_message(format!("Creating {}", output.display()));
                fs::create_dir_all(&output)
                    .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
                return Ok(());
            }

            progress.set_message(format!("Extracting {}", output.display()));
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
            }
            let mut destination = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
            let mut chunks = image
                .read_file_chunked::<CODEC_INPUT_BUFFER_SIZE>(entry)
                .map_err(|error| {
                    format!("Could not read ISO file {}: {error}", output.display())
                })?;
            let mut copied = 0_u64;
            while let Some(chunk) = chunks
                .next_chunk()
                .map_err(|error| format!("Could not read ISO file {}: {error}", output.display()))?
            {
                progress
                    .check_cancelled()
                    .map_err(|error| format!("Could not continue extraction: {error}"))?;
                let chunk_size = chunk.len() as u64;
                written = written
                    .checked_add(chunk_size)
                    .filter(|total| *total <= MAX_EXPANDED_BYTES)
                    .ok_or("ISO image exceeded the 100 GiB limit.")?;
                copied = copied
                    .checked_add(chunk_size)
                    .ok_or("ISO file size counter overflowed.")?;
                destination
                    .write_all(&chunk)
                    .map_err(|error| format!("Could not write {}: {error}", output.display()))?;
                progress.advance(chunk_size);
            }
            if copied != size {
                return Err("ISO image contents changed since preview.".to_owned());
            }
            Ok(())
        },
    )?;
    if entries.len() != prepared.entries.len()
        || seen != expected
        || declared_bytes != prepared.declared_bytes
        || written != declared_bytes
    {
        return Err("ISO image contents changed since preview.".to_owned());
    }
    Ok(())
}

struct RarProgressWriter {
    file: File,
    shared: SharedProgress,
    cancel: CancellationToken,
    total: u64,
    completed: Arc<AtomicU64>,
    message: String,
    last_publish: Instant,
}

impl RarProgressWriter {
    fn publish(&mut self) {
        let completed = self.completed.load(Ordering::Relaxed).min(self.total);
        let mut progress = self
            .shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        progress.fraction = if self.total == 0 {
            None
        } else {
            Some((completed as f64 / self.total as f64).min(0.99) as f32)
        };
        progress.message.clone_from(&self.message);
        self.last_publish = Instant::now();
    }
}

impl Write for RarProgressWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "cancelled by user",
            ));
        }
        if buffer.is_empty() {
            return Ok(0);
        }
        let completed = self.completed.load(Ordering::Relaxed);
        let available = MAX_EXPANDED_BYTES.saturating_sub(completed);
        if available == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "RAR archive exceeded 100 GiB.",
            ));
        }
        let allowed = available.min(buffer.len() as u64) as usize;
        let written = self.file.write(&buffer[..allowed])?;
        self.completed.fetch_add(written as u64, Ordering::Relaxed);
        if self.last_publish.elapsed().as_millis() >= 150
            || self.completed.load(Ordering::Relaxed) >= self.total
        {
            self.publish();
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn rar_callback_error(message: impl Into<String>) -> rars::Error {
    io::Error::new(io::ErrorKind::Other, message.into()).into()
}

fn extract_rar_into(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
    password: Option<&[u8]>,
) -> Result<(), String> {
    let bridge = RarCancellationBridge::new(Some(&progress.cancel));
    let (volume_paths, archives) =
        read_rar_volume_set(&prepared.source, &bridge, password, Some(&progress.cancel))?;
    let (entries, declared_bytes, requires_password) =
        rar_archive_entries(&archives, Some(&progress.cancel))?;
    if entries != prepared.entries
        || declared_bytes != prepared.declared_bytes
        || requires_password != prepared.requires_password
        || volume_paths != prepared.rar_volumes
    {
        return Err("RAR archive contents changed since preview.".to_owned());
    }
    let expected: BTreeSet<String> = entries.iter().map(|name| name.to_lowercase()).collect();
    let mut seen = BTreeSet::new();
    let mut entry_count = 0_usize;
    let completed = Arc::new(AtomicU64::new(0));
    let shared = progress.shared.clone();
    let cancel = progress.cancel.clone();
    let family = archives
        .first()
        .map(rars::Archive::family)
        .ok_or("RAR archive is empty.")?;
    rars::extract_volumes_to_with_options(
        &archives,
        bridge.extraction_options(password, archives.len()),
        |entry| {
            progress
                .check_cancelled()
                .map_err(|error| rar_callback_error(error.to_string()))?;
            if entry_count >= MAX_ENTRIES {
                return Err(rar_callback_error("Archive has too many entries."));
            }
            let name = rar_extracted_name(family, entry).map_err(rar_callback_error)?;
            let relative = safe_rar_path(&name, entry.is_directory).map_err(rar_callback_error)?;
            let display_name = relative.to_string_lossy().into_owned();
            if !safe_rar_attributes(entry.attr_source, entry.file_attr, entry.is_directory) {
                return Err(rar_callback_error(format!(
                    "RAR archive contains a special filesystem entry: {display_name}"
                )));
            }
            let key = display_name.to_lowercase();
            if !expected.contains(&key) || !seen.insert(key) {
                return Err(rar_callback_error(
                    "RAR archive entries changed since preview.".to_owned(),
                ));
            }
            entry_count += 1;
            let output = prepared.output_dir.join(relative);
            if entry.is_directory {
                progress.set_message(format!("Creating {}", output.display()));
                fs::create_dir_all(&output).map_err(|error| {
                    rar_callback_error(format!("Could not create {}: {error}", output.display()))
                })?;
                return Ok(Box::new(io::sink()) as Box<dyn Write>);
            }
            progress.set_message(format!("Extracting {}", output.display()));
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    rar_callback_error(format!("Could not create {}: {error}", parent.display()))
                })?;
            }
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .map_err(|error| {
                    rar_callback_error(format!("Could not create {}: {error}", output.display()))
                })?;
            Ok(Box::new(RarProgressWriter {
                file,
                shared: shared.clone(),
                cancel: cancel.clone(),
                total: prepared.declared_bytes,
                completed: completed.clone(),
                message: format!("Extracting {}", output.display()),
                last_publish: Instant::now(),
            }) as Box<dyn Write>)
        },
    )
    .map_err(rar_extraction_error_message)?;
    if entry_count != entries.len()
        || seen.len() != expected.len()
        || completed.load(Ordering::Relaxed) != prepared.declared_bytes
    {
        return Err("RAR archive contents changed since preview.".to_owned());
    }
    Ok(())
}

fn extract_sevenz_into(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let expected: BTreeSet<String> = prepared
        .entries
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let mut seen = BTreeSet::new();
    let mut reader = open_sevenz_reader(&prepared.source, Some(progress.cancel.clone()))?;
    let mut written = 0_u64;
    let mut count = 0_usize;
    reader
        .for_each_entries(|entry, input| {
            progress
                .check_cancelled()
                .map_err(|error| sevenz_callback_error(error.to_string()))?;
            if entry.is_anti_item() {
                return Err(sevenz_callback_error(
                    "Archive contains an unsupported anti-item.".to_owned(),
                ));
            }
            if entry.is_directory() && (entry.has_stream() || entry.size() != 0) {
                return Err(sevenz_callback_error(
                    "Archive contains a directory with unexpected data.".to_owned(),
                ));
            }
            if count >= MAX_ENTRIES {
                return Err(sevenz_callback_error(
                    "Archive has too many entries.".to_owned(),
                ));
            }
            let relative = safe_sevenz_path(entry).map_err(sevenz_callback_error)?;
            let name = relative.to_string_lossy().to_string();
            let key = name.to_lowercase();
            if !expected.contains(&key) || !seen.insert(key) {
                return Err(sevenz_callback_error(
                    "Archive entries changed since preview.".to_owned(),
                ));
            }
            count += 1;
            let output = prepared.output_dir.join(relative);
            if entry.is_directory() {
                progress.set_message(format!("Creating {}", output.display()));
                fs::create_dir_all(&output).map_err(|error| {
                    sevenz_callback_error(format!("Could not create {}: {error}", output.display()))
                })?;
                return Ok(true);
            }
            progress.set_message(format!("Extracting {}", output.display()));
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    sevenz_callback_error(format!("Could not create {}: {error}", parent.display()))
                })?;
            }
            let mut destination = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .map_err(|error| {
                    sevenz_callback_error(format!("Could not create {}: {error}", output.display()))
                })?;
            let available = MAX_EXPANDED_BYTES.saturating_sub(written);
            let source = input.take(available + 1);
            let mut source = ProgressReader {
                reader: source,
                progress,
            };
            let copied = io::copy(&mut source, &mut destination).map_err(|error| {
                sevenz_callback_error(format!("Could not extract {}: {error}", output.display()))
            })?;
            written = written.checked_add(copied).ok_or_else(|| {
                sevenz_callback_error("Archive expansion counter overflowed.".to_owned())
            })?;
            if written > MAX_EXPANDED_BYTES {
                return Err(sevenz_callback_error(
                    "Archive exceeded 100 GiB.".to_owned(),
                ));
            }
            if copied != entry.size() {
                return Err(sevenz_callback_error(
                    "Archive contents changed since preview.".to_owned(),
                ));
            }
            Ok(true)
        })
        .map_err(|error| format!("Could not extract 7Z archive: {error}"))?;
    if count != prepared.entries.len() || seen != expected || written != prepared.declared_bytes {
        return Err("Archive contents changed since preview.".to_owned());
    }
    Ok(())
}

fn sevenz_callback_error(message: String) -> SevenZipError {
    SevenZipError::Other(message.into())
}

fn extract_single_stream_into(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let name = prepared
        .entries
        .first()
        .ok_or("Compressed output name is missing.")?;
    let output = prepared.output_dir.join(name);
    let file = File::open(&prepared.source).map_err(|error| {
        format!(
            "Could not reopen {} archive: {error}",
            if prepared.format == ArchiveFormat::Gzip {
                "GZIP"
            } else if prepared.format == ArchiveFormat::Bzip2 {
                "BZIP2"
            } else if prepared.format == ArchiveFormat::Xz {
                "XZ"
            } else if prepared.format == ArchiveFormat::Lzip {
                "LZIP"
            } else if prepared.format == ArchiveFormat::Lz4 {
                "LZ4"
            } else if prepared.format == ArchiveFormat::Brotli {
                "Brotli"
            } else if prepared.format == ArchiveFormat::Snappy {
                "Snappy"
            } else {
                "Zstandard"
            }
        )
    })?;
    if matches!(
        prepared.format,
        ArchiveFormat::Lz4 | ArchiveFormat::Zstd | ArchiveFormat::Brotli | ArchiveFormat::Snappy
    ) && file
        .metadata()
        .map_err(|error| format!("Could not inspect compressed archive: {error}"))?
        .len()
        == 0
    {
        return Err("Invalid compressed archive: the file is empty.".into());
    }
    let decoder: Box<dyn Read> = match prepared.format {
        ArchiveFormat::Gzip => Box::new(MultiGzDecoder::new(file)),
        ArchiveFormat::Bzip2 => Box::new(MultiBzDecoder::new(file)),
        ArchiveFormat::Xz => Box::new(XzReader::new_mem_limit(file, true, MAX_CODEC_MEMORY_KIB)),
        ArchiveFormat::Lzip => Box::new(LzipStreamReader::new(file)),
        ArchiveFormat::Lz4 => Box::new(FrameDecoder::new(file)),
        ArchiveFormat::Zstd => Box::new(
            ZstdStreamReader::new(
                file,
                u64::from(MAX_CODEC_MEMORY_KIB) * 1024,
                Some(progress.cancel.clone()),
            )
            .map_err(|error| format!("Could not reopen Zstandard archive: {error}"))?,
        ),
        ArchiveFormat::Brotli => Box::new(BrotliDecoder::new(file, CODEC_INPUT_BUFFER_SIZE)),
        ArchiveFormat::Snappy => Box::new(SnappyDecoder::new(BufReader::with_capacity(
            CODEC_INPUT_BUFFER_SIZE,
            file,
        ))),
        _ => return Err("Unsupported single-file compression format.".into()),
    };
    let mut destination = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&output)
        .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
    progress.set_message(format!("Extracting {}", output.display()));
    let source = decoder.take(MAX_EXPANDED_BYTES + 1);
    let mut source = ProgressReader {
        reader: source,
        progress,
    };
    let written = io::copy(&mut source, &mut destination)
        .map_err(|error| format!("Could not extract {}: {error}", output.display()))?;
    if written > MAX_EXPANDED_BYTES {
        return Err("Archive exceeded 100 GiB.".to_owned());
    }
    if written != prepared.declared_bytes {
        return Err("Archive contents changed since preview.".to_owned());
    }
    Ok(())
}

fn extract_tar_into(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let mut archive = open_tar(
        &prepared.source,
        prepared.format,
        Some(progress.cancel.clone()),
    )?;
    let mut written = 0_u64;
    let mut count = 0_usize;
    for item in archive
        .entries()
        .map_err(|error| format!("Invalid TAR archive: {error}"))?
    {
        progress
            .check_cancelled()
            .map_err(|error| format!("Could not continue extraction: {error}"))?;
        let entry = item.map_err(|error| format!("Could not read TAR entry: {error}"))?;
        let relative = safe_tar_path(&entry)?;
        if prepared
            .entries
            .get(count)
            .is_none_or(|name| name != &relative.to_string_lossy())
        {
            return Err("Archive entries changed since preview.".to_owned());
        }
        count += 1;
        let output = prepared.output_dir.join(relative);
        if entry.header().entry_type().is_dir() {
            progress.set_message(format!("Creating {}", output.display()));
            fs::create_dir_all(&output)
                .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
        } else {
            progress.set_message(format!("Extracting {}", output.display()));
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
            }
            let mut destination = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&output)
                .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
            let available = MAX_EXPANDED_BYTES.saturating_sub(written);
            let source = entry.take(available + 1);
            let mut source = ProgressReader {
                reader: source,
                progress,
            };
            let copied = io::copy(&mut source, &mut destination)
                .map_err(|error| format!("Could not extract {}: {error}", output.display()))?;
            written = written
                .checked_add(copied)
                .ok_or("Archive expansion counter overflowed.")?;
            if written > MAX_EXPANDED_BYTES {
                return Err("Archive exceeded 100 GiB.".to_owned());
            }
        }
    }
    if count != prepared.entries.len() || written != prepared.declared_bytes {
        return Err("Archive contents changed since preview.".to_owned());
    }
    if matches!(
        prepared.format,
        ArchiveFormat::TarZstd | ArchiveFormat::TarBrotli | ArchiveFormat::TarSnappy
    ) {
        let mut reader = archive.into_inner();
        drain_archive_stream(&mut reader, Some(&progress.cancel))?;
    }
    Ok(())
}

fn safe_tar_path(entry: &tar::Entry<'_, Box<dyn Read>>) -> Result<PathBuf, String> {
    let raw = entry.path_bytes();
    let name = std::str::from_utf8(raw.as_ref())
        .map_err(|_| "TAR entry path is not valid UTF-8.".to_owned())?;
    let entry_type = entry.header().entry_type();
    if !entry_type.is_file() && !entry_type.is_dir() {
        return Err(format!(
            "Archive contains a link or unsupported item: {name}"
        ));
    }
    if name.is_empty() || name.contains(['\\', ':', '\0']) || name.starts_with('/') {
        return Err(format!("Archive entry has an unsafe path: {name}"));
    }
    let trimmed = if entry_type.is_dir() {
        name.trim_end_matches('/')
    } else {
        name
    };
    let mut relative = PathBuf::new();
    for component in trimmed.split('/') {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.ends_with([' ', '.'])
            || is_reserved_windows_component(component)
        {
            return Err(format!("Archive entry has an unsafe path: {name}"));
        }
        relative.push(component);
    }
    Ok(relative)
}

fn safe_entry_path(entry: &zip::read::ZipFile<'_>) -> Result<PathBuf, String> {
    if entry.name().contains(['\\', '\0', ':']) {
        return Err(format!(
            "Archive entry has an unsafe name: {}",
            entry.name()
        ));
    }
    if entry
        .unix_mode()
        .is_some_and(|mode| mode & 0o170000 == 0o120000)
    {
        return Err(format!(
            "Archive entry is a symbolic link: {}",
            entry.name()
        ));
    }
    let path = entry
        .enclosed_name()
        .ok_or_else(|| format!("Archive entry leaves the output folder: {}", entry.name()))?;
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => {
                let name = value.to_string_lossy();
                if name.ends_with([' ', '.']) || is_reserved_windows_component(&name) {
                    return Err(format!(
                        "Archive entry has an unsafe path: {}",
                        entry.name()
                    ));
                }
                normalized.push(value);
            }
            _ => {
                return Err(format!(
                    "Archive entry has an unsafe path: {}",
                    entry.name()
                ));
            }
        }
    }
    if normalized.as_os_str().is_empty() {
        return Err("Archive entry has an empty path.".to_owned());
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::{compress, extract, preview, preview_compression, CompressionFormat};
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::fs;
    use std::io::Write;
    use tar::{Builder, EntryType, Header};
    use zip::write::SimpleFileOptions;

    #[test]
    fn rejects_equal_length_edits_and_replaced_archives() {
        for format in [CompressionFormat::Zip, CompressionFormat::TarGz] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().canonicalize().unwrap();
            let path = root.join("demo.txt");
            fs::write(&path, b"1111").unwrap();
            let plan = preview_compression(&path.to_string_lossy(), format).unwrap();
            fs::write(&path, b"2222").unwrap();
            assert!(compress(&plan).unwrap_err().contains("changed"));
            assert!(!plan.output.exists());

            let plan = preview_compression(&path.to_string_lossy(), format).unwrap();
            compress(&plan).unwrap();
            let old = preview(&plan.output.to_string_lossy()).unwrap();
            fs::write(&path, b"3333").unwrap();
            let replacement = preview_compression(&path.to_string_lossy(), format).unwrap();
            compress(&replacement).unwrap();
            fs::remove_file(&plan.output).unwrap();
            fs::rename(&replacement.output, &plan.output).unwrap();
            assert!(extract(&old).unwrap_err().contains("changed"));
            assert!(!old.output_dir.exists());
            assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
            let fresh = preview(&plan.output.to_string_lossy()).unwrap();
            extract(&fresh).unwrap();
            assert_eq!(
                fs::read(fresh.output_dir.join("demo.txt")).unwrap(),
                b"3333"
            );
        }
    }

    #[test]
    fn staging_rejects_late_destination_and_cancellation() {
        use super::verified_io::{publish, staging};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for directory in [true, false] {
            let stage = staging(&root).unwrap();
            let payload = stage.path().join("payload");
            let target = root.join("existing");
            if directory {
                fs::create_dir(&payload).unwrap();
                fs::create_dir(&target).unwrap();
            } else {
                fs::write(&payload, b"new").unwrap();
                fs::write(&target, b"keep").unwrap();
            }
            let cancel = super::CancellationToken::default();
            assert!(publish(&payload, &target, &cancel).is_err());
            if directory {
                fs::remove_dir(&target).unwrap();
            } else {
                assert_eq!(fs::read(&target).unwrap(), b"keep");
                fs::remove_file(&target).unwrap();
            }
            cancel.cancel();
            assert!(publish(&payload, &target, &cancel).is_err());
            drop(stage);
            assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        }
    }

    #[test]
    fn failed_or_cancelled_staging_keeps_source_and_destination_intact() {
        use super::verified_io::{fingerprint, staging};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let input = root.join("sample");
        fs::write(&input, b"preserve").unwrap();
        let stage = staging(&root).unwrap();
        // A short writer reproduces the write error without filling the disk.
        let mut short = [0u8; 2];
        assert!(fingerprint(&input, None, &mut short[..]).is_err());
        let cancel = super::CancellationToken::default();
        cancel.cancel();
        let copy = fs::File::create(stage.path().join("copy")).unwrap();
        assert!(fingerprint(&input, Some(&cancel), copy).is_err());
        drop(stage);
        assert_eq!(fs::read(&input).unwrap(), b"preserve");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    }

    #[test]
    fn verifies_bytes_consumed_by_the_compressor() {
        use super::verified_io::{fingerprint, CheckedReader};
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().canonicalize().unwrap().join("source");
        fs::write(&file, b"before").unwrap();
        let expected = fingerprint(&file, None, std::io::sink()).unwrap();
        let mut reader = CheckedReader::open(&file, 6).unwrap();
        fs::write(&file, b"edited").unwrap();
        std::io::copy(&mut reader, &mut std::io::sink()).unwrap();
        assert!(reader.verify(&expected).is_err());
    }

    #[test]
    fn extracts_nested_file_and_rejects_parent_traversal() {
        let root = std::env::temp_dir().join(format!(
            "osxutility-archive-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let safe = root.join("safe.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&safe).unwrap());
        writer
            .start_file("nested/hello.txt", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"hello").unwrap();
        writer.finish().unwrap();
        let planned = preview(&safe.to_string_lossy()).unwrap();
        assert_eq!(planned.entries, ["nested/hello.txt"]);
        extract(&planned).unwrap();
        assert_eq!(
            fs::read(planned.output_dir.join("nested/hello.txt")).unwrap(),
            b"hello"
        );

        let malicious = root.join("malicious.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&malicious).unwrap());
        writer
            .start_file("../outside.txt", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"bad").unwrap();
        writer.finish().unwrap();
        assert!(preview(&malicious.to_string_lossy()).is_err());
        assert!(!root.parent().unwrap().join("outside.txt").exists());

        let duplicate = root.join("duplicate.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&duplicate).unwrap());
        for name in ["nested/hello.txt", "nested//hello.txt"] {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"duplicate").unwrap();
        }
        writer.finish().unwrap();
        assert!(preview(&duplicate.to_string_lossy()).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn compresses_directory_and_preserves_empty_folder() {
        let root = std::env::temp_dir().join(format!(
            "osxutility-compress-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let input = root.join("input");
        fs::create_dir_all(input.join("empty")).unwrap();
        fs::write(input.join("hello.txt"), b"compressed").unwrap();
        let prepared =
            preview_compression(&input.to_string_lossy(), CompressionFormat::Zip).unwrap();
        assert_eq!(prepared.file_count, 1);
        compress(&prepared).unwrap();
        let extracted = preview(&prepared.output.to_string_lossy()).unwrap();
        assert!(extracted.entries.contains(&"input/empty".to_owned()));
        extract(&extracted).unwrap();
        assert_eq!(
            fs::read(extracted.output_dir.join("input/hello.txt")).unwrap(),
            b"compressed"
        );

        let tar_prepared =
            preview_compression(&input.to_string_lossy(), CompressionFormat::TarGz).unwrap();
        assert_eq!(tar_prepared.output.extension().unwrap(), "gz");
        compress(&tar_prepared).unwrap();
        let tar_extracted = preview(&tar_prepared.output.to_string_lossy()).unwrap();
        assert!(tar_extracted.entries.contains(&"input/empty".to_owned()));
        extract(&tar_extracted).unwrap();
        assert_eq!(
            fs::read(tar_extracted.output_dir.join("input/hello.txt")).unwrap(),
            b"compressed"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn extracts_tar_and_tar_gz_and_rejects_links_and_traversal() {
        let root = std::env::temp_dir().join(format!(
            "osxutility-tar-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let tar_path = root.join("sample.tar");
        let mut builder = Builder::new(fs::File::create(&tar_path).unwrap());
        let mut header = Header::new_gnu();
        header.set_size(5);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "nested/hello.txt", &b"hello"[..])
            .unwrap();
        builder.finish().unwrap();
        let planned = preview(&tar_path.to_string_lossy()).unwrap();
        assert_eq!(planned.entries, ["nested/hello.txt"]);
        extract(&planned).unwrap();
        assert_eq!(
            fs::read(planned.output_dir.join("nested/hello.txt")).unwrap(),
            b"hello"
        );

        let gz_path = root.join("sample.tar.gz");
        let encoder = GzEncoder::new(fs::File::create(&gz_path).unwrap(), Compression::default());
        let mut gz_builder = Builder::new(encoder);
        let mut header = Header::new_gnu();
        header.set_size(5);
        header.set_mode(0o644);
        header.set_cksum();
        gz_builder
            .append_data(&mut header, "nested/hello.txt", &b"hello"[..])
            .unwrap();
        gz_builder.finish().unwrap();
        gz_builder.into_inner().unwrap().finish().unwrap();
        let compressed = preview(&gz_path.to_string_lossy()).unwrap();
        assert_eq!(compressed.output_dir.file_name().unwrap(), "sample (1)");
        extract(&compressed).unwrap();
        assert_eq!(
            fs::read(compressed.output_dir.join("nested/hello.txt")).unwrap(),
            b"hello"
        );

        let link_path = root.join("link.tar");
        let mut link_builder = Builder::new(fs::File::create(&link_path).unwrap());
        let mut link_header = Header::new_gnu();
        link_header.set_entry_type(EntryType::Symlink);
        link_header.set_size(0);
        link_header.set_mode(0o777);
        link_header.set_link_name("/tmp/outside").unwrap();
        link_header.set_cksum();
        link_builder
            .append_data(&mut link_header, "link", &b""[..])
            .unwrap();
        link_builder.finish().unwrap();
        assert!(preview(&link_path.to_string_lossy()).is_err());

        let traversal_path = root.join("traversal.tar");
        let mut traversal_builder = Builder::new(fs::File::create(&traversal_path).unwrap());
        let mut traversal_header = Header::new_gnu();
        traversal_header.set_size(3);
        traversal_header.set_mode(0o644);
        traversal_header.as_mut_bytes()[..14].copy_from_slice(b"../outside.txt");
        traversal_header.set_cksum();
        traversal_builder
            .append(&traversal_header, &b"bad"[..])
            .unwrap();
        traversal_builder.finish().unwrap();
        assert!(preview(&traversal_path.to_string_lossy()).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
