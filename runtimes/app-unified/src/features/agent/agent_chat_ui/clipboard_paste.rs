use eframe::egui;
use image_capture::ImageEncoder;
use std::sync::mpsc::{self, Receiver};

#[derive(Default)]
pub(super) struct ClipboardPasteResult {
    pub(super) attachment: Option<super::ChatAttachment>,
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
        attachment: None,
        text: None,
        image_rejected: false,
    };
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
            result.attachment = Some(super::ChatAttachment {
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
        result.text = arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .ok()
            .filter(|text| !text.is_empty());
    }
    result
}
