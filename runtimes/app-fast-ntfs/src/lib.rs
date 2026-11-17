use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct ScanRequest {
    pub roots: Vec<PathBuf>,
    pub excludes: Vec<PathBuf>,
    pub minimum_size_bytes: u64,
    pub result_limit: usize,
    pub skip_optional_images: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LargeFileCandidate {
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScanOutcome {
    Complete(Vec<LargeFileCandidate>),
    Cancelled,
}

pub fn scan_roots(
    request: &ScanRequest,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<ScanOutcome, String> {
    scan_roots_with_progress(request, is_cancelled, &|_| {})
}

pub fn scan_roots_with_progress(
    request: &ScanRequest,
    is_cancelled: &dyn Fn() -> bool,
    on_entries_scanned: &dyn Fn(u64),
) -> Result<ScanOutcome, String> {
    #[cfg(windows)]
    {
        windows::scan_roots(request, is_cancelled, on_entries_scanned)
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = (request, is_cancelled, on_entries_scanned);
        Err("MFT scanning only supports Windows NTFS volumes".to_owned())
    }
}

pub fn run_cli() -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::run().map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("fast_large_files only supports Windows NTFS volumes".to_owned())
    }
}

#[cfg(windows)]
mod windows {
    use super::{LargeFileCandidate, ScanOutcome, ScanRequest};
    use std::collections::HashSet;
    use std::env;
    use std::error::Error;
    use std::fs::File;
    use std::io::{self, Read, Seek, SeekFrom};
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::{Component, Path, PathBuf};

    type Result<T> = std::result::Result<T, Box<dyn Error>>;

    const FILE_SHARE_ALL: u32 = 0x7;
    const ROOT_RECORD: usize = 5;
    const INVALID_INDEX: usize = usize::MAX;

    const ATTR_FILE_NAME: u32 = 0x30;
    const ATTR_DATA: u32 = 0x80;
    const ATTR_REPARSE_POINT: u32 = 0xC0;
    const ATTR_END: u32 = 0xFFFF_FFFF;

    const FILE_RECORD_IN_USE: u16 = 0x0001;
    const FILE_RECORD_DIRECTORY: u16 = 0x0002;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

    const MAX_MFT_BYTES: u64 = 256 * 1024 * 1024;
    const MAX_MFT_RECORD_SIZE: usize = 64 * 1024;
    const MAX_DATA_RUNS: usize = 4096;
    const MAX_ROOTS: usize = 26;
    const MAX_EXCLUDES: usize = 1024;
    const MAX_RESULTS: usize = 2000;
    const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
    const MAX_PATH_DEPTH: usize = 2048;
    const MAX_PATH_UTF16_UNITS: usize = 32_767;
    const READ_CHUNK_SIZE: u64 = 1 << 20;

    pub fn run() -> Result<()> {
        let args = Args::parse()?;
        let request = ScanRequest {
            roots: args.roots,
            excludes: args.excludes,
            minimum_size_bytes: args.min_bytes,
            result_limit: args.limit,
            skip_optional_images: args.skip_optional,
        };
        let outcome = super::scan_roots(&request, &|| false).map_err(invalid_data)?;
        let ScanOutcome::Complete(rows) = outcome else {
            return Err(invalid_data("MFT scan cancelled").into());
        };
        for row in rows {
            println!(
                "{{\"size\":{},\"path\":\"{}\"}}",
                row.size_bytes,
                json_escape(&row.path.display().to_string())
            );
        }

        Ok(())
    }

    pub(super) fn scan_roots(
        request: &ScanRequest,
        is_cancelled: &dyn Fn() -> bool,
        on_entries_scanned: &dyn Fn(u64),
    ) -> Result<ScanOutcome> {
        if request.roots.is_empty() || request.roots.len() > MAX_ROOTS {
            return Err(invalid_input("scan requires between 1 and 26 drive roots").into());
        }
        if request.excludes.len() > MAX_EXCLUDES {
            return Err(invalid_input("too many excluded paths").into());
        }
        if request.minimum_size_bytes == 0 {
            return Err(invalid_input("minimum file size must be greater than zero").into());
        }
        if request.result_limit > MAX_RESULTS {
            return Err(invalid_input("result limit cannot exceed 2000 results").into());
        }

        let limit = if request.result_limit == 0 {
            MAX_RESULTS
        } else {
            request.result_limit
        };
        let mut rows = Vec::new();
        let mut output_budget = MAX_OUTPUT_BYTES;
        let mut entries_scanned = 0u64;
        for root in &request.roots {
            if is_cancelled() {
                return Ok(ScanOutcome::Cancelled);
            }
            let root_entries_scanned = std::cell::Cell::new(0u64);
            let entries_before_root = entries_scanned;
            let Some(mut root_rows) = scan_root(
                root,
                request.minimum_size_bytes,
                limit,
                request.skip_optional_images,
                &request.excludes,
                &mut output_budget,
                is_cancelled,
                &|count| {
                    root_entries_scanned.set(count);
                    on_entries_scanned(entries_before_root.saturating_add(count));
                },
            )?
            else {
                return Ok(ScanOutcome::Cancelled);
            };
            entries_scanned = entries_before_root.saturating_add(root_entries_scanned.get());
            rows.append(&mut root_rows);
            rows.sort_by(|left, right| {
                right
                    .size
                    .cmp(&left.size)
                    .then_with(|| normalize_path(&left.path).cmp(&normalize_path(&right.path)))
            });
            rows.truncate(limit);
        }
        Ok(ScanOutcome::Complete(
            rows.into_iter()
                .map(|row| LargeFileCandidate {
                    path: row.path,
                    size_bytes: row.size,
                })
                .collect(),
        ))
    }

    #[derive(Debug)]
    struct Args {
        roots: Vec<PathBuf>,
        excludes: Vec<PathBuf>,
        min_bytes: u64,
        limit: usize,
        skip_optional: bool,
    }

    impl Args {
        fn parse() -> Result<Self> {
            let mut roots = Vec::new();
            let mut excludes = Vec::new();
            let mut min_bytes = 300 * 1024 * 1024;
            let mut limit = 300usize;
            let mut skip_optional = false;

            let mut args = env::args().skip(1);
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--root" => roots.push(PathBuf::from(next_value(&mut args, "--root")?)),
                    "--exclude" => {
                        excludes.push(PathBuf::from(next_value(&mut args, "--exclude")?))
                    }
                    "--min-bytes" => {
                        min_bytes = next_value(&mut args, "--min-bytes")?
                            .parse()
                            .map_err(|_| invalid_input("--min-bytes must be an integer"))?;
                    }
                    "--limit" => {
                        limit = next_value(&mut args, "--limit")?
                            .parse()
                            .map_err(|_| invalid_input("--limit must be an integer"))?;
                    }
                    "--skip-optional" => {
                        let value = next_value(&mut args, "--skip-optional")?;
                        skip_optional = matches!(
                            value.to_ascii_lowercase().as_str(),
                            "1" | "true" | "yes" | "y"
                        );
                    }
                    "--help" | "-h" => {
                        print_help();
                        std::process::exit(0);
                    }
                    other if other.starts_with('-') => {
                        return Err(invalid_input(format!("unknown argument: {other}")).into());
                    }
                    positional => roots.push(PathBuf::from(positional)),
                }
            }

            if roots.is_empty() {
                roots.push(PathBuf::from("C:\\"));
            }
            if roots.len() > MAX_ROOTS {
                return Err(invalid_input("at most 26 drive roots can be scanned").into());
            }
            if excludes.len() > MAX_EXCLUDES {
                return Err(invalid_input("too many excluded paths").into());
            }
            if min_bytes == 0 {
                return Err(invalid_input("--min-bytes must be greater than zero").into());
            }
            if limit > MAX_RESULTS {
                return Err(invalid_input("--limit cannot exceed 2000 results").into());
            }
            if limit == 0 {
                limit = MAX_RESULTS;
            }

            Ok(Self {
                roots,
                excludes,
                min_bytes,
                limit,
                skip_optional,
            })
        }
    }

    fn next_value(args: &mut impl Iterator<Item = String>, name: &str) -> Result<String> {
        args.next()
            .ok_or_else(|| invalid_input(format!("missing value for {name}")).into())
    }

    fn print_help() {
        eprintln!(
            "Usage: fast_large_files.exe --root C:\\ --min-bytes 524288000 --limit 200 --skip-optional 1 [--exclude PATH]..."
        );
    }

    #[derive(Debug, Clone)]
    struct FastLargeFile {
        path: PathBuf,
        size: u64,
    }

    #[derive(Debug, Clone, Default)]
    struct FastRecord {
        active: bool,
        parent: u64,
        base_ref: u64,
        name: String,
        is_dir: bool,
        is_reparse: bool,
        size: u64,
    }

    #[derive(Debug, Clone, Copy)]
    struct NtfsLayout {
        bytes_per_sector: usize,
        cluster_size: u64,
        record_size: usize,
    }

    #[derive(Debug, Clone, Copy)]
    struct DataRun {
        lcn: i64,
        clusters: u64,
    }

    fn scan_root(
        root: &Path,
        min_bytes: u64,
        limit: usize,
        skip_optional: bool,
        exclude_prefixes: &[PathBuf],
        output_budget: &mut usize,
        is_cancelled: &dyn Fn() -> bool,
        on_entries_scanned: &dyn Fn(u64),
    ) -> Result<Option<Vec<FastLargeFile>>> {
        if is_cancelled() {
            return Ok(None);
        }
        let drive = drive_letter(root).ok_or_else(|| {
            invalid_input(format!(
                "fast MFT backend only supports drive roots, got {}",
                root.display()
            ))
        })?;
        let drive = drive.to_ascii_uppercase();
        let drive_root = PathBuf::from(format!("{drive}:\\"));
        let volume = open_volume(drive)?;
        let mut reader = SectorReader::new(volume);

        let (layout, mft_runs, mft_size) = load_layout_and_mft_runs(&mut reader)?;
        if mft_size == 0 || mft_size > MAX_MFT_BYTES {
            return Err(invalid_data("$MFT size exceeds the supported scan limit").into());
        }
        let record_size = u64::try_from(layout.record_size)
            .map_err(|_| invalid_data("invalid MFT record size"))?;
        let entry_count = usize::try_from(
            mft_size
                .checked_add(record_size - 1)
                .ok_or_else(|| invalid_data("$MFT entry count overflow"))?
                / record_size,
        )
        .map_err(|_| invalid_data("$MFT entry count is not supported"))?;
        if entry_count <= ROOT_RECORD {
            return Ok(Some(Vec::new()));
        }

        let mut records = vec![FastRecord::default(); entry_count];
        if let Err(error) = read_records_from_runs(
            &mut reader,
            &mft_runs,
            layout,
            mft_size,
            &mut records,
            is_cancelled,
            on_entries_scanned,
        ) {
            if is_cancelled() {
                return Ok(None);
            }
            return Err(error);
        }
        if is_cancelled() || merge_extension_records(&mut records, is_cancelled) {
            return Ok(None);
        }

        if ROOT_RECORD < records.len() {
            records[ROOT_RECORD].active = true;
            records[ROOT_RECORD].is_dir = true;
            records[ROOT_RECORD].parent = ROOT_RECORD as u64;
        }

        let rows = build_large_file_entries(
            &records,
            &drive_root,
            min_bytes,
            limit,
            skip_optional,
            exclude_prefixes,
            output_budget,
            is_cancelled,
        );
        match rows {
            Ok(rows) => Ok(Some(rows)),
            Err(error) if is_cancelled() => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn open_volume(drive: char) -> io::Result<File> {
        let volume_path = format!("\\\\.\\{drive}:");
        File::options()
            .read(true)
            .share_mode(FILE_SHARE_ALL)
            .open(volume_path)
    }

    fn load_layout_and_mft_runs<R: Read + Seek>(
        reader: &mut R,
    ) -> Result<(NtfsLayout, Vec<DataRun>, u64)> {
        let mut boot = [0u8; 512];
        reader.seek(SeekFrom::Start(0))?;
        reader.read_exact(&mut boot)?;

        if &boot[3..11] != b"NTFS    " {
            return Err(invalid_data("volume is not NTFS").into());
        }

        let bytes_per_sector = read_u16(&boot, 11) as usize;
        let sectors_per_cluster = boot[13] as u64;
        if !(512..=4096).contains(&bytes_per_sector)
            || !bytes_per_sector.is_power_of_two()
            || sectors_per_cluster == 0
            || !sectors_per_cluster.is_power_of_two()
        {
            return Err(invalid_data("invalid NTFS boot sector").into());
        }

        let cluster_size = (bytes_per_sector as u64)
            .checked_mul(sectors_per_cluster)
            .filter(|size| *size <= 2 * 1024 * 1024)
            .ok_or_else(|| invalid_data("invalid NTFS cluster size"))?;
        let clusters_per_record = boot[64] as i8;
        let record_size = if clusters_per_record < 0 {
            let exponent = (-i32::from(clusters_per_record)) as u32;
            1usize
                .checked_shl(exponent)
                .ok_or_else(|| invalid_data("invalid MFT record size"))?
        } else {
            let clusters = clusters_per_record as u64;
            usize::try_from(
                cluster_size
                    .checked_mul(clusters)
                    .ok_or_else(|| invalid_data("invalid MFT record size"))?,
            )
            .map_err(|_| invalid_data("invalid MFT record size"))?
        };
        if !(512..=MAX_MFT_RECORD_SIZE).contains(&record_size) {
            return Err(invalid_data("invalid MFT record size").into());
        }

        let mft_lcn = read_i64(&boot, 48);
        if mft_lcn < 0 {
            return Err(invalid_data("invalid MFT LCN").into());
        }

        let layout = NtfsLayout {
            bytes_per_sector,
            cluster_size,
            record_size,
        };

        let mut mft_record = vec![0u8; record_size];
        let mft_offset = (mft_lcn as u64)
            .checked_mul(cluster_size)
            .ok_or_else(|| invalid_data("invalid MFT offset"))?;
        reader.seek(SeekFrom::Start(mft_offset))?;
        reader.read_exact(&mut mft_record)?;
        apply_fixup(&mut mft_record, bytes_per_sector)?;
        let (runs, mft_size) = parse_mft_data_runs(&mft_record)?;
        if mft_size == 0 || mft_size > MAX_MFT_BYTES {
            return Err(invalid_data("$MFT size exceeds the supported scan limit").into());
        }
        Ok((layout, runs, mft_size))
    }

    fn read_records_from_runs<R: Read + Seek>(
        reader: &mut R,
        runs: &[DataRun],
        layout: NtfsLayout,
        mft_size: u64,
        records: &mut [FastRecord],
        is_cancelled: &dyn Fn() -> bool,
        on_entries_scanned: &dyn Fn(u64),
    ) -> Result<()> {
        let buffer_size = (READ_CHUNK_SIZE as usize).max(layout.record_size);
        let mut buffer = vec![0u8; buffer_size];
        let mut logical_offset = 0u64;
        let mut entries_scanned = 0u64;

        for run in runs {
            if is_cancelled() {
                return Err(invalid_input("MFT scan cancelled").into());
            }
            if logical_offset >= mft_size {
                break;
            }
            let run_bytes = run
                .clusters
                .checked_mul(layout.cluster_size)
                .ok_or_else(|| invalid_data("NTFS data run size overflow"))?
                .min(mft_size - logical_offset);
            if run.lcn < 0 {
                logical_offset = logical_offset
                    .checked_add(run_bytes)
                    .ok_or_else(|| invalid_data("NTFS logical offset overflow"))?;
                continue;
            }

            let mut run_offset = 0u64;
            while run_offset < run_bytes {
                if is_cancelled() {
                    return Err(invalid_input("MFT scan cancelled").into());
                }
                let remaining = usize::try_from(run_bytes - run_offset).unwrap_or(usize::MAX);
                let mut read_len = remaining.min(buffer.len());
                read_len = (read_len / layout.record_size) * layout.record_size;
                if read_len == 0 {
                    break;
                }

                let disk_offset = (run.lcn as u64)
                    .checked_mul(layout.cluster_size)
                    .and_then(|offset| offset.checked_add(run_offset))
                    .ok_or_else(|| invalid_data("NTFS disk offset overflow"))?;
                reader.seek(SeekFrom::Start(disk_offset))?;
                reader.read_exact(&mut buffer[..read_len])?;

                let logical_record_offset = logical_offset
                    .checked_add(run_offset)
                    .ok_or_else(|| invalid_data("NTFS logical offset overflow"))?;
                let base_record =
                    usize::try_from(logical_record_offset / layout.record_size as u64)
                        .map_err(|_| invalid_data("NTFS record index is not supported"))?;
                let entries_before_chunk = entries_scanned;
                for (record_offset, record_bytes) in buffer[..read_len]
                    .chunks_exact(layout.record_size)
                    .enumerate()
                {
                    let record_num = base_record + record_offset;
                    if record_num >= records.len() {
                        break;
                    }

                    entries_scanned = entries_scanned.saturating_add(1);
                    let mut temp = record_bytes.to_vec();
                    if let Some(record) =
                        parse_file_record(record_num as u64, &mut temp, layout.bytes_per_sector)
                    {
                        records[record_num] = record;
                    }
                }
                if entries_scanned / 4_096 > entries_before_chunk / 4_096 {
                    on_entries_scanned(entries_scanned);
                }

                run_offset = run_offset
                    .checked_add(read_len as u64)
                    .ok_or_else(|| invalid_data("NTFS run offset overflow"))?;
            }

            logical_offset = logical_offset
                .checked_add(run_bytes)
                .ok_or_else(|| invalid_data("NTFS logical offset overflow"))?;
        }

        if logical_offset < mft_size {
            return Err(invalid_data("NTFS data runs do not cover the declared $MFT size").into());
        }
        if entries_scanned > 0 {
            on_entries_scanned(entries_scanned);
        }
        Ok(())
    }

    fn parse_file_record(
        record_num: u64,
        record: &mut [u8],
        bytes_per_sector: usize,
    ) -> Option<FastRecord> {
        if record.len() < 64 || &record[0..4] != b"FILE" {
            return None;
        }
        if apply_fixup(record, bytes_per_sector).is_err() {
            return None;
        }

        let attr_offset = read_u16(record, 20) as usize;
        let flags = read_u16(record, 22);
        if flags & FILE_RECORD_IN_USE == 0 {
            return None;
        }
        let base_ref = read_u64(record, 32) & 0x0000_FFFF_FFFF_FFFF;

        let mut offset = attr_offset;
        let mut best_name: Option<(u8, u64, String, u32)> = None;
        let mut size = 0u64;
        let mut is_reparse = false;

        while offset + 16 <= record.len() {
            let attr_type = read_u32(record, offset);
            if attr_type == ATTR_END {
                break;
            }
            let attr_len = read_u32(record, offset + 4) as usize;
            if attr_len < 16 || offset + attr_len > record.len() {
                break;
            }

            let non_resident = record[offset + 8] != 0;
            let name_len = record[offset + 9];
            match attr_type {
                ATTR_FILE_NAME => {
                    if !non_resident && offset + 22 <= record.len() {
                        let value_len = read_u32(record, offset + 16) as usize;
                        let value_offset = read_u16(record, offset + 20) as usize;
                        let start = offset + value_offset;
                        if start + value_len <= record.len() {
                            if let Some((score, parent, name, file_attrs)) =
                                parse_file_name_value(&record[start..start + value_len])
                            {
                                let replace = best_name
                                    .as_ref()
                                    .map(|(best_score, _, _, _)| score > *best_score)
                                    .unwrap_or(true);
                                if replace {
                                    best_name = Some((score, parent, name, file_attrs));
                                }
                            }
                        }
                    }
                }
                ATTR_DATA => {
                    if name_len == 0 && flags & FILE_RECORD_DIRECTORY == 0 {
                        if non_resident && offset + 56 <= record.len() {
                            size = read_u64(record, offset + 48);
                        } else if !non_resident && offset + 20 <= record.len() {
                            size = read_u32(record, offset + 16) as u64;
                        }
                    }
                }
                ATTR_REPARSE_POINT => {
                    is_reparse = true;
                }
                _ => {}
            }

            offset += attr_len;
        }

        let (parent, name, file_attrs) = match best_name {
            Some((_score, parent, name, file_attrs)) => (parent, name, file_attrs),
            None if record_num == ROOT_RECORD as u64 => (ROOT_RECORD as u64, String::new(), 0),
            None if base_ref != 0 && size > 0 => (INVALID_INDEX as u64, String::new(), 0),
            None => return None,
        };

        is_reparse |= file_attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        Some(FastRecord {
            active: true,
            parent,
            base_ref,
            name,
            is_dir: flags & FILE_RECORD_DIRECTORY != 0,
            is_reparse,
            size,
        })
    }

    fn merge_extension_records(
        records: &mut [FastRecord],
        is_cancelled: &dyn Fn() -> bool,
    ) -> bool {
        let mut extensions = Vec::new();
        for (idx, record) in records.iter().enumerate() {
            if idx % 1024 == 0 && is_cancelled() {
                return true;
            }
            if record.active && record.base_ref != 0 && record.size > 0 {
                if let Ok(base_idx) = usize::try_from(record.base_ref) {
                    extensions.push((idx, base_idx, record.size));
                }
            }
        }

        for (position, (idx, base_idx, size)) in extensions.into_iter().enumerate() {
            if position % 1024 == 0 && is_cancelled() {
                return true;
            }
            if base_idx < records.len() && records[base_idx].active {
                records[base_idx].size = records[base_idx].size.max(size);
            }
            records[idx].active = false;
            records[idx].size = 0;
        }
        false
    }

    fn parse_file_name_value(value: &[u8]) -> Option<(u8, u64, String, u32)> {
        if value.len() < 66 {
            return None;
        }
        let parent = read_u64(value, 0) & 0x0000_FFFF_FFFF_FFFF;
        let file_attrs = read_u32(value, 56);
        let name_len = value[64] as usize;
        let namespace = value[65];
        let name_start = 66usize;
        let name_bytes = name_len.checked_mul(2)?;
        if name_start + name_bytes > value.len() {
            return None;
        }

        let mut chars = Vec::with_capacity(name_len);
        for chunk in value[name_start..name_start + name_bytes].chunks_exact(2) {
            chars.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        let name = String::from_utf16(&chars).ok()?;
        let score = match namespace {
            1 | 3 => 3,
            0 => 2,
            _ => 1,
        };
        Some((score, parent, name, file_attrs))
    }

    fn parse_mft_data_runs(record: &[u8]) -> Result<(Vec<DataRun>, u64)> {
        let attr_offset = read_u16(record, 20) as usize;
        let mut offset = attr_offset;

        while offset + 64 <= record.len() {
            let attr_type = read_u32(record, offset);
            if attr_type == ATTR_END {
                break;
            }
            let attr_len = read_u32(record, offset + 4) as usize;
            if attr_len < 16 || offset + attr_len > record.len() {
                break;
            }
            let non_resident = record[offset + 8] != 0;
            let name_len = record[offset + 9];
            if attr_type == ATTR_DATA && non_resident && name_len == 0 {
                let run_offset = read_u16(record, offset + 32) as usize;
                let real_size = read_u64(record, offset + 48);
                if offset + run_offset > offset + attr_len {
                    return Err(invalid_data("invalid $MFT data run offset").into());
                }
                let runs = parse_runlist(&record[offset + run_offset..offset + attr_len])?;
                if runs.is_empty() {
                    return Err(invalid_data("$MFT data run list is empty").into());
                }
                return Ok((runs, real_size));
            }
            offset += attr_len;
        }

        Err(invalid_data("$MFT unnamed non-resident data attribute not found").into())
    }

    fn parse_runlist(data: &[u8]) -> Result<Vec<DataRun>> {
        let mut runs = Vec::new();
        let mut idx = 0usize;
        let mut current_lcn = 0i64;

        while idx < data.len() {
            let header = data[idx];
            idx += 1;
            if header == 0 {
                return Ok(runs);
            }
            let len_size = (header & 0x0F) as usize;
            let off_size = (header >> 4) as usize;
            if len_size == 0 || len_size > 8 || off_size > 8 {
                return Err(invalid_data("invalid NTFS data run field width").into());
            }
            let field_end = idx
                .checked_add(len_size)
                .and_then(|end| end.checked_add(off_size))
                .ok_or_else(|| invalid_data("NTFS data run offset overflow"))?;
            if field_end > data.len() {
                return Err(invalid_data("truncated NTFS data run").into());
            }

            let clusters = read_uint_var(&data[idx..idx + len_size]);
            idx += len_size;
            if clusters == 0 {
                return Err(invalid_data("NTFS data run has zero clusters").into());
            }

            if off_size == 0 {
                if runs.len() >= MAX_DATA_RUNS {
                    return Err(
                        invalid_data("NTFS data run count exceeds the supported limit").into(),
                    );
                }
                runs.push(DataRun { lcn: -1, clusters });
                continue;
            }

            let lcn_delta = read_int_var(&data[idx..idx + off_size]);
            idx += off_size;
            current_lcn = current_lcn
                .checked_add(lcn_delta)
                .ok_or_else(|| invalid_data("NTFS data run LCN overflow"))?;
            if current_lcn < 0 {
                return Err(invalid_data("NTFS data run resolved to a negative LCN").into());
            }
            if runs.len() >= MAX_DATA_RUNS {
                return Err(invalid_data("NTFS data run count exceeds the supported limit").into());
            }
            runs.push(DataRun {
                lcn: current_lcn,
                clusters,
            });
        }

        Err(invalid_data("unterminated NTFS data run list").into())
    }

    fn apply_fixup(record: &mut [u8], bytes_per_sector: usize) -> Result<()> {
        if record.len() < 8 || bytes_per_sector < 2 {
            return Err(invalid_data("invalid file record").into());
        }
        let usa_offset = read_u16(record, 4) as usize;
        let usa_count = read_u16(record, 6) as usize;
        if usa_count < 2 || usa_offset + usa_count * 2 > record.len() {
            return Err(invalid_data("invalid update sequence array").into());
        }

        let sequence = [record[usa_offset], record[usa_offset + 1]];
        for i in 1..usa_count {
            let sector_tail = i
                .checked_mul(bytes_per_sector)
                .and_then(|value| value.checked_sub(2))
                .ok_or_else(|| invalid_data("invalid update sequence sector offset"))?;
            if sector_tail + 2 > record.len() {
                return Err(invalid_data("update sequence exceeds file record").into());
            }
            if record[sector_tail..sector_tail + 2] != sequence {
                return Err(invalid_data("file record update sequence mismatch").into());
            }
            let replacement = usa_offset + i * 2;
            let replacement_bytes = [record[replacement], record[replacement + 1]];
            record[sector_tail..sector_tail + 2].copy_from_slice(&replacement_bytes);
        }
        Ok(())
    }

    fn build_large_file_entries(
        records: &[FastRecord],
        drive_root: &Path,
        min_bytes: u64,
        limit: usize,
        skip_optional: bool,
        exclude_prefixes: &[PathBuf],
        output_budget: &mut usize,
        is_cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<FastLargeFile>> {
        let mut refs = Vec::new();
        for (idx, rec) in records.iter().enumerate() {
            if idx % 1024 == 0 && is_cancelled() {
                return Err(invalid_input("MFT scan cancelled").into());
            }
            if rec.active && !rec.is_dir && !rec.is_reparse && rec.size >= min_bytes {
                refs.push((idx, rec.size));
            }
        }
        refs.sort_by_key(|item| std::cmp::Reverse(item.1));

        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for (idx, size) in refs {
            if is_cancelled() {
                return Err(invalid_input("MFT scan cancelled").into());
            }
            if limit > 0 && rows.len() >= limit {
                break;
            }
            let Some(path) = build_path(records, idx, drive_root) else {
                continue;
            };
            if is_ntfs_metadata_or_protected_path(&path, drive_root) {
                continue;
            }
            if should_skip_large_file_path(&path, skip_optional) {
                continue;
            }
            if is_excluded_large_file_path(&path, exclude_prefixes) {
                continue;
            }

            let key = normalize_path(&path);
            if seen.insert(key) {
                let serialized_path = path.to_string_lossy();
                let serialized_bytes = json_escape(&serialized_path).len().saturating_add(32);
                if serialized_bytes > *output_budget {
                    return Err(
                        invalid_data("MFT result output exceeds the supported size limit").into(),
                    );
                }
                *output_budget -= serialized_bytes;
                rows.push(FastLargeFile { path, size });
            }
        }

        Ok(rows)
    }

    fn build_path(records: &[FastRecord], idx: usize, drive_root: &Path) -> Option<PathBuf> {
        let mut current = idx;
        let mut segments = Vec::new();
        let mut path_units = drive_root
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .count();

        while current != ROOT_RECORD {
            if segments.len() >= MAX_PATH_DEPTH {
                return None;
            }
            let rec = records.get(current)?;
            if !rec.active
                || rec.is_reparse
                || rec.name.is_empty()
                || matches!(rec.name.as_str(), "." | "..")
                || rec.name.chars().any(|character| {
                    character == '\0'
                        || character == '\\'
                        || character == '/'
                        || matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*')
                        || character.is_control()
                })
            {
                return None;
            }
            path_units = path_units.checked_add(rec.name.encode_utf16().count() + 1)?;
            if path_units > MAX_PATH_UTF16_UNITS {
                return None;
            }
            segments.push(rec.name.clone());
            let parent = usize::try_from(rec.parent).ok()?;
            if parent >= records.len() {
                return None;
            }
            current = parent;
        }

        segments.reverse();
        let mut path = drive_root.to_path_buf();
        for segment in segments {
            path.push(segment);
        }
        Some(path)
    }

    fn should_skip_large_file_path(path: &Path, skip_optional: bool) -> bool {
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
        else {
            return false;
        };
        let ext = path
            .extension()
            .map(|ext| format!(".{}", ext.to_string_lossy().to_ascii_lowercase()))
            .unwrap_or_default();

        if ext == ".sys" {
            return true;
        }
        if !skip_optional {
            return false;
        }
        if matches!(
            name.as_str(),
            "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "memory.dmp"
        ) {
            return true;
        }
        matches!(
            ext.as_str(),
            ".vhd"
                | ".vhdx"
                | ".avhd"
                | ".avhdx"
                | ".vmdk"
                | ".vdi"
                | ".qcow"
                | ".qcow2"
                | ".ova"
                | ".ovf"
        )
    }

    fn is_ntfs_metadata_or_protected_path(path: &Path, drive_root: &Path) -> bool {
        let components = relative_components(path, drive_root);
        if components.is_empty() {
            return false;
        }
        if components[0].starts_with('$') {
            return true;
        }

        if components.len() == 1
            && matches!(
                components[0].as_str(),
                "PAGEFILE.SYS"
                    | "SWAPFILE.SYS"
                    | "HIBERFIL.SYS"
                    | "DUMPSTACK.LOG"
                    | "DUMPSTACK.LOG.TMP"
            )
        {
            return true;
        }

        const PREFIXES: &[&[&str]] = &[
            &["SYSTEM VOLUME INFORMATION"],
            &["RECOVERY"],
            &["$RECYCLE.BIN"],
            &["WINDOWS", "SYSTEM32", "CONFIG"],
            &["WINDOWS", "SYSTEM32", "TASKS"],
            &["WINDOWS", "SYSTEM32", "SRU"],
            &["WINDOWS", "SYSTEM32", "WDI"],
            &["WINDOWS", "SYSTEM32", "WBEM", "MOF"],
            &["WINDOWS", "SYSWOW64", "CONFIG"],
            &["WINDOWS", "SYSWOW64", "TASKS"],
            &["WINDOWS", "SYSWOW64", "SRU"],
            &["WINDOWS", "SYSWOW64", "NETWORKLIST"],
            &["WINDOWS", "SYSWOW64", "MSDTC"],
            &["WINDOWS", "SYSWOW64", "INETSRV", "CONFIG"],
            &["WINDOWS", "SYSWOW64", "CONFIGURATION"],
            &["WINDOWS", "SYSWOW64", "COM", "DMP"],
            &["WINDOWS", "SYSTEM", "WIM"],
        ];

        PREFIXES.iter().any(|prefix| {
            components.len() >= prefix.len()
                && prefix
                    .iter()
                    .zip(components.iter())
                    .all(|(expected, actual)| expected == actual)
        })
    }

    fn relative_components(path: &Path, drive_root: &Path) -> Vec<String> {
        let Ok(relative) = path.strip_prefix(drive_root) else {
            return Vec::new();
        };
        relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(value) => Some(value.to_string_lossy().to_ascii_uppercase()),
                _ => None,
            })
            .collect()
    }

    fn is_excluded_large_file_path(path: &Path, exclude_prefixes: &[PathBuf]) -> bool {
        let path_norm = normalize_path(path);
        exclude_prefixes.iter().any(|prefix| {
            let prefix_norm = normalize_path(prefix);
            if prefix_norm.is_empty() {
                return false;
            }
            path_norm == prefix_norm
                || path_norm
                    .strip_prefix(&prefix_norm)
                    .map(|rest| rest.starts_with('\\'))
                    .unwrap_or(false)
        })
    }

    fn normalize_path(path: &Path) -> String {
        path.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    }

    fn drive_letter(path: &Path) -> Option<char> {
        let raw = path.to_string_lossy().replace('/', "\\");
        let mut chars = raw.chars();
        let drive = chars.next()?;
        if !drive.is_ascii_alphabetic() || chars.next()? != ':' {
            return None;
        }
        let rest: String = chars.collect();
        if rest.is_empty() || rest.chars().all(|c| c == '\\') {
            Some(drive)
        } else {
            None
        }
    }

    fn json_escape(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for ch in input.chars() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out
    }

    fn invalid_input(message: impl Into<String>) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidInput, message.into())
    }

    fn invalid_data(message: impl Into<String>) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, message.into())
    }

    fn read_u16(data: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([data[offset], data[offset + 1]])
    }

    fn read_u32(data: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ])
    }

    fn read_u64(data: &[u8], offset: usize) -> u64 {
        u64::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
            data[offset + 4],
            data[offset + 5],
            data[offset + 6],
            data[offset + 7],
        ])
    }

    fn read_i64(data: &[u8], offset: usize) -> i64 {
        i64::from_le_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
            data[offset + 4],
            data[offset + 5],
            data[offset + 6],
            data[offset + 7],
        ])
    }

    fn read_uint_var(data: &[u8]) -> u64 {
        let mut value = 0u64;
        for (i, byte) in data.iter().enumerate() {
            value |= (*byte as u64) << (i * 8);
        }
        value
    }

    fn read_int_var(data: &[u8]) -> i64 {
        if data.is_empty() {
            return 0;
        }
        let mut value = 0i64;
        for (i, byte) in data.iter().enumerate() {
            value |= (*byte as i64) << (i * 8);
        }
        if data.last().copied().unwrap_or(0) & 0x80 != 0 && data.len() < 8 {
            value |= -1i64 << (data.len() * 8);
        }
        value
    }

    struct SectorReader<R> {
        inner: R,
        buffer: Vec<u8>,
        chunk_start: u64,
        buffer_len: usize,
        has_chunk: bool,
        cursor: u64,
    }

    impl<R: Read + Seek> SectorReader<R> {
        fn new(inner: R) -> Self {
            Self {
                inner,
                buffer: vec![0u8; READ_CHUNK_SIZE as usize],
                chunk_start: 0,
                buffer_len: 0,
                has_chunk: false,
                cursor: 0,
            }
        }

        fn chunk_for(offset: u64) -> u64 {
            (offset / READ_CHUNK_SIZE) * READ_CHUNK_SIZE
        }

        fn ensure_chunk(&mut self) -> io::Result<()> {
            let target = Self::chunk_for(self.cursor);
            if self.has_chunk && target == self.chunk_start {
                return Ok(());
            }
            self.inner.seek(SeekFrom::Start(target))?;
            self.buffer_len = 0;
            while self.buffer_len < self.buffer.len() {
                match self.inner.read(&mut self.buffer[self.buffer_len..])? {
                    0 => break,
                    n => self.buffer_len += n,
                }
            }
            self.chunk_start = target;
            self.has_chunk = true;
            Ok(())
        }
    }

    impl<R: Read + Seek> Read for SectorReader<R> {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if out.is_empty() {
                return Ok(0);
            }
            self.ensure_chunk()?;
            let offset_in_chunk = (self.cursor - self.chunk_start) as usize;
            if offset_in_chunk >= self.buffer_len {
                return Ok(0);
            }
            let available = self.buffer_len - offset_in_chunk;
            let n = available.min(out.len());
            out[..n].copy_from_slice(&self.buffer[offset_in_chunk..offset_in_chunk + n]);
            self.cursor += n as u64;
            Ok(n)
        }
    }

    impl<R: Read + Seek> Seek for SectorReader<R> {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            let new_cursor = match pos {
                SeekFrom::Start(p) => p,
                SeekFrom::Current(d) => {
                    if d < 0 {
                        self.cursor.saturating_sub((-d) as u64)
                    } else {
                        self.cursor.saturating_add(d as u64)
                    }
                }
                SeekFrom::End(d) => {
                    let end = self.inner.seek(SeekFrom::End(0))?;
                    if d < 0 {
                        end.saturating_sub((-d) as u64)
                    } else {
                        end.saturating_add(d as u64)
                    }
                }
            };
            self.cursor = new_cursor;
            Ok(new_cursor)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn runlist_parses_relative_and_sparse_runs() {
            let data = [
                0x11, 0x03, 0x05, // 3 clusters at LCN 5
                0x01, 0x02, // 2 sparse clusters
                0x11, 0x01, 0xFE, // 1 cluster, delta -2 => LCN 3
                0x00,
            ];
            let runs = parse_runlist(&data).expect("valid runlist");
            assert_eq!(runs.len(), 3);
            assert_eq!((runs[0].lcn, runs[0].clusters), (5, 3));
            assert_eq!((runs[1].lcn, runs[1].clusters), (-1, 2));
            assert_eq!((runs[2].lcn, runs[2].clusters), (3, 1));
        }

        #[test]
        fn runlist_rejects_truncated_or_oversized_fields() {
            assert!(parse_runlist(&[0x11, 0x03]).is_err());
            assert!(parse_runlist(&[0x91, 0x01, 0x00]).is_err());
            assert!(parse_runlist(&[0x11, 0x00, 0x01, 0x00]).is_err());
        }

        #[test]
        fn fixup_replaces_valid_sector_tails() {
            let mut record = vec![0u8; 1024];
            record[4..6].copy_from_slice(&(0x30u16).to_le_bytes());
            record[6..8].copy_from_slice(&(3u16).to_le_bytes());
            record[0x30..0x32].copy_from_slice(&[0xAA, 0xBB]);
            record[0x32..0x34].copy_from_slice(&[0x11, 0x22]);
            record[0x34..0x36].copy_from_slice(&[0x33, 0x44]);
            record[510..512].copy_from_slice(&[0xAA, 0xBB]);
            record[1022..1024].copy_from_slice(&[0xAA, 0xBB]);

            apply_fixup(&mut record, 512).expect("valid fixup");
            assert_eq!(&record[510..512], &[0x11, 0x22]);
            assert_eq!(&record[1022..1024], &[0x33, 0x44]);
        }

        #[test]
        fn fixup_rejects_sequence_mismatch() {
            let mut record = vec![0u8; 1024];
            record[4..6].copy_from_slice(&(0x30u16).to_le_bytes());
            record[6..8].copy_from_slice(&(3u16).to_le_bytes());
            record[0x30..0x32].copy_from_slice(&[0xAA, 0xBB]);
            record[510..512].copy_from_slice(&[0xAA, 0xBC]);
            record[1022..1024].copy_from_slice(&[0xAA, 0xBB]);

            assert!(apply_fixup(&mut record, 512).is_err());
        }

        #[test]
        fn signed_variable_integer_handles_eight_bytes() {
            assert_eq!(read_int_var(&[0xFF; 8]), -1);
            assert_eq!(read_int_var(&[0xFE]), -2);
        }

        #[test]
        fn file_name_value_decodes_parent_and_unicode_name() {
            let name: Vec<u16> = "测试".encode_utf16().collect();
            let mut value = vec![0u8; 66 + name.len() * 2];
            value[0..8].copy_from_slice(&(42u64).to_le_bytes());
            value[56..60].copy_from_slice(&(FILE_ATTRIBUTE_REPARSE_POINT).to_le_bytes());
            value[64] = name.len() as u8;
            value[65] = 1;
            for (idx, ch) in name.iter().enumerate() {
                let offset = 66 + idx * 2;
                value[offset..offset + 2].copy_from_slice(&ch.to_le_bytes());
            }

            let (score, parent, decoded, attrs) =
                parse_file_name_value(&value).expect("valid file name");
            assert_eq!(score, 3);
            assert_eq!(parent, 42);
            assert_eq!(decoded, "测试");
            assert_eq!(attrs, FILE_ATTRIBUTE_REPARSE_POINT);
        }

        #[test]
        fn build_path_rejects_parent_cycles() {
            let mut records = vec![FastRecord::default(); 7];
            records[ROOT_RECORD] = FastRecord {
                active: true,
                parent: ROOT_RECORD as u64,
                is_dir: true,
                ..FastRecord::default()
            };
            records[6] = FastRecord {
                active: true,
                parent: 6,
                name: "loop".to_string(),
                ..FastRecord::default()
            };
            assert!(build_path(&records, 6, Path::new("C:\\")).is_none());
        }
    }
}
