use crate::language::{self, Language};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image_capture::{ImageFormat, ImageReader};
use std::collections::HashMap;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Weak};
use std::thread;

pub(crate) const MAX_IMAGE_PREVIEW_BYTES: usize = 8 * 1024 * 1024;

const MAX_IMAGE_DIMENSION: u32 = 4_096;
const MAX_IMAGE_ALLOCATION: u64 = 64 * 1024 * 1024;
const PREVIEW_MAX_WIDTH: u32 = 512;
const PREVIEW_MAX_HEIGHT: u32 = 384;
const REQUEST_QUEUE_CAPACITY: usize = 2;
const MAX_TRACKED_PREVIEWS: usize = 64;
const MAX_CACHED_TEXTURES: usize = 16;

#[derive(Clone, Copy)]
pub(crate) enum ImagePreviewSource<'a> {
    Base64 {
        data: &'a Arc<str>,
        mime_type: &'a str,
    },
    Raw(&'a Arc<[u8]>),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct PointerKey {
    kind: u8,
    address: usize,
    mime_type: Option<String>,
}

enum SourceIdentity {
    Base64 { data: Weak<str>, mime_type: String },
    Raw(Weak<[u8]>),
}

impl SourceIdentity {
    fn from_source(source: ImagePreviewSource<'_>) -> Self {
        match source {
            ImagePreviewSource::Base64 { data, mime_type } => Self::Base64 {
                data: Arc::downgrade(data),
                mime_type: mime_type.to_owned(),
            },
            ImagePreviewSource::Raw(data) => Self::Raw(Arc::downgrade(data)),
        }
    }

    fn matches(&self, source: ImagePreviewSource<'_>) -> bool {
        match (self, source) {
            (
                Self::Base64 {
                    data: weak,
                    mime_type: current_mime_type,
                },
                ImagePreviewSource::Base64 { data, mime_type },
            ) => {
                current_mime_type == mime_type
                    && weak
                        .upgrade()
                        .is_some_and(|current| Arc::ptr_eq(&current, data))
            }
            (Self::Raw(weak), ImagePreviewSource::Raw(data)) => weak
                .upgrade()
                .is_some_and(|current| Arc::ptr_eq(&current, data)),
            _ => false,
        }
    }

    fn is_alive(&self) -> bool {
        match self {
            Self::Base64 { data, .. } => data.strong_count() > 0,
            Self::Raw(weak) => weak.strong_count() > 0,
        }
    }
}

enum PreviewState {
    Idle,
    Queued,
    Failed,
    Ready(TextureHandle),
}

struct PreviewEntry {
    pointer_key: PointerKey,
    source: SourceIdentity,
    state: PreviewState,
    last_used: u64,
}

enum OwnedPreviewSource {
    Base64 { data: Arc<str>, mime_type: String },
    Raw(Arc<[u8]>),
}

struct DecodeRequest {
    id: u64,
    source: OwnedPreviewSource,
}

struct DecodeResult {
    id: u64,
    image: Result<ColorImage, ()>,
}

pub(crate) struct ImagePreviewCache {
    entries: HashMap<u64, PreviewEntry>,
    by_pointer: HashMap<PointerKey, u64>,
    request_sender: SyncSender<DecodeRequest>,
    request_receiver: Option<Receiver<DecodeRequest>>,
    result_sender: SyncSender<DecodeResult>,
    result_receiver: Receiver<DecodeResult>,
    worker_started: bool,
    next_id: u64,
    tick: u64,
}

impl Default for ImagePreviewCache {
    fn default() -> Self {
        let (request_sender, request_receiver) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
        let (result_sender, result_receiver) = mpsc::sync_channel(REQUEST_QUEUE_CAPACITY);
        Self {
            entries: HashMap::new(),
            by_pointer: HashMap::new(),
            request_sender,
            request_receiver: Some(request_receiver),
            result_sender,
            result_receiver,
            worker_started: false,
            next_id: 0,
            tick: 0,
        }
    }
}

impl ImagePreviewCache {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: ImagePreviewSource<'_>,
        language: Language,
    ) {
        let width = ui.available_width().max(1.0).min(320.0);
        let height = (width * 0.75).min(240.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }

        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(6),
            ui.visuals().faint_bg_color,
        );
        self.poll(ui.ctx());

        if !source_is_supported_and_bounded(source) {
            draw_message(
                ui,
                rect,
                language::text(language, "agent_chat_image_preview_unavailable"),
                false,
            );
            return;
        }

        let id = self.entry_id(source);
        self.tick = self.tick.wrapping_add(1);
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.last_used = self.tick;
        }

        let ready = matches!(
            self.entries.get(&id).map(|entry| &entry.state),
            Some(PreviewState::Ready(_))
        );
        let failed = matches!(
            self.entries.get(&id).map(|entry| &entry.state),
            Some(PreviewState::Failed)
        );

        if ready {
            if let Some(PreviewEntry {
                state: PreviewState::Ready(texture),
                ..
            }) = self.entries.get(&id)
            {
                draw_texture(ui, rect, texture);
            }
            return;
        }
        if failed {
            draw_message(
                ui,
                rect,
                language::text(language, "agent_chat_image_preview_unavailable"),
                false,
            );
            return;
        }

        self.request(id, source, ui.ctx());
        draw_message(
            ui,
            rect,
            language::text(language, "agent_chat_image_preview_loading"),
            true,
        );
    }

    fn entry_id(&mut self, source: ImagePreviewSource<'_>) -> u64 {
        let pointer_key = source.pointer_key();
        if let Some(id) = self.by_pointer.get(&pointer_key).copied() {
            let matches = self
                .entries
                .get(&id)
                .is_some_and(|entry| entry.source.matches(source));
            if matches {
                return id;
            }
            self.remove_entry(id);
        }

        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = self.next_id;
        self.tick = self.tick.wrapping_add(1);
        self.entries.insert(
            id,
            PreviewEntry {
                pointer_key: pointer_key.clone(),
                source: SourceIdentity::from_source(source),
                state: PreviewState::Idle,
                last_used: self.tick,
            },
        );
        self.by_pointer.insert(pointer_key, id);
        self.trim_entries();
        id
    }

    fn request(&mut self, id: u64, source: ImagePreviewSource<'_>, context: &egui::Context) {
        let Some(entry) = self.entries.get(&id) else {
            return;
        };
        if !matches!(&entry.state, PreviewState::Idle) {
            return;
        }
        self.start_worker(context.clone());
        let request = DecodeRequest {
            id,
            source: source.into_owned(),
        };
        match self.request_sender.try_send(request) {
            Ok(()) => {
                if let Some(entry) = self.entries.get_mut(&id) {
                    entry.state = PreviewState::Queued;
                }
            }
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => {
                if let Some(entry) = self.entries.get_mut(&id) {
                    entry.state = PreviewState::Failed;
                }
            }
        }
    }

    fn start_worker(&mut self, context: egui::Context) {
        if self.worker_started {
            return;
        }
        self.worker_started = true;
        let Some(receiver) = self.request_receiver.take() else {
            return;
        };
        let sender = self.result_sender.clone();
        let _ = thread::Builder::new()
            .name("agent-image-preview".to_owned())
            .spawn(move || {
                while let Ok(request) = receiver.recv() {
                    let image = catch_unwind(AssertUnwindSafe(|| decode_preview(request.source)))
                        .unwrap_or(Err(()));
                    if sender
                        .send(DecodeResult {
                            id: request.id,
                            image,
                        })
                        .is_err()
                    {
                        break;
                    }
                    context.request_repaint();
                }
            });
    }

    fn poll(&mut self, context: &egui::Context) {
        loop {
            match self.result_receiver.try_recv() {
                Ok(result) => {
                    if let Some(entry) = self.entries.get_mut(&result.id) {
                        match result.image {
                            Ok(image) => {
                                entry.state = PreviewState::Ready(context.load_texture(
                                    format!("agent-image-preview-{}", result.id),
                                    image,
                                    TextureOptions::LINEAR,
                                ));
                                self.tick = self.tick.wrapping_add(1);
                                entry.last_used = self.tick;
                            }
                            Err(()) => entry.state = PreviewState::Failed,
                        }
                    }
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            }
        }
        self.remove_expired_sources();
        self.trim_textures();
    }

    fn remove_expired_sources(&mut self) {
        let expired = self
            .entries
            .iter()
            .filter_map(|(id, entry)| (!entry.source.is_alive()).then_some(*id))
            .collect::<Vec<_>>();
        for id in expired {
            self.remove_entry(id);
        }
    }

    fn trim_entries(&mut self) {
        while self.entries.len() > MAX_TRACKED_PREVIEWS {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(id, _)| *id)
            else {
                return;
            };
            self.remove_entry(oldest);
        }
    }

    fn trim_textures(&mut self) {
        loop {
            let texture_count = self
                .entries
                .values()
                .filter(|entry| matches!(&entry.state, PreviewState::Ready(_)))
                .count();
            if texture_count <= MAX_CACHED_TEXTURES {
                return;
            }
            let Some(oldest) = self
                .entries
                .iter()
                .filter(|(_, entry)| matches!(&entry.state, PreviewState::Ready(_)))
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(id, _)| *id)
            else {
                return;
            };
            if let Some(entry) = self.entries.get_mut(&oldest) {
                entry.state = PreviewState::Idle;
            }
        }
    }

    fn remove_entry(&mut self, id: u64) {
        if let Some(entry) = self.entries.remove(&id) {
            if self.by_pointer.get(&entry.pointer_key) == Some(&id) {
                self.by_pointer.remove(&entry.pointer_key);
            }
        }
    }
}

impl ImagePreviewSource<'_> {
    fn pointer_key(self) -> PointerKey {
        match self {
            Self::Base64 { data, mime_type } => PointerKey {
                kind: 0,
                address: Arc::as_ptr(data) as *const () as usize,
                mime_type: Some((*mime_type).to_owned()),
            },
            Self::Raw(data) => PointerKey {
                kind: 1,
                address: Arc::as_ptr(data) as *const () as usize,
                mime_type: None,
            },
        }
    }

    fn into_owned(self) -> OwnedPreviewSource {
        match self {
            Self::Base64 { data, mime_type } => OwnedPreviewSource::Base64 {
                data: Arc::clone(data),
                mime_type: mime_type.to_owned(),
            },
            Self::Raw(data) => OwnedPreviewSource::Raw(Arc::clone(data)),
        }
    }

    fn is_within_source_limit(self) -> bool {
        match self {
            Self::Base64 { data, .. } => data.len() <= MAX_IMAGE_PREVIEW_BYTES,
            Self::Raw(data) => !data.is_empty() && data.len() <= MAX_IMAGE_PREVIEW_BYTES,
        }
    }
}

fn source_is_supported_and_bounded(source: ImagePreviewSource<'_>) -> bool {
    if !source.is_within_source_limit() {
        return false;
    }
    match source {
        ImagePreviewSource::Base64 { mime_type, .. } => format_for_mime(mime_type).is_some(),
        ImagePreviewSource::Raw(_) => true,
    }
}

fn format_for_mime(mime_type: &str) -> Option<ImageFormat> {
    match mime_type {
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" => Some(ImageFormat::Jpeg),
        "image/gif" => Some(ImageFormat::Gif),
        "image/webp" => Some(ImageFormat::WebP),
        "image/bmp" => Some(ImageFormat::Bmp),
        _ => None,
    }
}

fn decode_preview(source: OwnedPreviewSource) -> Result<ColorImage, ()> {
    let (bytes, expected_format) = match source {
        OwnedPreviewSource::Base64 { data, mime_type } => {
            if data.len() > MAX_IMAGE_PREVIEW_BYTES {
                return Err(());
            }
            let expected_format = format_for_mime(&mime_type).ok_or(())?;
            let bytes = STANDARD.decode(data.as_bytes()).map_err(|_| ())?;
            (bytes, Some(expected_format))
        }
        OwnedPreviewSource::Raw(data) => {
            if data.is_empty() || data.len() > MAX_IMAGE_PREVIEW_BYTES {
                return Err(());
            }
            (data.as_ref().to_vec(), None)
        }
    };
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_PREVIEW_BYTES {
        return Err(());
    }

    let mut reader = ImageReader::new(Cursor::new(bytes.as_slice()))
        .with_guessed_format()
        .map_err(|_| ())?;
    let format = reader.format().ok_or(())?;
    if !matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp
    ) || expected_format.is_some_and(|expected| expected != format)
    {
        return Err(());
    }

    let mut limits = image_capture::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_ALLOCATION);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|_| ())?;
    let thumbnail = decoded
        .thumbnail(PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT)
        .to_rgba8();
    let size = [thumbnail.width() as usize, thumbnail.height() as usize];
    if size[0] == 0 || size[1] == 0 {
        return Err(());
    }
    Ok(ColorImage::from_rgba_unmultiplied(size, thumbnail.as_raw()))
}

fn draw_texture(ui: &mut egui::Ui, rect: egui::Rect, texture: &TextureHandle) {
    let source_size = texture.size_vec2();
    let scale = (rect.width() / source_size.x)
        .min(rect.height() / source_size.y)
        .min(1.0);
    let size = source_size * scale;
    let image_rect = egui::Rect::from_center_size(rect.center(), size);
    ui.put(
        image_rect,
        egui::Image::new((texture.id(), source_size)).fit_to_exact_size(size),
    );
}

fn draw_message(ui: &mut egui::Ui, rect: egui::Rect, message: &str, loading: bool) {
    if loading {
        let center = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0));
        ui.put(center, egui::Spinner::new());
    }
    ui.painter().text(
        if loading {
            egui::pos2(rect.center().x, rect.bottom() - 12.0)
        } else {
            rect.center()
        },
        if loading {
            egui::Align2::CENTER_BOTTOM
        } else {
            egui::Align2::CENTER_CENTER
        },
        message,
        egui::FontId::proportional(12.0),
        ui.visuals().weak_text_color(),
    );
}
