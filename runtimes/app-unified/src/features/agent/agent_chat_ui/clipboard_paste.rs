use eframe::egui;
use image_capture::ImageEncoder;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

const MAX_CLIPBOARD_FILE_PATHS: usize = 64;
const MAX_CLIPBOARD_TEXT_PATH_BYTES: usize = 32 * 1024;
#[cfg(windows)]
const MAX_CLIPBOARD_PATH_UNITS: usize = 32_768;
#[cfg(target_os = "macos")]
const MAX_CLIPBOARD_PATH_LIST_BYTES: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct ClipboardPasteResult {
    pub(super) attachments: Vec<super::ChatAttachment>,
    pub(super) text: Option<String>,
    pub(super) image_rejected: bool,
}

pub(super) fn start(context: &egui::Context) -> Receiver<ClipboardPasteResult> {
    let (sender, receiver) = mpsc::channel();
    let context = context.clone();
    std::thread::spawn(move || {
        let _ = sender.send(read_clipboard());
        context.request_repaint();
    });
    receiver
}

pub(super) fn text_fallback_allowed() -> bool {
    cfg!(windows) || std::env::var_os("SSH_CONNECTION").is_none()
}

fn read_clipboard() -> ClipboardPasteResult {
    let mut result = ClipboardPasteResult {
        attachments: Vec::new(),
        text: None,
        image_rejected: false,
    };

    match read_clipboard_file_paths() {
        Some(Ok(paths)) => {
            let pasted_paths = paths
                .iter()
                .map(|path| path.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n");
            if let Some(attachments) = image_attachments_from_paths(&paths) {
                result.attachments = attachments;
            }
            result.text = Some(pasted_paths);
            return result;
        }
        Some(Err(())) => {
            result.image_rejected = true;
            return result;
        }
        None => {}
    }

    if let Ok(frame) = crate::screenshots::load_clipboard_image() {
        let mut bytes = Vec::new();
        if image_capture::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                &frame.rgba,
                frame.width,
                frame.height,
                image_capture::ColorType::Rgba8.into(),
            )
            .is_ok()
            && !bytes.is_empty()
            && bytes.len() <= super::MAX_CHAT_IMAGE_BYTES
        {
            result.attachments.push(super::ChatAttachment {
                name: "clipboard.png".to_owned(),
                image: app_agent::ai::types::ImageContent {
                    kind: app_agent::ai::types::ImageContentType,
                    data: app_agent::tools::encode_base64(&bytes).into(),
                    mime_type: "image/png".to_owned(),
                },
                bytes_len: bytes.len(),
            });
            return result;
        }
        result.image_rejected = true;
    }

    if text_fallback_allowed() {
        let text = arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .ok()
            .filter(|text| !text.is_empty());
        if let Some(text) = text {
            if let Some(paths) = pasted_image_paths(&text) {
                if let Some(attachments) = image_attachments_from_paths(&paths) {
                    result.attachments = attachments;
                    result.text = Some(text);
                    return result;
                }
            }
            result.text = Some(text);
        }
    }
    result
}

fn image_attachments_from_paths(paths: &[PathBuf]) -> Option<Vec<super::ChatAttachment>> {
    if paths.is_empty() || paths.len() > super::MAX_CHAT_IMAGES {
        return None;
    }
    paths
        .iter()
        .map(|path| image_attachment_from_path(path))
        .collect::<Option<Vec<_>>>()
}

pub(super) fn image_attachment_from_path(path: &Path) -> Option<super::ChatAttachment> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() == 0 || metadata.len() > super::MAX_CHAT_IMAGE_BYTES as u64 {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(super::MAX_CHAT_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.is_empty() || bytes.len() > super::MAX_CHAT_IMAGE_BYTES {
        return None;
    }
    let mime_type = app_agent::tools::detect_supported_image_mime_type(&bytes)?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some(super::ChatAttachment {
        name,
        image: app_agent::ai::types::ImageContent {
            kind: app_agent::ai::types::ImageContentType,
            data: app_agent::tools::encode_base64(&bytes).into(),
            mime_type: mime_type.to_owned(),
        },
        bytes_len: bytes.len(),
    })
}

fn pasted_image_paths(text: &str) -> Option<Vec<PathBuf>> {
    let candidate = text.trim().trim_matches(['"', '\'']);
    let single = Path::new(candidate);
    if single.is_file() {
        return Some(vec![single.to_path_buf()]);
    }

    let mut paths = Vec::new();
    if text.contains('\n') {
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let line = line.trim().trim_matches(['"', '\'']);
            if paths.len() >= super::MAX_CHAT_IMAGES || line.len() > MAX_CLIPBOARD_TEXT_PATH_BYTES {
                return None;
            }
            paths.push(PathBuf::from(line));
        }
    } else {
        let mut path = String::new();
        let mut quote = None;
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if path.len() > MAX_CLIPBOARD_TEXT_PATH_BYTES {
                return None;
            }
            match ch {
                '\'' | '"' if quote == Some(ch) => quote = None,
                '\'' | '"' if quote.is_none() => quote = Some(ch),
                '\\' if quote != Some('\'')
                    && chars.peek().is_some_and(|ch| {
                        ch.is_whitespace() || matches!(ch, '\'' | '"' | '\\')
                    }) =>
                {
                    path.push(chars.next()?);
                }
                ch if ch.is_whitespace() && quote.is_none() => {
                    if !path.is_empty() {
                        if paths.len() >= super::MAX_CHAT_IMAGES {
                            return None;
                        }
                        paths.push(PathBuf::from(std::mem::take(&mut path)));
                    }
                }
                _ => path.push(ch),
            }
        }
        if quote.is_some() {
            return None;
        }
        if !path.is_empty() {
            if paths.len() >= super::MAX_CHAT_IMAGES {
                return None;
            }
            paths.push(PathBuf::from(path));
        }
    }
    (!paths.is_empty()).then_some(paths)
}

#[cfg(target_os = "macos")]
fn read_clipboard_file_paths() -> Option<Result<Vec<PathBuf>, ()>> {
    const TOO_MANY_FILES: &str = "__OSXUTILITY_TOO_MANY_CLIPBOARD_FILES__";
    const SCRIPT: &str = "try\nset items to the clipboard as alias list\nif (count of items) > 64 then return \"__OSXUTILITY_TOO_MANY_CLIPBOARD_FILES__\"\nset paths to {}\nrepeat with itemPath in items\nset end of paths to POSIX path of itemPath\nend repeat\nset AppleScript's text item delimiters to linefeed\nreturn paths as text\non error\nreturn \"\"\nend try";
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", SCRIPT])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    if output.stdout.len() > MAX_CLIPBOARD_PATH_LIST_BYTES {
        return Some(Err(()));
    }
    let text = String::from_utf8(output.stdout).ok()?;
    if text.trim() == TOO_MANY_FILES {
        return Some(Err(()));
    }
    let paths: Vec<_> = text
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect();
    if paths.is_empty() {
        None
    } else if paths.len() > MAX_CLIPBOARD_FILE_PATHS {
        Some(Err(()))
    } else {
        Some(Ok(paths))
    }
}

#[cfg(windows)]
fn read_clipboard_file_paths() -> Option<Result<Vec<PathBuf>, ()>> {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    const CF_HDROP: u32 = 15;
    if unsafe { OpenClipboard(HWND(0)) } == false {
        return None;
    }
    let result = (|| {
        let handle: HANDLE = unsafe { GetClipboardData(CF_HDROP).ok()? };
        if handle.is_invalid() {
            return Some(Err(()));
        }
        let drop = HDROP(handle.0);
        let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
        if count == 0 {
            return None;
        }
        if count as usize > MAX_CLIPBOARD_FILE_PATHS {
            return Some(Err(()));
        }

        let mut paths = Vec::with_capacity(count as usize);
        for index in 0..count {
            let length = unsafe { DragQueryFileW(drop, index, None) } as usize;
            if length == 0 || length > MAX_CLIPBOARD_PATH_UNITS {
                return Some(Err(()));
            }
            let mut buffer = vec![0u16; length + 1];
            let copied = unsafe { DragQueryFileW(drop, index, Some(&mut buffer)) } as usize;
            if copied == 0 || copied > length {
                return Some(Err(()));
            }
            let path = String::from_utf16(&buffer[..copied]).ok()?;
            paths.push(PathBuf::from(path));
        }
        Some(Ok(paths))
    })();
    unsafe {
        let _ = CloseClipboard();
    }
    result
}

#[cfg(not(any(target_os = "macos", windows)))]
fn read_clipboard_file_paths() -> Option<Result<Vec<PathBuf>, ()>> {
    None
}
