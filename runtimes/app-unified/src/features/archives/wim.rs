use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use burnout_wim::{
    parse_metadata, read_blobs, read_wim, Blob, BlobReader, Header, Resource, Wim,
    ATTRIBUTE_REPARSE_POINT,
};

#[path = "wim/entry.rs"]
mod entry;
#[path = "wim/loaded.rs"]
mod loaded;
#[path = "wim/metadata_preflight.rs"]
mod metadata_preflight;
#[path = "wim/plan.rs"]
mod plan;
#[path = "wim/progress_writer.rs"]
mod progress_writer;

use entry::Entry;
use loaded::LoadedWim;
use metadata_preflight::preflight_metadata;
pub(super) use plan::Plan;
use progress_writer::WimProgressWriter;

use super::{ArchivePreview, CancellationToken, ProgressTracker, MAX_ENTRIES, MAX_EXPANDED_BYTES};

const MAX_WIM_IMAGES: usize = 64;
const MAX_WIM_BLOBS: usize = MAX_ENTRIES * 4;
const MAX_WIM_LOOKUP_BYTES: u64 = 32 * 1024 * 1024;
const MAX_WIM_METADATA_BYTES: u64 = 32 * 1024 * 1024;
const MAX_WIM_PATH_BYTES: usize = 4096;
const MIN_WIM_CHUNK_BYTES: u32 = 32 * 1024;
const MAX_WIM_CHUNK_BYTES: u32 = 2 * 1024 * 1024;
const MAX_WIM_CHUNK_TABLE_BYTES: u64 = 32 * 1024 * 1024;

type WimResourceKey = (u64, u64, u64, u8);

pub(super) fn preview(
    source: &Path,
    cancel: Option<&CancellationToken>,
) -> Result<(Plan, Vec<String>, u64), String> {
    let loaded = load(source, cancel)?;
    let names = loaded
        .plan
        .entries
        .iter()
        .map(|entry| entry.path.to_string_lossy().into_owned())
        .collect();
    let declared_bytes = loaded.plan.declared_bytes;
    Ok((loaded.plan, names, declared_bytes))
}

pub(super) fn extract(
    prepared: &ArchivePreview,
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let expected = prepared
        .wim
        .as_ref()
        .ok_or("WIM preview data is missing; preview the archive again.")?;
    let mut loaded = load(&prepared.source, Some(&progress.cancel))?;
    if &loaded.plan != expected {
        return Err("WIM archive contents changed since preview.".to_owned());
    }
    let mut blob_by_hash = HashMap::with_capacity(loaded.blobs.len());
    for (index, blob) in loaded.blobs.iter().enumerate() {
        blob_by_hash.entry(blob.hash).or_insert(index);
    }
    let mut blob_reader = BlobReader::new();
    let mut written = 0_u64;
    for entry in &loaded.plan.entries {
        progress
            .check_cancelled()
            .map_err(|error| format!("Could not continue WIM extraction: {error}"))?;
        if entry.directory {
            progress.set_message(format!("Creating {}", entry.path.display()));
            create_directories_safely(&prepared.output_dir, &entry.path)?;
            continue;
        }
        let parent = entry.path.parent().unwrap_or_else(|| Path::new(""));
        if !parent.as_os_str().is_empty() {
            create_directories_safely(&prepared.output_dir, parent)?;
        }
        let output = prepared.output_dir.join(&entry.path);
        progress.set_message(format!("Extracting {}", output.display()));
        let mut destination = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)
            .map_err(|error| {
                format!(
                    "Could not create WIM output file: {}: {error}",
                    output.display()
                )
            })?;
        if let Some(hash) = entry.hash {
            let index = blob_by_hash.get(&hash).copied().ok_or_else(|| {
                format!("WIM archive references missing file data: {}", hex(&hash))
            })?;
            let blob = &loaded.blobs[index];
            if blob.bytes() != entry.bytes {
                return Err("WIM archive contents changed since preview.".to_owned());
            }
            let mut output = WimProgressWriter::new(&mut destination, progress, entry.bytes);
            blob_reader
                .copy(
                    &mut loaded.file,
                    &loaded.header,
                    blob,
                    &entry.path.to_string_lossy(),
                    &mut output,
                )
                .map_err(|error| {
                    format!(
                        "Could not extract WIM file {}: {error}",
                        entry.path.display()
                    )
                })?;
            if output.written != entry.bytes {
                return Err("WIM archive contents changed since preview.".to_owned());
            }
        } else if entry.bytes != 0 {
            return Err("WIM archive references missing file data.".to_owned());
        }
        destination.flush().map_err(|error| {
            format!(
                "Could not flush WIM output file: {}: {error}",
                output.display()
            )
        })?;
        written = written
            .checked_add(entry.bytes)
            .filter(|total| *total <= MAX_EXPANDED_BYTES)
            .ok_or("Archive exceeded 100 GiB.")?;
    }
    if written != loaded.plan.declared_bytes {
        return Err("WIM archive contents changed since preview.".to_owned());
    }
    Ok(())
}

fn load(source: &Path, cancel: Option<&CancellationToken>) -> Result<LoadedWim, String> {
    check_cancelled(cancel)?;
    let mut file =
        File::open(source).map_err(|error| format!("Could not read WIM archive: {error}"))?;
    let file_bytes = file
        .metadata()
        .map_err(|error| format!("Could not inspect WIM archive: {error}"))?
        .len();
    let name = source.to_string_lossy();
    let wim = read_wim(&mut file, &name)
        .map_err(|error| format!("Could not read WIM archive: {error}"))?;
    validate_header(&wim, &mut file, file_bytes)?;
    let blobs = read_blobs(&mut file, &wim.header, &name)
        .map_err(|error| format!("Could not read WIM archive: {error}"))?;
    if blobs.len() > MAX_WIM_BLOBS {
        return Err("WIM archive resource table exceeds the safety limit.".to_owned());
    }
    let mut metadata: Vec<usize> = blobs
        .iter()
        .enumerate()
        .filter_map(|(index, blob)| blob.is_metadata().then_some(index))
        .collect();
    metadata.sort_by_key(|index| blobs[*index].resource.offset);
    if metadata.len() != wim.editions.len() {
        return Err("WIM metadata contains unsupported data.".to_owned());
    }

    let mut verified_resources = BTreeSet::<WimResourceKey>::new();
    let mut solid_bytes = BTreeMap::<WimResourceKey, u64>::new();
    let mut blob_by_hash = HashMap::with_capacity(blobs.len());
    for (index, blob) in blobs.iter().enumerate() {
        blob_by_hash.entry(blob.hash).or_insert(index);
    }
    let mut blob_reader = BlobReader::new();
    let mut entries = Vec::new();
    let mut names = BTreeMap::<String, bool>::new();
    let mut declared_bytes = 0_u64;
    for (image_position, (edition, metadata_index)) in wim
        .editions
        .iter()
        .zip(metadata.iter().copied())
        .enumerate()
    {
        check_cancelled(cancel)?;
        if edition.index as usize != image_position + 1 {
            return Err("WIM metadata contains unsupported data.".to_owned());
        }
        if edition
            .file_count
            .zip(edition.dir_count)
            .and_then(|(files, directories)| files.checked_add(directories))
            .is_some_and(|count| count > MAX_ENTRIES as u64)
        {
            return Err("Archive has too many entries.".to_owned());
        }
        let metadata_blob = &blobs[metadata_index];
        if metadata_blob.bytes() > MAX_WIM_METADATA_BYTES {
            return Err("WIM archive resource table exceeds the safety limit.".to_owned());
        }
        validate_blob(
            &mut file,
            &wim.header,
            metadata_blob,
            file_bytes,
            &mut verified_resources,
            &mut solid_bytes,
            &name,
        )?;
        let bytes = blob_reader
            .read(&mut file, &wim.header, metadata_blob, &name)
            .map_err(|error| format!("Could not read WIM archive: {error}"))?;
        preflight_metadata(&bytes)?;
        let tree = parse_metadata(&bytes)
            .map_err(|error| format!("WIM metadata contains unsupported data: {error}"))?;
        if tree.entries.len().saturating_sub(1) > MAX_ENTRIES
            || entries
                .len()
                .saturating_add(tree.entries.len().saturating_sub(1))
                > MAX_ENTRIES
        {
            return Err("Archive has too many entries.".to_owned());
        }
        let image_root = image_component(edition.index, edition.shown_name());
        for dentry in tree.entries {
            check_cancelled(cancel)?;
            if dentry.reparse_tag.is_some() || dentry.attributes & ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(format!(
                    "WIM archive contains a reparse point: {}",
                    dentry.path
                ));
            }
            if dentry.streams.iter().any(|stream| !stream.name.is_empty()) {
                return Err("WIM archive contains named alternate data streams.".to_owned());
            }
            if dentry.path.is_empty() {
                if !dentry.is_directory() {
                    return Err("WIM metadata contains unsupported data.".to_owned());
                }
                continue;
            }
            let relative = safe_wim_path(&dentry.path)?;
            let path = PathBuf::from(&image_root).join(relative);
            let directory = dentry.is_directory();
            let path_key = path.to_string_lossy().to_lowercase();
            if names.contains_key(&path_key) {
                return Err(format!(
                    "WIM archive contains a duplicate path: {}",
                    path.display()
                ));
            }
            let mut ancestor = path_key.as_str();
            while let Some(separator) = ancestor.rfind('/') {
                ancestor = &ancestor[..separator];
                if names.get(ancestor) == Some(&false) {
                    return Err(
                        "WIM archive contains conflicting file and directory paths.".to_owned()
                    );
                }
            }
            if !directory {
                let descendant_prefix = format!("{path_key}/");
                if names
                    .range(descendant_prefix.clone()..)
                    .next()
                    .is_some_and(|(name, _)| name.starts_with(&descendant_prefix))
                {
                    return Err(
                        "WIM archive contains conflicting file and directory paths.".to_owned()
                    );
                }
            }
            names.insert(path_key, directory);
            if entries.len() >= MAX_ENTRIES {
                return Err("Archive has too many entries.".to_owned());
            }
            let hash = if directory {
                if dentry.data_hash().is_some() {
                    return Err("WIM metadata contains unsupported data.".to_owned());
                }
                None
            } else {
                dentry.data_hash().copied()
            };
            let bytes = if let Some(hash) = hash {
                let blob_index = blob_by_hash.get(&hash).copied().ok_or_else(|| {
                    format!("WIM archive references missing file data: {}", hex(&hash))
                })?;
                let blob = &blobs[blob_index];
                if blob.is_metadata() {
                    return Err("WIM metadata contains unsupported data.".to_owned());
                }
                validate_blob(
                    &mut file,
                    &wim.header,
                    blob,
                    file_bytes,
                    &mut verified_resources,
                    &mut solid_bytes,
                    &name,
                )?;
                blob.bytes()
            } else {
                0
            };
            if !directory {
                declared_bytes = declared_bytes
                    .checked_add(bytes)
                    .filter(|total| *total <= MAX_EXPANDED_BYTES)
                    .ok_or("Archive expands beyond the 100 GiB limit.")?;
            }
            entries.push(Entry {
                path,
                hash,
                bytes,
                directory,
            });
        }
    }
    Ok(LoadedWim {
        file,
        header: wim.header,
        blobs,
        plan: Plan {
            entries,
            declared_bytes,
        },
    })
}

fn validate_header(wim: &Wim, file: &mut File, file_bytes: u64) -> Result<(), String> {
    let header = &wim.header;
    if header.parts != 1 || header.part != 1 {
        return Err("Multi-part WIM images are not supported.".to_owned());
    }
    if wim.editions.is_empty() {
        return Err("WIM archive contains no images.".to_owned());
    }
    if wim.editions.len() > MAX_WIM_IMAGES {
        return Err("WIM archive contains more than 64 images.".to_owned());
    }
    if header.offset_table.original_bytes > MAX_WIM_LOOKUP_BYTES
        || header.offset_table.original_bytes / 50 > MAX_WIM_BLOBS as u64
    {
        return Err("WIM archive resource table exceeds the safety limit.".to_owned());
    }
    validate_resource(
        file,
        header,
        &header.offset_table,
        file_bytes,
        MAX_WIM_LOOKUP_BYTES,
    )?;
    Ok(())
}

fn validate_blob(
    file: &mut File,
    header: &Header,
    blob: &Blob,
    file_bytes: u64,
    verified_resources: &mut BTreeSet<WimResourceKey>,
    solid_bytes: &mut BTreeMap<WimResourceKey, u64>,
    name: &str,
) -> Result<(), String> {
    if blob.part != 1 || blob.resource.flags & Resource::SPANNED != 0 {
        return Err("Multi-part WIM images are not supported.".to_owned());
    }
    if blob.bytes() > MAX_EXPANDED_BYTES {
        return Err("Archive expands beyond the 100 GiB limit.".to_owned());
    }
    if let Some(run) = &blob.solid {
        let mut run_bytes = 0_u64;
        for resource in run.iter() {
            let key = resource_key(resource);
            if !solid_bytes.contains_key(&key) {
                let bytes = validate_solid_resource(file, resource, file_bytes)?;
                solid_bytes.insert(key, bytes);
            }
            run_bytes = run_bytes
                .checked_add(solid_bytes[&key])
                .ok_or("WIM archive resource table exceeds the safety limit.")?;
        }
        let end = blob
            .resource
            .offset
            .checked_add(blob.bytes())
            .ok_or("WIM archive resource table exceeds the safety limit.")?;
        if end > run_bytes {
            return Err("WIM archive resource table exceeds the safety limit.".to_owned());
        }
        return Ok(());
    }
    if !verified_resources.insert(resource_key(&blob.resource)) {
        return Ok(());
    }
    validate_resource(file, header, &blob.resource, file_bytes, MAX_EXPANDED_BYTES)
        .map_err(|error| format!("{error} ({name})"))
}

fn resource_key(resource: &Resource) -> WimResourceKey {
    (
        resource.offset,
        resource.stored_bytes,
        resource.original_bytes,
        resource.flags,
    )
}

fn validate_resource(
    file: &mut File,
    header: &Header,
    resource: &Resource,
    file_bytes: u64,
    max_output_bytes: u64,
) -> Result<(), String> {
    if resource.flags & Resource::SOLID != 0 {
        return Err("WIM archive resource table exceeds the safety limit.".to_owned());
    }
    if resource.flags & Resource::SPANNED != 0 {
        return Err("Multi-part WIM images are not supported.".to_owned());
    }
    let end = resource
        .offset
        .checked_add(resource.stored_bytes)
        .ok_or("WIM archive contains a resource outside the file.")?;
    if end > file_bytes {
        return Err("WIM archive contains a resource outside the file.".to_owned());
    }
    if resource.original_bytes > max_output_bytes {
        return Err("WIM archive resource table exceeds the safety limit.".to_owned());
    }
    if !resource.is_compressed() {
        if resource.stored_bytes != resource.original_bytes {
            return Err("WIM archive resource table exceeds the safety limit.".to_owned());
        }
        return Ok(());
    }
    let chunk_bytes = header.chunk_bytes;
    if !(MIN_WIM_CHUNK_BYTES..=MAX_WIM_CHUNK_BYTES).contains(&chunk_bytes)
        || !chunk_bytes.is_power_of_two()
        || header.compression() == burnout_wim::Compression::None
    {
        return Err("WIM archive uses an unsupported compression chunk size.".to_owned());
    }
    let output_bytes = resource.original_bytes;
    if output_bytes == 0 {
        return Ok(());
    }
    let count = output_bytes.div_ceil(u64::from(chunk_bytes));
    let entry_bytes = if output_bytes > u32::MAX as u64 {
        8_u64
    } else {
        4_u64
    };
    let table_bytes = count
        .saturating_sub(1)
        .checked_mul(entry_bytes)
        .filter(|bytes| *bytes <= MAX_WIM_CHUNK_TABLE_BYTES)
        .ok_or("WIM archive resource table exceeds the safety limit.")?;
    if table_bytes > resource.stored_bytes {
        return Err("WIM archive resource table exceeds the safety limit.".to_owned());
    }
    let data_bytes = resource.stored_bytes - table_bytes;
    let table_length = usize::try_from(table_bytes)
        .map_err(|_| "WIM archive resource table exceeds the safety limit.")?;
    let mut table = vec![0_u8; table_length];
    file.seek(SeekFrom::Start(resource.offset))
        .and_then(|_| file.read_exact(&mut table))
        .map_err(|_| "WIM archive resource table exceeds the safety limit.")?;
    let mut starts = Vec::with_capacity(
        usize::try_from(count)
            .unwrap_or(usize::MAX)
            .min(MAX_ENTRIES * 2),
    );
    starts.push(0_u64);
    for chunk in table.chunks_exact(entry_bytes as usize) {
        let offset = match entry_bytes {
            4 => u32::from_le_bytes(chunk.try_into().unwrap()) as u64,
            _ => u64::from_le_bytes(chunk.try_into().unwrap()),
        };
        starts.push(offset);
    }
    starts.push(data_bytes);
    if starts.len() != usize::try_from(count).unwrap_or(usize::MAX) + 1 {
        return Err("WIM archive resource table exceeds the safety limit.".to_owned());
    }
    for index in 0..count as usize {
        let from = starts[index];
        let to = starts[index + 1];
        let expected =
            (output_bytes - index as u64 * u64::from(chunk_bytes)).min(u64::from(chunk_bytes));
        if from > to || to > data_bytes || to - from > expected {
            return Err("WIM archive resource table exceeds the safety limit.".to_owned());
        }
    }
    Ok(())
}

fn validate_solid_resource(
    file: &mut File,
    resource: &Resource,
    file_bytes: u64,
) -> Result<u64, String> {
    let end = resource
        .offset
        .checked_add(resource.stored_bytes)
        .ok_or("WIM archive contains a resource outside the file.")?;
    if end > file_bytes || resource.stored_bytes < 16 {
        return Err("WIM archive contains a resource outside the file.".to_owned());
    }
    let mut header = [0_u8; 16];
    file.seek(SeekFrom::Start(resource.offset))
        .and_then(|_| file.read_exact(&mut header))
        .map_err(|_| "WIM archive contains a resource outside the file.")?;
    let output_bytes = u64::from_le_bytes(header[..8].try_into().unwrap());
    let chunk_bytes = u32::from_le_bytes(header[8..12].try_into().unwrap());
    let compression = u32::from_le_bytes(header[12..16].try_into().unwrap());
    if output_bytes > MAX_EXPANDED_BYTES
        || !(MIN_WIM_CHUNK_BYTES..=MAX_WIM_CHUNK_BYTES).contains(&chunk_bytes)
        || !chunk_bytes.is_power_of_two()
        || compression > 3
    {
        return Err("WIM archive uses an unsupported compression chunk size.".to_owned());
    }
    let count = output_bytes.div_ceil(u64::from(chunk_bytes));
    let table_bytes = count
        .checked_mul(4)
        .filter(|bytes| *bytes <= MAX_WIM_CHUNK_TABLE_BYTES)
        .ok_or("WIM archive resource table exceeds the safety limit.")?;
    let payload_start = 16_u64
        .checked_add(table_bytes)
        .filter(|bytes| *bytes <= resource.stored_bytes)
        .ok_or("WIM archive resource table exceeds the safety limit.")?;
    let table_length = usize::try_from(table_bytes)
        .map_err(|_| "WIM archive resource table exceeds the safety limit.")?;
    let mut sizes = vec![0_u8; table_length];
    file.read_exact(&mut sizes)
        .map_err(|_| "WIM archive resource table exceeds the safety limit.")?;
    let mut stored_payload = 0_u64;
    for (index, chunk) in sizes.chunks_exact(4).enumerate() {
        let stored = u32::from_le_bytes(chunk.try_into().unwrap()) as u64;
        let expected =
            (output_bytes - index as u64 * u64::from(chunk_bytes)).min(u64::from(chunk_bytes));
        if stored > expected {
            return Err("WIM archive resource table exceeds the safety limit.".to_owned());
        }
        stored_payload = stored_payload
            .checked_add(stored)
            .ok_or("WIM archive resource table exceeds the safety limit.")?;
    }
    if payload_start
        .checked_add(stored_payload)
        .filter(|bytes| *bytes <= resource.stored_bytes)
        .is_none()
    {
        return Err("WIM archive resource table exceeds the safety limit.".to_owned());
    }
    Ok(output_bytes)
}

fn safe_wim_path(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.len() > MAX_WIM_PATH_BYTES || name.contains(['\\', ':', '\0']) {
        return Err(format!("WIM entry has an unsafe path: {name}"));
    }
    let mut relative = PathBuf::new();
    for component in name.split('/') {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.chars().any(char::is_control)
            || component.ends_with([' ', '.'])
            || component.encode_utf16().count() > 255
            || component.contains(['*', '?', '"', '<', '>', '|'])
            || super::is_reserved_windows_component(component)
        {
            return Err(format!("WIM entry has an unsafe path: {name}"));
        }
        relative.push(component);
    }
    Ok(relative)
}

fn image_component(index: u32, shown_name: &str) -> String {
    let label = shown_name
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
            {
                '_'
            } else {
                character
            }
        })
        .take(48)
        .collect::<String>()
        .trim_end_matches([' ', '.'])
        .to_owned();
    if label.is_empty() {
        format!("Image-{index}-Edition")
    } else {
        format!("Image-{index}-{label}")
    }
}

fn create_directories_safely(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("WIM entry has an unsafe path.".to_owned());
        };
        current.push(name);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let metadata = fs::symlink_metadata(&current).map_err(|error| {
                    format!(
                        "Could not inspect WIM extraction directory: {}: {error}",
                        current.display()
                    )
                })?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(format!(
                        "WIM extraction path is not a directory: {}",
                        current.display()
                    ));
                }
            }
            Err(error) => {
                return Err(format!(
                    "Could not create WIM extraction directory: {}: {error}",
                    current.display()
                ));
            }
        }
    }
    Ok(())
}

fn check_cancelled(cancel: Option<&CancellationToken>) -> Result<(), String> {
    super::check_cancelled(cancel)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(DIGITS[(byte >> 4) as usize] as char);
        output.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    output
}
