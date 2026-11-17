use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;
use tempfile::Builder;
use url::Url;

const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/Kiowx/c_cleaner_plus/refs/heads/main/i18n/manifest.json";
const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_PACK_BYTES: usize = 512 * 1024;
const MAX_TRANSLATIONS: usize = 20_000;
const MAX_KEY_BYTES: usize = 2 * 1024;
const MAX_VALUE_BYTES: usize = 8 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);

const BUNDLED_MANIFEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/cCleanerPlus/upstream/i18n/manifest.json"
));
const BUNDLED_PACK: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../scripts/cCleanerPlus/upstream/i18n/en_us.json"
));

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TranslationPack {
    pub(crate) version: u64,
    pub(crate) translations: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum TranslationPackSource {
    Bundled,
    Cache,
    Upstream,
}

pub(crate) enum TranslationPackEvent {
    Loaded(TranslationPack, TranslationPackSource),
    RefreshUnavailable,
}

#[derive(Deserialize)]
struct Manifest {
    version: u64,
    languages: HashMap<String, ManifestLanguage>,
}

#[derive(Deserialize)]
struct ManifestLanguage {
    url: String,
    version: u64,
}

#[derive(Deserialize)]
struct PackFile {
    code: String,
    version: u64,
    translations: HashMap<String, String>,
}

pub(crate) fn load_in_background(
    cache_directory: Option<PathBuf>,
) -> Receiver<TranslationPackEvent> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let bundled = parse_pack(BUNDLED_PACK.as_bytes());
        let cached = cache_directory
            .as_deref()
            .and_then(|directory| read_cache(directory, "en_us.json", MAX_PACK_BYTES))
            .and_then(|bytes| parse_pack(&bytes));
        let (mut active, active_source) = match (cached, bundled) {
            (Some(cached), Some(bundled)) if cached.version > bundled.version => {
                (Some(cached), TranslationPackSource::Cache)
            }
            (Some(_), Some(bundled)) => (Some(bundled), TranslationPackSource::Bundled),
            (Some(cached), None) => (Some(cached), TranslationPackSource::Cache),
            (None, Some(bundled)) => (Some(bundled), TranslationPackSource::Bundled),
            (None, None) => (None, TranslationPackSource::Bundled),
        };
        if let Some(pack) = active.as_ref() {
            let _ = sender.send(TranslationPackEvent::Loaded(pack.clone(), active_source));
        }

        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            let _ = sender.send(TranslationPackEvent::RefreshUnavailable);
            return;
        };
        let refreshed = runtime.block_on(refresh_pack(
            cache_directory.as_deref(),
            active.as_ref().map_or(0, |pack| pack.version),
        ));
        if let Some(pack) = refreshed {
            if active.as_ref() != Some(&pack) {
                let _ = sender.send(TranslationPackEvent::Loaded(
                    pack.clone(),
                    TranslationPackSource::Upstream,
                ));
            }
            active = Some(pack);
        } else {
            let _ = sender.send(TranslationPackEvent::RefreshUnavailable);
        }
        drop(active);
    });
    receiver
}

async fn refresh_pack(
    cache_directory: Option<&Path>,
    minimum_version: u64,
) -> Option<TranslationPack> {
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;

    let manifest_bytes = match fetch_limited(&client, MANIFEST_URL, MAX_MANIFEST_BYTES).await {
        Some(bytes) if parse_manifest(&bytes).is_some() => {
            if let Some(directory) = cache_directory {
                let _ = write_cache(directory, "manifest.json", &bytes);
            }
            bytes
        }
        _ => cache_directory
            .and_then(|directory| read_cache(directory, "manifest.json", MAX_MANIFEST_BYTES))
            .filter(|bytes| parse_manifest(bytes).is_some())
            .unwrap_or_else(|| BUNDLED_MANIFEST.as_bytes().to_vec()),
    };
    let manifest = parse_manifest(&manifest_bytes)?;
    let language = manifest.languages.get("en_us")?;
    if language.version == 0 || language.version > 1_000_000 || language.version > manifest.version
    {
        return None;
    }
    let pack_url = validated_pack_url(&language.url)?;
    let bytes = fetch_limited(&client, pack_url.as_str(), MAX_PACK_BYTES).await?;
    let pack = parse_pack(&bytes)?;
    if pack.version != language.version || pack.version < minimum_version {
        return None;
    }
    if let Some(directory) = cache_directory {
        let _ = write_cache(directory, "en_us.json", &bytes);
    }
    Some(pack)
}

async fn fetch_limited(client: &reqwest::Client, address: &str, limit: usize) -> Option<Vec<u8>> {
    let url = Url::parse(address).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("raw.githubusercontent.com")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > limit as u64)
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(limit.min(64 * 1024));
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

fn parse_manifest(bytes: &[u8]) -> Option<Manifest> {
    let manifest: Manifest = serde_json::from_slice(bytes).ok()?;
    (manifest.version > 0 && manifest.version <= 1_000_000).then_some(manifest)
}

fn parse_pack(bytes: &[u8]) -> Option<TranslationPack> {
    if bytes.len() > MAX_PACK_BYTES {
        return None;
    }
    let file: PackFile = serde_json::from_slice(bytes).ok()?;
    if file.code != "en_us" || file.version == 0 || file.version > 1_000_000 {
        return None;
    }
    if file.translations.is_empty() || file.translations.len() > MAX_TRANSLATIONS {
        return None;
    }
    let translations = file
        .translations
        .into_iter()
        .filter(|(key, value)| {
            !key.trim().is_empty()
                && key.len() <= MAX_KEY_BYTES
                && !value.trim().is_empty()
                && value.len() <= MAX_VALUE_BYTES
                && !key.chars().any(char::is_control)
                && !value.chars().any(|character| {
                    character.is_control() && character != '\n' && character != '\t'
                })
        })
        .collect::<HashMap<_, _>>();
    (!translations.is_empty()).then_some(TranslationPack {
        version: file.version,
        translations,
    })
}

fn validated_pack_url(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    if url.scheme() == "https"
        && url.host_str() == Some("raw.githubusercontent.com")
        && url.path() == "/Kiowx/c_cleaner_plus/refs/heads/main/i18n/en_us.json"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
    {
        Some(url)
    } else {
        None
    }
}

fn read_cache(directory: &Path, name: &str, limit: usize) -> Option<Vec<u8>> {
    ensure_cache_directory(directory).ok()?;
    let path = directory.join(name);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > limit as u64 {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::with_capacity(limit.min(64 * 1024));
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

fn write_cache(directory: &Path, name: &str, contents: &[u8]) -> std::io::Result<()> {
    ensure_cache_directory(directory)?;
    let destination = directory.join(name);
    if let Ok(metadata) = fs::symlink_metadata(&destination) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "language-pack cache file is not a regular file",
            ));
        }
    }
    let mut temporary = Builder::new().prefix(".i18n-").tempfile_in(directory)?;
    temporary.write_all(contents)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

fn ensure_cache_directory(directory: &Path) -> std::io::Result<()> {
    fs::create_dir_all(directory)?;
    let metadata = fs::symlink_metadata(directory)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "language-pack cache directory is not a regular directory",
        ));
    }
    Ok(())
}
