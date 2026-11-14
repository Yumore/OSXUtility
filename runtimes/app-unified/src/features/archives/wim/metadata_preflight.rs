use std::collections::BTreeSet;

use super::super::MAX_ENTRIES;
use super::MAX_WIM_PATH_BYTES;

const ENTRY_FIXED_BYTES: usize = 0x66;
const STREAM_FIXED_BYTES: usize = 0x26;
const MAX_METADATA_DEPTH: usize = 512;
const MAX_EXPANDED_PATH_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn preflight_metadata(bytes: &[u8]) -> Result<(), String> {
    let (security_end, security_count) = security_bounds(bytes)?;
    let mut descriptor_at = 8_usize
        .checked_add(security_count.checked_mul(8).ok_or_else(invalid_metadata)?)
        .ok_or_else(invalid_metadata)?;
    for index in 0..security_count {
        let size =
            usize::try_from(read_u64(bytes, 8 + index * 8)?).map_err(|_| invalid_metadata())?;
        descriptor_at = descriptor_at
            .checked_add(size)
            .filter(|end| *end <= security_end)
            .ok_or_else(invalid_metadata)?;
    }

    let root_at = align_eight(security_end).ok_or_else(invalid_metadata)?;
    let Some((_, root_children, root_name_bytes)) = scan_entry(bytes, root_at)? else {
        return Err(invalid_metadata());
    };
    if root_name_bytes != 0 {
        return Err(invalid_metadata());
    }

    let mut pending = Vec::new();
    if root_children != 0 {
        pending.push((root_children, 0_usize, 1_usize));
    }
    let mut visited = BTreeSet::new();
    visited.insert(root_at);
    let mut entry_count = 0_usize;
    let mut expanded_path_bytes = 0_usize;

    while let Some((mut at, parent_path_bytes, depth)) = pending.pop() {
        if depth > MAX_METADATA_DEPTH {
            return Err(invalid_metadata());
        }
        loop {
            let Some((next, children, component_bytes)) = scan_entry(bytes, at)? else {
                break;
            };
            if !visited.insert(at) {
                return Err(invalid_metadata());
            }
            if component_bytes == 0 {
                return Err(invalid_metadata());
            }
            entry_count = entry_count
                .checked_add(1)
                .filter(|count| *count <= MAX_ENTRIES)
                .ok_or_else(|| "Archive has too many entries.".to_owned())?;
            let path_bytes = parent_path_bytes
                .checked_add(usize::from(parent_path_bytes != 0))
                .and_then(|length| length.checked_add(component_bytes))
                .filter(|length| *length <= MAX_WIM_PATH_BYTES)
                .ok_or_else(metadata_limit)?;
            expanded_path_bytes = expanded_path_bytes
                .checked_add(path_bytes)
                .filter(|length| *length <= MAX_EXPANDED_PATH_BYTES)
                .ok_or_else(metadata_limit)?;
            if children != 0 {
                pending.push((children, path_bytes, depth + 1));
            }
            at = next;
        }
    }
    Ok(())
}

fn security_bounds(bytes: &[u8]) -> Result<(usize, usize), String> {
    if bytes.len() < 8 {
        return Err(invalid_metadata());
    }
    let total = usize::try_from(read_u32(bytes, 0)?).map_err(|_| invalid_metadata())?;
    let count = usize::try_from(read_u32(bytes, 4)?).map_err(|_| invalid_metadata())?;
    if total < 8 || total > bytes.len() || count > (total - 8) / 8 {
        return Err(invalid_metadata());
    }
    Ok((total, count))
}

fn scan_entry(bytes: &[u8], at: usize) -> Result<Option<(usize, usize, usize)>, String> {
    let length = usize::try_from(read_u64(bytes, at)?).map_err(|_| invalid_metadata())?;
    if length <= 8 {
        return Ok(None);
    }
    if length < ENTRY_FIXED_BYTES {
        return Err(invalid_metadata());
    }
    let entry_end = at
        .checked_add(length)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(invalid_metadata)?;
    let children = usize::try_from(read_u64(bytes, at + 0x10)?).map_err(|_| invalid_metadata())?;
    let stream_count = usize::from(read_u16(bytes, at + 0x60)?);
    let short_name_bytes = usize::from(read_u16(bytes, at + 0x62)?);
    let name_bytes = usize::from(read_u16(bytes, at + 0x64)?);
    let name_at = at + ENTRY_FIXED_BYTES;
    let _name_end = name_at
        .checked_add(name_bytes)
        .and_then(|end| end.checked_add(usize::from(name_bytes != 0) * 2))
        .and_then(|end| end.checked_add(short_name_bytes))
        .and_then(|end| end.checked_add(usize::from(short_name_bytes != 0) * 2))
        .filter(|end| *end <= entry_end)
        .ok_or_else(invalid_metadata)?;
    let component_bytes = utf16_len(bytes, name_at, name_bytes)?;
    let short_name_at = name_at + name_bytes + usize::from(name_bytes != 0) * 2;
    let _ = utf16_len(bytes, short_name_at, short_name_bytes)?;

    let mut stream_at = align_eight(entry_end).ok_or_else(invalid_metadata)?;
    for _ in 0..stream_count {
        let stream_length =
            usize::try_from(read_u64(bytes, stream_at)?).map_err(|_| invalid_metadata())?;
        let stream_name_bytes = usize::from(read_u16(bytes, stream_at + 0x24)?);
        if stream_length < STREAM_FIXED_BYTES
            || STREAM_FIXED_BYTES
                .checked_add(stream_name_bytes)
                .filter(|length| *length <= stream_length)
                .is_none()
        {
            return Err(invalid_metadata());
        }
        let stream_name_at = stream_at + STREAM_FIXED_BYTES;
        let _ = utf16_len(bytes, stream_name_at, stream_name_bytes)?;
        let stream_end = stream_at
            .checked_add(stream_length)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(invalid_metadata)?;
        stream_at = align_eight(stream_end).ok_or_else(invalid_metadata)?;
        if stream_at > bytes.len() {
            return Err(invalid_metadata());
        }
    }
    Ok(Some((stream_at, children, component_bytes)))
}

fn utf16_len(bytes: &[u8], at: usize, length: usize) -> Result<usize, String> {
    if length % 2 != 0 {
        return Err(invalid_metadata());
    }
    let end = at
        .checked_add(length)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(invalid_metadata)?;
    let units = bytes[at..end]
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]));
    let mut output_bytes = 0_usize;
    for decoded in char::decode_utf16(units) {
        let character = decoded.map_err(|_| invalid_metadata())?;
        output_bytes = output_bytes
            .checked_add(character.len_utf8())
            .ok_or_else(invalid_metadata)?;
    }
    Ok(output_bytes)
}

fn read_u16(bytes: &[u8], at: usize) -> Result<u16, String> {
    let end = at.checked_add(2).filter(|end| *end <= bytes.len());
    let Some(end) = end else {
        return Err(invalid_metadata());
    };
    Ok(u16::from_le_bytes(bytes[at..end].try_into().unwrap()))
}

fn read_u32(bytes: &[u8], at: usize) -> Result<u32, String> {
    let end = at.checked_add(4).filter(|end| *end <= bytes.len());
    let Some(end) = end else {
        return Err(invalid_metadata());
    };
    Ok(u32::from_le_bytes(bytes[at..end].try_into().unwrap()))
}

fn read_u64(bytes: &[u8], at: usize) -> Result<u64, String> {
    let end = at.checked_add(8).filter(|end| *end <= bytes.len());
    let Some(end) = end else {
        return Err(invalid_metadata());
    };
    Ok(u64::from_le_bytes(bytes[at..end].try_into().unwrap()))
}

fn align_eight(value: usize) -> Option<usize> {
    value.checked_add(7).map(|aligned| aligned & !7)
}

fn invalid_metadata() -> String {
    "WIM metadata contains unsupported data: invalid directory entry".to_owned()
}

fn metadata_limit() -> String {
    "WIM metadata exceeds the safety limit.".to_owned()
}
