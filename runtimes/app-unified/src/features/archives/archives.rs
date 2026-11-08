use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::ZipArchive;
use zip::ZipWriter;

const MAX_ENTRIES: usize = 100_000;
const MAX_EXPANDED_BYTES: u64 = 100 * 1024 * 1024 * 1024;

#[derive(Clone)]
pub struct ArchivePreview {
    pub source: PathBuf,
    pub output_dir: PathBuf,
    pub entries: Vec<String>,
    pub declared_bytes: u64,
}

#[derive(Clone)]
pub struct CompressionPreview {
    pub source: PathBuf,
    pub output: PathBuf,
    pub file_count: usize,
    pub total_bytes: u64,
    entries: Vec<CompressionEntry>,
}

#[derive(Clone, Eq, PartialEq)]
enum CompressionEntry {
    Directory(String),
    File {
        path: PathBuf,
        name: String,
        size: u64,
    },
}

pub fn preview_compression(path: &str) -> Result<CompressionPreview, String> {
    let source = Path::new(path)
        .canonicalize()
        .map_err(|error| format!("Could not read compression input: {error}"))?;
    if !source.is_file() && !source.is_dir() {
        return Err("Choose an existing file or directory to compress.".to_owned());
    }
    let parent = source
        .parent()
        .ok_or("Compression input has no parent directory.")?;
    let name = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or("Compression input name is not valid UTF-8.")?;
    let mut entries = Vec::new();
    let mut file_count = 0_usize;
    let mut total_bytes = 0_u64;
    let mut stack = vec![source.clone()];
    while let Some(current) = stack.pop() {
        if entries.len() >= MAX_ENTRIES {
            return Err("Compression input has too many entries.".to_owned());
        }
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("Could not inspect {}: {error}", current.display()))?;
        let archive_name = compression_entry_name(parent, &current)?;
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
    let output = (0..1000)
        .map(|index| {
            if index == 0 {
                parent.join(format!("{name}.zip"))
            } else {
                parent.join(format!("{name} ({index}).zip"))
            }
        })
        .find(|candidate| !candidate.exists())
        .ok_or("Could not find an unused ZIP output name.")?;
    Ok(CompressionPreview {
        source,
        output,
        file_count,
        total_bytes,
        entries,
    })
}

pub fn compress(prepared: &CompressionPreview) -> Result<String, String> {
    let current = preview_compression(&prepared.source.to_string_lossy())?;
    if current.entries != prepared.entries
        || current.total_bytes != prepared.total_bytes
        || current.output != prepared.output
    {
        return Err(
            "Compression input or destination changed since preview; preview it again.".to_owned(),
        );
    }
    let output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&prepared.output)
        .map_err(|error| format!("Could not create ZIP output: {error}"))?;
    if let Err(error) = write_zip(output, &prepared.entries) {
        let cleanup = fs::remove_file(&prepared.output);
        return Err(match cleanup {
            Ok(()) => error,
            Err(cleanup_error) => format!(
                "{error} Could not remove incomplete ZIP at {}: {cleanup_error}",
                prepared.output.display()
            ),
        });
    }
    Ok(format!(
        "Compressed {} files to {}",
        prepared.file_count,
        prepared.output.display()
    ))
}

fn write_zip(output: File, entries: &[CompressionEntry]) -> Result<(), String> {
    let mut archive = ZipWriter::new(output);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for entry in entries {
        match entry {
            CompressionEntry::Directory(name) => archive
                .add_directory(name, options)
                .map_err(|error| format!("Could not add directory {name}: {error}"))?,
            CompressionEntry::File { path, name, size } => {
                archive
                    .start_file(name, options)
                    .map_err(|error| format!("Could not add file {name}: {error}"))?;
                let mut source = File::open(path)
                    .map_err(|error| format!("Could not open {}: {error}", path.display()))?;
                let copied = io::copy(&mut source, &mut archive)
                    .map_err(|error| format!("Could not compress {}: {error}", path.display()))?;
                if copied != *size {
                    return Err(format!(
                        "Input changed during compression: {}",
                        path.display()
                    ));
                }
            }
        }
    }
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

pub fn preview(path: &str) -> Result<ArchivePreview, String> {
    let source = Path::new(path)
        .canonicalize()
        .map_err(|error| format!("Could not open archive: {error}"))?;
    if !source.is_file() {
        return Err("Choose an existing ZIP or JAR file.".to_owned());
    }
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !extension.eq_ignore_ascii_case("zip") && !extension.eq_ignore_ascii_case("jar") {
        return Err("Only ZIP and JAR archives are supported by this Rust extractor.".to_owned());
    }
    let file = File::open(&source).map_err(|error| format!("Could not read archive: {error}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|error| format!("Invalid ZIP archive: {error}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err("Archive has too many entries.".to_owned());
    }
    let mut entries = Vec::with_capacity(archive.len());
    let mut names = BTreeSet::new();
    let mut declared_bytes = 0_u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| format!("Could not read ZIP entry: {error}"))?;
        let relative = safe_entry_path(&entry)?;
        let key = relative.to_string_lossy().to_lowercase();
        if !names.insert(key) {
            return Err(format!(
                "Archive contains a duplicate path: {}",
                relative.display()
            ));
        }
        if !entry.is_dir() {
            declared_bytes = declared_bytes
                .checked_add(entry.size())
                .filter(|total| *total <= MAX_EXPANDED_BYTES)
                .ok_or("Archive expands beyond the 100 GiB limit.")?;
        }
        entries.push(relative.display().to_string());
    }
    let parent = source.parent().ok_or("Archive has no parent directory.")?;
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("Archive");
    let output_dir = (0..1000)
        .map(|index| {
            if index == 0 {
                parent.join(stem)
            } else {
                parent.join(format!("{stem} ({index})"))
            }
        })
        .find(|candidate| !candidate.exists())
        .ok_or("Could not find an unused extraction folder name.")?;
    Ok(ArchivePreview {
        source,
        output_dir,
        entries,
        declared_bytes,
    })
}

pub fn extract(prepared: &ArchivePreview) -> Result<String, String> {
    let current = preview(&prepared.source.to_string_lossy())?;
    if current.entries != prepared.entries
        || current.declared_bytes != prepared.declared_bytes
        || current.output_dir != prepared.output_dir
    {
        return Err("Archive or destination changed since preview; preview it again.".to_owned());
    }
    fs::create_dir(&prepared.output_dir)
        .map_err(|error| format!("Could not create extraction folder: {error}"))?;
    extract_into(prepared).map_err(|error| {
        format!(
            "{error} Partial output may remain in {}",
            prepared.output_dir.display()
        )
    })?;
    Ok(format!(
        "Extracted {} entries to {}",
        prepared.entries.len(),
        prepared.output_dir.display()
    ))
}

fn extract_into(prepared: &ArchivePreview) -> Result<(), String> {
    let file = File::open(&prepared.source)
        .map_err(|error| format!("Could not reopen archive: {error}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|error| format!("Could not reopen ZIP: {error}"))?;
    let mut written = 0_u64;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| format!("Could not read ZIP entry {index}: {error}"))?;
        let relative = safe_entry_path(&entry)?;
        let output = prepared.output_dir.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&output)
                .map_err(|error| format!("Could not create {}: {error}", output.display()))?;
        } else {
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
            let copied = io::copy(&mut entry.take(available + 1), &mut destination)
                .map_err(|error| format!("Could not extract {}: {error}", output.display()))?;
            written = written
                .checked_add(copied)
                .ok_or("Archive expansion counter overflowed.")?;
            if written > MAX_EXPANDED_BYTES {
                return Err("Archive exceeded 100 GiB.".to_owned());
            }
        }
    }
    Ok(())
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
            Component::Normal(value) if !value.to_string_lossy().ends_with([' ', '.']) => {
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
    use super::{compress, extract, preview, preview_compression};
    use std::fs;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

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
        let prepared = preview_compression(&input.to_string_lossy()).unwrap();
        assert_eq!(prepared.file_count, 1);
        compress(&prepared).unwrap();
        let extracted = preview(&prepared.output.to_string_lossy()).unwrap();
        assert!(extracted.entries.contains(&"input/empty".to_owned()));
        extract(&extracted).unwrap();
        assert_eq!(
            fs::read(extracted.output_dir.join("input/hello.txt")).unwrap(),
            b"compressed"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
