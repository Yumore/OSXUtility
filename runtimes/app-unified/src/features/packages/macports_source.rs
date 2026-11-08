use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use url::Url;

const MAX_CONFIG_BYTES: u64 = 1_048_576;
const CONFIG_PATH: &str = "/opt/local/etc/macports/sources.conf";

#[derive(Clone)]
pub struct SourceState {
    pub current: String,
    path: PathBuf,
    content: String,
    hash: String,
}

#[derive(Clone)]
pub struct SourcePreview {
    pub previous: String,
    pub proposed: String,
    path: PathBuf,
    old_hash: String,
    updated_content: String,
}

pub fn load() -> Result<SourceState, String> {
    load_from(Path::new(CONFIG_PATH))
}

fn load_from(path: &Path) -> Result<SourceState, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect MacPorts sources.conf: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_CONFIG_BYTES
    {
        return Err("MacPorts sources.conf must be a regular file smaller than 1 MiB.".to_owned());
    }
    let bytes =
        fs::read(path).map_err(|error| format!("Could not read MacPorts sources.conf: {error}"))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("MacPorts sources.conf exceeds 1 MiB.".to_owned());
    }
    let content = String::from_utf8(bytes)
        .map_err(|_| "MacPorts sources.conf is not valid UTF-8.".to_owned())?;
    let current = default_source(&content)?;
    let hash = format!("{:x}", Sha256::digest(content.as_bytes()));
    Ok(SourceState {
        current,
        path: path.to_owned(),
        content,
        hash,
    })
}

fn default_source(content: &str) -> Result<String, String> {
    let mut found = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let fields = trimmed.split_whitespace().collect::<Vec<_>>();
        if fields.last() == Some(&"[default]") {
            if fields.len() != 2 || found.is_some() {
                return Err("MacPorts sources.conf has an ambiguous default source.".to_owned());
            }
            found = Some(fields[0].to_owned());
        }
    }
    found.ok_or_else(|| "MacPorts sources.conf has no default source.".to_owned())
}

pub fn preview_change(state: &SourceState, input: &str) -> Result<SourcePreview, String> {
    let proposed = validate_source(input)?;
    if proposed == state.current {
        return Err("The proposed MacPorts source is already active.".to_owned());
    }
    let mut updated_content = String::with_capacity(state.content.len() + proposed.len());
    let mut replaced = false;
    for segment in state.content.split_inclusive('\n') {
        let (line, ending) = if let Some(line) = segment.strip_suffix("\r\n") {
            (line, "\r\n")
        } else if let Some(line) = segment.strip_suffix('\n') {
            (line, "\n")
        } else {
            (segment, "")
        };
        let fields = line.trim().split_whitespace().collect::<Vec<_>>();
        if fields.last() == Some(&"[default]") && !line.trim().starts_with('#') {
            if fields.len() != 2 || replaced {
                return Err("MacPorts default source changed; reload it before editing.".to_owned());
            }
            updated_content.push_str(&proposed);
            updated_content.push_str(" [default]");
            updated_content.push_str(ending);
            replaced = true;
        } else {
            updated_content.push_str(segment);
        }
    }
    if !replaced {
        return Err("MacPorts sources.conf has no default source.".to_owned());
    }
    if updated_content.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Updated MacPorts sources.conf would exceed 1 MiB.".to_owned());
    }
    Ok(SourcePreview {
        previous: state.current.clone(),
        proposed,
        path: state.path.clone(),
        old_hash: state.hash.clone(),
        updated_content,
    })
}

fn validate_source(input: &str) -> Result<String, String> {
    if input.is_empty()
        || input.len() > 2048
        || input.trim() != input
        || input
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err("Enter one MacPorts source URL without spaces.".to_owned());
    }
    let url = Url::parse(input).map_err(|_| "Invalid MacPorts source URL.".to_owned())?;
    if !matches!(url.scheme(), "rsync" | "https" | "http" | "file")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("MacPorts source must be an rsync, HTTP, HTTPS, or file URL without credentials or query.".to_owned());
    }
    if url.scheme() == "file" {
        if url.host_str().is_some_and(|host| !host.is_empty())
            || url
                .to_file_path()
                .ok()
                .is_none_or(|path| !path.is_absolute())
        {
            return Err("Local MacPorts source must use an absolute file URL.".to_owned());
        }
    } else if url.host_str().is_none() || url.path().is_empty() || url.path() == "/" {
        return Err("Remote MacPorts source must include a host and path.".to_owned());
    }
    Ok(input.to_owned())
}

pub fn apply(preview: &SourcePreview) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        apply_macos(preview)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = preview;
        Err("MacPorts source changes require macOS.".to_owned())
    }
}

#[cfg(any(target_os = "macos", test))]
fn build_write_command(
    preview: &SourcePreview,
    staging: &Path,
    backup: &Path,
    temporary: &Path,
    port: &Path,
) -> String {
    use crate::macports::shell_quote;
    format!(
        "set -e; config={}; backup={}; temporary={}; stage={}; expected={}; \
         [ ! -L \"$config\" ]; \
         actual=$(/usr/bin/shasum -a 256 \"$config\" | /usr/bin/cut -d ' ' -f 1); \
         [ \"$actual\" = \"$expected\" ] || {{ printf SOURCE_CHANGED; exit 41; }}; \
         [ ! -e \"$backup\" ] && [ ! -L \"$backup\" ] && [ ! -e \"$temporary\" ] && [ ! -L \"$temporary\" ]; \
         trap '/bin/rm -f \"$temporary\"' EXIT; \
         /bin/cp -p \"$config\" \"$backup\"; \
         /bin/cp -p \"$config\" \"$temporary\"; \
         /bin/cat \"$stage\" > \"$temporary\"; \
         /bin/mv \"$temporary\" \"$config\"; \
         if {} selfupdate > /dev/null; then printf SOURCE_APPLIED; else printf SOURCE_APPLIED_SYNC_FAILED; fi",
        shell_quote(&preview.path.to_string_lossy()),
        shell_quote(&backup.to_string_lossy()),
        shell_quote(&temporary.to_string_lossy()),
        shell_quote(&staging.to_string_lossy()),
        shell_quote(&preview.old_hash),
        shell_quote(&port.to_string_lossy()),
    )
}

#[cfg(target_os = "macos")]
fn apply_macos(preview: &SourcePreview) -> Result<String, String> {
    use crate::macports::applescript_escape;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    let current = load_from(&preview.path)?;
    if current.hash != preview.old_hash || current.current != preview.previous {
        return Err("MacPorts source changed since preview; reload before applying.".to_owned());
    }
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("Could not read system time: {error}"))?
            .as_nanos()
    );
    let staging = std::env::temp_dir().join(format!("osxutility-macports-source-{nonce}.conf"));
    let backup = preview
        .path
        .with_file_name(format!("sources.conf.osxutility-{nonce}.bak"));
    let temporary = preview
        .path
        .with_file_name(format!(".sources.conf.osxutility-{nonce}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staging)
        .map_err(|error| format!("Could not stage MacPorts source: {error}"))?;
    let result = (|| -> Result<String, String> {
        file.write_all(preview.updated_content.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|error| format!("Could not stage MacPorts source: {error}"))?;
        drop(file);
        let port = crate::platform::macports_executable()
            .ok_or_else(|| "MacPorts is unavailable on this system.".to_owned())?;
        let command = build_write_command(preview, &staging, &backup, &temporary, &port);
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            applescript_escape(&command)
        );
        let output = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
            .map_err(|error| format!("Could not request administrator access: {error}"))?;
        let response = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr);
            return Err(if detail.contains("SOURCE_CHANGED") {
                "MacPorts source changed since preview; reload before applying.".to_owned()
            } else {
                format!("Could not change MacPorts source: {}", detail.trim())
            });
        }
        match response.trim() {
            "SOURCE_APPLIED" => Ok(format!(
                "MacPorts source changed to {} and ports tree synced. Backup: {}",
                preview.proposed,
                backup.display()
            )),
            "SOURCE_APPLIED_SYNC_FAILED" => Err(format!(
                "MacPorts source changed to {}, but self-update failed. Backup: {}",
                preview.proposed,
                backup.display()
            )),
            _ => Err(format!(
                "MacPorts source command returned an unexpected result. Check {} and backup {}",
                preview.path.display(),
                backup.display()
            )),
        }
    })();
    let cleanup = fs::remove_file(&staging);
    if let Err(error) = cleanup {
        return Err(format!(
            "{} Could not remove staging file {}: {error}",
            result
                .err()
                .unwrap_or_else(|| "MacPorts source command completed.".to_owned()),
            staging.display()
        ));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_other_sources_and_line_endings() {
        let content = "# sources\r\nfile:///tmp/local [nosync]\r\nrsync://old.example/ports.tar [default]\r\n";
        let state = SourceState {
            current: default_source(content).unwrap(),
            path: PathBuf::from("/tmp/sources.conf"),
            content: content.to_owned(),
            hash: "hash".to_owned(),
        };
        let preview = preview_change(&state, "https://mirror.example/ports.tar").unwrap();
        assert_eq!(preview.previous, "rsync://old.example/ports.tar");
        assert_eq!(preview.updated_content, "# sources\r\nfile:///tmp/local [nosync]\r\nhttps://mirror.example/ports.tar [default]\r\n");
        assert!(preview_change(&state, "https://user:pass@mirror.example/ports.tar").is_err());
        assert!(preview_change(&state, "file://remote/path").is_err());
        assert!(default_source(
            "https://a.example/ports [default]\nhttps://b.example/ports [default]"
        )
        .is_err());
    }

    #[test]
    fn privileged_write_checks_hash_and_backs_up_before_replacement() {
        let preview = SourcePreview {
            previous: "rsync://old.example/ports.tar".to_owned(),
            proposed: "https://mirror.example/ports.tar".to_owned(),
            path: PathBuf::from("/opt/local/etc/macports/sources.conf"),
            old_hash: "abc123".to_owned(),
            updated_content: "https://mirror.example/ports.tar [default]\n".to_owned(),
        };
        let command = build_write_command(
            &preview,
            Path::new("/tmp/stage.conf"),
            Path::new("/opt/local/etc/macports/backup.conf"),
            Path::new("/opt/local/etc/macports/temp.conf"),
            Path::new("/opt/local/bin/port"),
        );
        assert!(command.contains("[ ! -L \"$config\" ]"));
        assert!(command.contains("[ \"$actual\" = \"$expected\" ]"));
        assert!(command.contains("[ ! -L \"$backup\" ]"));
        assert!(
            command.find("/bin/cp -p \"$config\" \"$backup\"").unwrap()
                < command.find("/bin/mv \"$temporary\" \"$config\"").unwrap()
        );
        assert!(!command.contains(&preview.proposed));
    }
}
