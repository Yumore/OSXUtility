use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use libc::c_int;

#[path = "native/api.rs"]
mod api;
#[path = "native/field_key.rs"]
mod field_key;
#[path = "native/header.rs"]
mod header;
#[path = "native/library.rs"]
mod library;
#[path = "native/streams.rs"]
mod streams;

use super::entry::Entry;
use super::plan::Plan;
use api::Api;
use field_key::FieldKey;
use header::Header;
use streams::Streams;

use super::super::{CancellationToken, ProgressTracker, MAX_ENTRIES, MAX_EXPANDED_BYTES};

const MAX_FIELDS_PER_ENTRY: u32 = 256;
const MAX_AA_BLOB_FIELDS: usize = 256;
const MAX_AA_PATH_BYTES: usize = 4096;
const MAX_AA_COMPONENT_UNITS: usize = 255;
const MAX_AA_CUMULATIVE_PATH_BYTES: u64 = 64 * 1024 * 1024;
const MAX_AA_SIDE_DATA_BYTES: u64 = 64 * 1024 * 1024;
const AA_IO_CHUNK_BYTES: usize = 64 * 1024;
const FIELD_TYPE_UINT: c_int = 1;
const FIELD_TYPE_STRING: c_int = 2;
const FIELD_TYPE_BLOB: c_int = 5;
const ENTRY_TYPE_REGULAR: u64 = b'F' as u64;
const ENTRY_TYPE_DIRECTORY: u64 = b'D' as u64;
const ENTRY_TYPE_METADATA: u64 = b'M' as u64;

const PAT: FieldKey = FieldKey::from_bytes(*b"PAT\0");
const TYP: FieldKey = FieldKey::from_bytes(*b"TYP\0");
const SIZ: FieldKey = FieldKey::from_bytes(*b"SIZ\0");
const DAT: FieldKey = FieldKey::from_bytes(*b"DAT\0");
const HLC: FieldKey = FieldKey::from_bytes(*b"HLC\0");

pub(super) fn preview(source: &Path, cancel: Option<&CancellationToken>) -> Result<Plan, String> {
    let api = Api::load()?;
    let mut streams = Streams::open(&api, source)?;
    let mut entries = Vec::new();
    let mut names = BTreeMap::<String, bool>::new();
    let mut declared_bytes = 0_u64;
    let mut path_bytes = 0_u64;
    let mut side_data_bytes = 0_u64;
    let mut archive_entries = 0_usize;

    while let Some(pointer) = streams.read_header()? {
        check_cancelled(cancel)?;
        archive_entries = archive_entries
            .checked_add(1)
            .filter(|count| *count <= MAX_ENTRIES)
            .ok_or_else(archive_limit)?;
        let header = Header::new(&api, pointer);
        let (entry, blobs) = read_header_info(&api, header.as_ptr())?;
        if let Some(entry) = entry {
            path_bytes = path_bytes
                .checked_add(entry.path.as_os_str().len() as u64)
                .filter(|total| *total <= MAX_AA_CUMULATIVE_PATH_BYTES)
                .ok_or_else(archive_limit)?;
            add_entry(&mut names, &entry)?;
            declared_bytes = declared_bytes
                .checked_add(entry.bytes)
                .filter(|total| *total <= MAX_EXPANDED_BYTES)
                .ok_or_else(archive_limit)?;
            entries.push(entry);
        }
        consume_blobs(
            &mut streams,
            &blobs,
            None,
            &mut side_data_bytes,
            cancel,
            None,
        )?;
    }
    streams.close()?;
    Ok(Plan {
        entries,
        declared_bytes,
    })
}

pub(super) fn extract(
    source: &Path,
    output_root: &Path,
    expected: &Plan,
    progress: &mut ProgressTracker,
) -> Result<(), String> {
    let api = Api::load()?;
    let mut streams = Streams::open(&api, source)?;
    let mut entry_index = 0_usize;
    let mut declared_bytes = 0_u64;
    let mut path_bytes = 0_u64;
    let mut side_data_bytes = 0_u64;
    let mut archive_entries = 0_usize;

    while let Some(pointer) = streams.read_header()? {
        check_cancelled(Some(&progress.cancel))?;
        archive_entries = archive_entries
            .checked_add(1)
            .filter(|count| *count <= MAX_ENTRIES)
            .ok_or_else(archive_limit)?;
        let header = Header::new(&api, pointer);
        let (entry, blobs) = read_header_info(&api, header.as_ptr())?;
        let mut destination = None;
        if let Some(entry) = entry {
            if expected.entries.get(entry_index) != Some(&entry) {
                return Err("Apple Archive contents changed since preview.".to_owned());
            }
            entry_index += 1;
            path_bytes = path_bytes
                .checked_add(entry.path.as_os_str().len() as u64)
                .filter(|total| *total <= MAX_AA_CUMULATIVE_PATH_BYTES)
                .ok_or_else(archive_limit)?;
            declared_bytes = declared_bytes
                .checked_add(entry.bytes)
                .filter(|total| *total <= MAX_EXPANDED_BYTES)
                .ok_or_else(archive_limit)?;
            if entry.directory {
                progress.set_message(format!("Creating {}", entry.path.display()));
                create_directories_safely(output_root, &entry.path)?;
            } else {
                let parent = entry.path.parent().unwrap_or_else(|| Path::new(""));
                if !parent.as_os_str().is_empty() {
                    create_directories_safely(output_root, parent)?;
                }
                let output = output_root.join(&entry.path);
                progress.set_message(format!("Extracting {}", output.display()));
                destination = Some(
                    OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&output)
                        .map_err(|error| {
                            format!(
                                "Could not create Apple Archive output file: {}: {error}",
                                output.display()
                            )
                        })?,
                );
            }
        }
        let cancel = progress.cancel.clone();
        consume_blobs(
            &mut streams,
            &blobs,
            destination.as_mut(),
            &mut side_data_bytes,
            Some(&cancel),
            Some(progress),
        )?;
        if let Some(mut destination) = destination {
            destination
                .flush()
                .map_err(|error| format!("Could not flush Apple Archive output file: {error}"))?;
        }
    }
    streams.close()?;
    if entry_index != expected.entries.len() || declared_bytes != expected.declared_bytes {
        return Err("Apple Archive contents changed since preview.".to_owned());
    }
    Ok(())
}

fn read_header_info(
    api: &Api,
    header: *mut c_void,
) -> Result<(Option<Entry>, Vec<(FieldKey, u64, bool)>), String> {
    let field_count = unsafe { (api.header_field_count)(header) };
    if field_count == 0 || field_count > MAX_FIELDS_PER_ENTRY {
        return Err(archive_limit());
    }
    let payload_size = unsafe { (api.header_get_payload_size)(header) };
    if payload_size > MAX_EXPANDED_BYTES.saturating_add(MAX_AA_SIDE_DATA_BYTES) {
        return Err(archive_limit());
    }
    let mut pat_index = None;
    let mut typ_index = None;
    let mut siz_index = None;
    let mut dat_index = None;
    let mut has_hard_link = false;
    let mut blobs = Vec::new();
    let mut payload_sum = 0_u64;

    for index in 0..field_count {
        let key = unsafe { (api.header_field_key)(header, index) };
        let key_bytes = unsafe { key.bytes };
        if key_bytes == key_bytes_of(PAT) {
            assign_unique_field(&mut pat_index, index)?;
        } else if key_bytes == key_bytes_of(TYP) {
            assign_unique_field(&mut typ_index, index)?;
        } else if key_bytes == key_bytes_of(SIZ) {
            assign_unique_field(&mut siz_index, index)?;
        } else if key_bytes == key_bytes_of(DAT) {
            assign_unique_field(&mut dat_index, index)?;
        } else if key_bytes == key_bytes_of(HLC) {
            has_hard_link = true;
        }

        let field_type = unsafe { (api.header_field_type)(header, index) };
        if !(0..=FIELD_TYPE_BLOB).contains(&field_type) {
            return Err(invalid_entry());
        }
        if field_type == FIELD_TYPE_BLOB {
            if blobs.len() >= MAX_AA_BLOB_FIELDS {
                return Err(archive_limit());
            }
            let mut size = 0_u64;
            let mut offset = 0_u64;
            if unsafe { (api.header_get_blob)(header, index, &mut size, &mut offset) } != 0
                || offset
                    .checked_add(size)
                    .filter(|end| *end <= payload_size)
                    .is_none()
            {
                return Err("Apple Archive stream is invalid or unsupported.".to_owned());
            }
            payload_sum = payload_sum.checked_add(size).ok_or_else(archive_limit)?;
            blobs.push((key, size, key_bytes == key_bytes_of(DAT)));
        }
    }
    if payload_sum != payload_size {
        return Err("Apple Archive stream is invalid or unsupported.".to_owned());
    }

    let typ_index = typ_index.ok_or_else(invalid_entry)?;
    if unsafe { (api.header_field_type)(header, typ_index) } != FIELD_TYPE_UINT {
        return Err(invalid_entry());
    }
    let entry_type = field_uint(api, header, typ_index)?;
    if entry_type == ENTRY_TYPE_METADATA {
        for (_, _, is_data) in &mut blobs {
            *is_data = false;
        }
        return Ok((None, blobs));
    }
    if entry_type != ENTRY_TYPE_REGULAR && entry_type != ENTRY_TYPE_DIRECTORY {
        return Err("Apple Archive contains a link or special file.".to_owned());
    }
    if has_hard_link {
        return Err("Apple Archive contains a link or special file.".to_owned());
    }
    if dat_index
        .is_some_and(|index| unsafe { (api.header_field_type)(header, index) } != FIELD_TYPE_BLOB)
    {
        return Err(invalid_entry());
    }

    let pat_index = pat_index.ok_or_else(invalid_entry)?;
    if unsafe { (api.header_field_type)(header, pat_index) } != FIELD_TYPE_STRING {
        return Err(invalid_entry());
    }
    let path_name = field_string(api, header, pat_index)?;
    let directory = entry_type == ENTRY_TYPE_DIRECTORY;
    let path = safe_path(&path_name, directory)?;
    let data_size = blobs
        .iter()
        .find_map(|(key, size, _)| (key_bytes_of(*key) == key_bytes_of(DAT)).then_some(*size))
        .unwrap_or(0);
    if data_size > MAX_EXPANDED_BYTES {
        return Err(archive_limit());
    }
    let declared_size = match siz_index {
        Some(index) => {
            if unsafe { (api.header_field_type)(header, index) } != FIELD_TYPE_UINT {
                return Err(invalid_entry());
            }
            field_uint(api, header, index)?
        }
        None => data_size,
    };
    if declared_size != data_size || (directory && data_size != 0) {
        return Err(invalid_entry());
    }
    for (_, _, is_data) in &mut blobs {
        *is_data = entry_type == ENTRY_TYPE_REGULAR && *is_data;
    }
    Ok((
        Some(Entry {
            path,
            bytes: data_size,
            directory,
        }),
        blobs,
    ))
}

fn consume_blobs(
    streams: &mut Streams<'_>,
    blobs: &[(FieldKey, u64, bool)],
    mut destination: Option<&mut File>,
    side_data_bytes: &mut u64,
    cancel: Option<&CancellationToken>,
    mut progress: Option<&mut ProgressTracker>,
) -> Result<(), String> {
    let mut buffer = vec![0_u8; AA_IO_CHUNK_BYTES];
    for (key, size, is_data) in blobs {
        if !is_data {
            *side_data_bytes = side_data_bytes
                .checked_add(*size)
                .filter(|total| *total <= MAX_AA_SIDE_DATA_BYTES)
                .ok_or_else(archive_limit)?;
        }
        let mut remaining = *size;
        while remaining > 0 {
            check_cancelled(cancel)?;
            let amount = remaining.min(buffer.len() as u64) as usize;
            let chunk = &mut buffer[..amount];
            streams.read_blob(*key, chunk)?;
            if *is_data {
                if let Some(destination) = destination.as_deref_mut() {
                    destination
                        .write_all(chunk)
                        .map_err(|_| "Could not write Apple Archive output file.".to_owned())?;
                    if let Some(progress) = progress.as_deref_mut() {
                        progress.advance(amount as u64);
                    }
                }
            }
            remaining -= amount as u64;
        }
    }
    Ok(())
}

fn field_uint(api: &Api, header: *mut c_void, index: u32) -> Result<u64, String> {
    let mut value = 0_u64;
    if unsafe { (api.header_get_uint)(header, index, &mut value) } == 0 {
        Ok(value)
    } else {
        Err(invalid_entry())
    }
}

fn field_string(api: &Api, header: *mut c_void, index: u32) -> Result<String, String> {
    let mut length = 0_usize;
    let status =
        unsafe { (api.header_get_string)(header, index, 0, std::ptr::null_mut(), &mut length) };
    if status != 0 || length > MAX_AA_PATH_BYTES {
        return Err(archive_limit());
    }
    let capacity = length.checked_add(1).ok_or_else(archive_limit)?;
    let mut bytes = vec![0_u8; capacity];
    let status = unsafe {
        (api.header_get_string)(
            header,
            index,
            bytes.len(),
            bytes.as_mut_ptr().cast(),
            &mut length,
        )
    };
    if status != 0 || length > MAX_AA_PATH_BYTES || bytes.get(length) != Some(&0) {
        return Err(invalid_entry());
    }
    String::from_utf8(bytes[..length].to_vec()).map_err(|_| invalid_entry())
}

fn assign_unique_field(slot: &mut Option<u32>, index: u32) -> Result<(), String> {
    if slot.replace(index).is_some() {
        Err(invalid_entry())
    } else {
        Ok(())
    }
}

fn key_bytes_of(key: FieldKey) -> [u8; 4] {
    unsafe { key.bytes }
}

fn safe_path(name: &str, directory: bool) -> Result<PathBuf, String> {
    let name = if directory {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    if name.is_empty()
        || name.len() > MAX_AA_PATH_BYTES
        || name.starts_with('/')
        || name.contains(['\\', ':', '\0'])
    {
        return Err(format!("Apple Archive contains an unsafe path: {name}"));
    }
    let mut path = PathBuf::new();
    for component in name.split('/') {
        if component.is_empty()
            || component == "."
            || component == ".."
            || component.chars().any(char::is_control)
            || component.ends_with([' ', '.'])
            || component.encode_utf16().count() > MAX_AA_COMPONENT_UNITS
            || component.contains(['*', '?', '"', '<', '>', '|'])
            || super::super::is_reserved_windows_component(component)
        {
            return Err(format!("Apple Archive contains an unsafe path: {name}"));
        }
        path.push(component);
    }
    Ok(path)
}

fn add_entry(names: &mut BTreeMap<String, bool>, entry: &Entry) -> Result<(), String> {
    let key = entry.path.to_string_lossy().to_lowercase();
    if names.contains_key(&key) {
        return Err(format!(
            "Apple Archive contains a duplicate path: {}",
            entry.path.display()
        ));
    }
    let mut ancestor = key.as_str();
    while let Some(separator) = ancestor.rfind('/') {
        ancestor = &ancestor[..separator];
        if names.get(ancestor) == Some(&false) {
            return Err("Apple Archive contains conflicting file and directory paths.".to_owned());
        }
    }
    if !entry.directory {
        let prefix = format!("{key}/");
        if names
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(name, _)| name.starts_with(&prefix))
        {
            return Err("Apple Archive contains conflicting file and directory paths.".to_owned());
        }
    }
    names.insert(key, entry.directory);
    Ok(())
}

fn create_directories_safely(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("Apple Archive contains an unsafe path.".to_owned());
        };
        current.push(name);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let metadata = fs::symlink_metadata(&current).map_err(|_| {
                    format!(
                        "Could not inspect Apple Archive output directory: {}",
                        current.display()
                    )
                })?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(format!(
                        "Apple Archive output path is not a directory: {}",
                        current.display()
                    ));
                }
            }
            Err(error) => {
                return Err(format!(
                    "Could not create Apple Archive output directory: {}: {error}",
                    current.display()
                ));
            }
        }
    }
    Ok(())
}

fn check_cancelled(cancel: Option<&CancellationToken>) -> Result<(), String> {
    super::super::check_cancelled(cancel)
}

fn invalid_entry() -> String {
    "Apple Archive format contains an unsupported entry.".to_owned()
}

fn archive_limit() -> String {
    "Apple Archive exceeds the safety limit.".to_owned()
}
