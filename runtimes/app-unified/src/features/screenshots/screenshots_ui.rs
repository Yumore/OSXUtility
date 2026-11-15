use crate::{
    loading, screenshots,
    screenshots_annotations::{Annotation, Tool},
    screenshots_ocr, UnifiedApp,
};
use eframe::egui;
use std::sync::{mpsc, Arc};

#[cfg(target_os = "macos")]
#[path = "screenshots_macos.rs"]
mod screenshots_macos;

const INKS: [[u8; 4]; 8] = [
    [255, 56, 51, 255],
    [255, 158, 13, 255],
    [255, 219, 26, 255],
    [51, 199, 89, 255],
    [31, 140, 255, 255],
    [168, 82, 237, 255],
    [255, 89, 179, 255],
    [255, 255, 255, 255],
];

impl UnifiedApp {
    pub(super) fn show_screenshots(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        if !self.screenshot_displays_loaded && self.pending_screenshot_displays.is_none() {
            self.refresh_screenshot_displays();
        }
        ui.heading(crate::language::text(language, "screenshots_title"));
        ui.label(crate::language::text(language, "screenshots_description"));
        ui.add_space(10.0);
        let operations_busy = self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some();
        let busy = operations_busy || self.screenshot_drag_start.is_some();
        ui.horizontal(|ui| {
            let selected_name = self
                .screenshot_displays
                .iter()
                .find(|display| Some(display.id) == self.selected_screenshot_display)
                .map(|display| format!("{} · {} × {}", display.name, display.width, display.height))
                .unwrap_or_else(|| {
                    crate::language::text(language, "screenshots_choose_display").to_owned()
                });
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("screenshot_display")
                    .selected_text(selected_name)
                    .show_ui(ui, |ui| {
                        for display in &self.screenshot_displays {
                            ui.selectable_value(
                                &mut self.selected_screenshot_display,
                                Some(display.id),
                                format!(
                                    "{} · {} × {}",
                                    display.name, display.width, display.height
                                ),
                            );
                        }
                    });
            });
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "screenshots_refresh_displays",
                    )),
                )
                .clicked()
            {
                self.refresh_screenshot_displays();
            }
            if ui
                .add_enabled(
                    !busy && self.selected_screenshot_display.is_some(),
                    egui::Button::new(crate::language::text(
                        language,
                        "screenshots_capture_display",
                    )),
                )
                .clicked()
            {
                self.start_screenshot_capture();
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "screenshots_load_clipboard_image",
                    )),
                )
                .clicked()
            {
                self.start_screenshot_clipboard_load();
            }
        });
        if self.pending_screenshot_displays.is_some() {
            loading(
                ui,
                crate::language::text(language, "screenshots_finding_displays"),
            );
        }
        if self.pending_screenshot_capture.is_some() {
            loading(
                ui,
                crate::language::text(language, "screenshots_capturing_display"),
            );
        }
        if self.pending_screenshot_clipboard_load.is_some() {
            loading(
                ui,
                crate::language::text(language, "screenshots_loading_clipboard_image"),
            );
        }
        if let Some(notice) = &self.screenshot_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(
                        app_material::success(),
                        localized_screenshot_message(language, message),
                    );
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        localized_screenshot_message(language, error),
                    );
                }
            }
        }
        if let (Some(frame), Some(texture)) = (
            self.screenshot_frame.clone(),
            self.screenshot_texture.clone(),
        ) {
            ui.add_space(12.0);
            ui.label(
                crate::language::text(language, "screenshots_image_dimensions")
                    .replace("{width}", &frame.width.to_string())
                    .replace("{height}", &frame.height.to_string()),
            );
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("screenshot_tool")
                        .selected_text(localized_screenshot_tool(language, self.screenshot_tool))
                        .show_ui(ui, |ui| {
                            for tool in Tool::ALL {
                                ui.selectable_value(
                                    &mut self.screenshot_tool,
                                    tool,
                                    localized_screenshot_tool(language, tool),
                                );
                            }
                        });
                    if self.screenshot_tool != Tool::Select {
                        for (index, ink) in INKS.iter().enumerate() {
                            let color = egui::Color32::from_rgba_unmultiplied(
                                ink[0], ink[1], ink[2], ink[3],
                            );
                            if ui
                                .add(
                                    egui::Button::new(if self.screenshot_ink_index == index {
                                        "✓"
                                    } else {
                                        " "
                                    })
                                    .fill(color),
                                )
                                .clicked()
                            {
                                self.screenshot_ink_index = index;
                            }
                        }
                        egui::ComboBox::from_id_salt("screenshot_stroke")
                            .selected_text(match self.screenshot_stroke_width {
                                2.0 => crate::language::text(language, "screenshots_stroke_thin"),
                                4.0 => crate::language::text(language, "screenshots_stroke_medium"),
                                _ => crate::language::text(language, "screenshots_stroke_thick"),
                            })
                            .show_ui(ui, |ui| {
                                for (width, label) in [
                                    (
                                        2.0,
                                        crate::language::text(language, "screenshots_stroke_thin"),
                                    ),
                                    (
                                        4.0,
                                        crate::language::text(
                                            language,
                                            "screenshots_stroke_medium",
                                        ),
                                    ),
                                    (
                                        7.0,
                                        crate::language::text(language, "screenshots_stroke_thick"),
                                    ),
                                ] {
                                    ui.selectable_value(
                                        &mut self.screenshot_stroke_width,
                                        width,
                                        label,
                                    );
                                }
                            });
                    }
                });
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy && !self.screenshot_undo.is_empty(),
                        egui::Button::new(crate::language::text(language, "screenshots_undo")),
                    )
                    .clicked()
                {
                    self.screenshot_redo
                        .push(self.screenshot_annotations.clone());
                    self.screenshot_annotations = self.screenshot_undo.pop().unwrap();
                }
                if ui
                    .add_enabled(
                        !busy && !self.screenshot_redo.is_empty(),
                        egui::Button::new(crate::language::text(language, "screenshots_redo")),
                    )
                    .clicked()
                {
                    self.screenshot_undo
                        .push(self.screenshot_annotations.clone());
                    self.screenshot_annotations = self.screenshot_redo.pop().unwrap();
                }
                if ui
                    .add_enabled(
                        !busy && !self.screenshot_annotations.is_empty(),
                        egui::Button::new(crate::language::text(
                            language,
                            "screenshots_clear_marks",
                        )),
                    )
                    .clicked()
                {
                    self.record_screenshot_undo();
                    self.screenshot_annotations.clear();
                }
            });
            ui.horizontal(|ui| {
                ui.label(if self.screenshot_crop.is_some() {
                    crate::language::text(language, "screenshots_selected_region")
                } else {
                    crate::language::text(language, "screenshots_whole_image_selected")
                });
                if self.screenshot_crop.is_some()
                    && ui
                        .button(crate::language::text(
                            language,
                            "screenshots_use_whole_image",
                        ))
                        .clicked()
                {
                    self.screenshot_crop = None;
                }
                ui.small(crate::language::text(
                    language,
                    "screenshots_drag_instructions",
                ));
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "screenshots_copy_image",
                        )),
                    )
                    .clicked()
                {
                    self.start_screenshot_clipboard_copy();
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(language, "screenshots_save_png")),
                    )
                    .clicked()
                {
                    self.choose_screenshot_save_path();
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(language, "screenshots_pin_image")),
                    )
                    .clicked()
                {
                    self.start_screenshot_pin();
                }
            });
            if self.pending_screenshot_clipboard_copy.is_some() {
                loading(
                    ui,
                    crate::language::text(language, "screenshots_copying_image"),
                );
            }
            if self.pending_screenshot_save.is_some() {
                loading(
                    ui,
                    crate::language::text(language, "screenshots_saving_png"),
                );
            }
            if self.pending_screenshot_pin.is_some() {
                loading(
                    ui,
                    crate::language::text(language, "screenshots_preparing_pinned_image"),
                );
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(crate::language::text(language, "screenshots_recognize_ocr")),
                )
                .clicked()
            {
                self.start_screenshot_ocr();
            }
            ui.label(crate::language::text(
                language,
                "screenshots_tesseract_requirement",
            ));
            if self.pending_screenshot_ocr.is_some() {
                loading(
                    ui,
                    crate::language::text(language, "screenshots_recognizing_text"),
                );
            }
            if let Some(text) = self.screenshot_ocr_text.as_mut() {
                ui.horizontal(|ui| {
                    ui.label(crate::language::text(
                        language,
                        "screenshots_recognized_text",
                    ));
                    if ui
                        .button(crate::language::text(language, "screenshots_copy_text"))
                        .clicked()
                    {
                        ui.ctx().copy_text(text.clone());
                        self.screenshot_notice = Some(Ok("Copied recognized text.".to_owned()));
                    }
                });
                ui.add(
                    egui::TextEdit::multiline(text)
                        .desired_rows(5)
                        .interactive(false),
                );
            }
            let scale = (ui.available_width().max(1.0) / frame.preview_width as f32).min(1.0);
            let size = egui::vec2(
                frame.preview_width as f32 * scale,
                frame.preview_height as f32 * scale,
            );
            egui::ScrollArea::vertical().show(ui, |ui| {
                let sense = if operations_busy {
                    egui::Sense::hover()
                } else {
                    egui::Sense::drag()
                };
                let (rect, response) = ui.allocate_exact_size(size, sense);
                let image_painter = ui.painter().with_clip_rect(rect);
                image_painter.image(
                    texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                let pointer = response.interact_pointer_pos().map(|position| {
                    egui::pos2(
                        position.x.clamp(rect.min.x, rect.max.x),
                        position.y.clamp(rect.min.y, rect.max.y),
                    )
                });
                if response.drag_started() {
                    self.screenshot_drag_start = pointer;
                    if self.screenshot_tool == Tool::Select {
                        self.screenshot_crop = None;
                    } else if let Some(start) = pointer {
                        let point = normalized_point(start, rect);
                        self.screenshot_draft = Some(Annotation {
                            tool: self.screenshot_tool,
                            points: vec![point, point],
                            color: INKS[self.screenshot_ink_index],
                            width: (self.screenshot_stroke_width * frame.width as f32
                                / rect.width())
                            .clamp(1.0, 100.0),
                        });
                    }
                }
                if response.dragged() && self.screenshot_tool != Tool::Select {
                    if let (Some(draft), Some(position)) = (&mut self.screenshot_draft, pointer) {
                        let point = normalized_point(position, rect);
                        if draft.tool == Tool::Pen {
                            if draft.points.last().is_some_and(|last| {
                                (last[0] - point[0]).abs() + (last[1] - point[1]).abs() > 0.001
                            }) {
                                draft.points.push(point);
                            }
                        } else if let Some(last) = draft.points.last_mut() {
                            *last = point;
                        }
                    }
                }
                let dragged = self
                    .screenshot_drag_start
                    .zip(pointer)
                    .map(|(start, end)| egui::Rect::from_two_pos(start, end).intersect(rect));
                if response.drag_stopped() {
                    if self.screenshot_tool == Tool::Select {
                        self.screenshot_crop = dragged
                            .filter(|region| region.width() >= 4.0 && region.height() >= 4.0)
                            .map(|region| normalized_crop(region, rect));
                    } else if dragged
                        .is_some_and(|region| region.width().max(region.height()) >= 4.0)
                    {
                        if let Some(draft) = self.screenshot_draft.take() {
                            self.record_screenshot_undo();
                            self.screenshot_annotations.push(draft);
                        }
                    }
                    self.screenshot_draft = None;
                    self.screenshot_drag_start = None;
                } else if self.screenshot_drag_start.is_some()
                    && !ui.input(|input| input.pointer.primary_down())
                {
                    self.screenshot_drag_start = None;
                    self.screenshot_draft = None;
                }
                let selection = (self.screenshot_tool == Tool::Select)
                    .then_some(dragged)
                    .flatten()
                    .or_else(|| {
                        self.screenshot_crop.map(|[x0, y0, x1, y1]| {
                            egui::Rect::from_min_max(
                                egui::pos2(
                                    rect.min.x + x0 * rect.width(),
                                    rect.min.y + y0 * rect.height(),
                                ),
                                egui::pos2(
                                    rect.min.x + x1 * rect.width(),
                                    rect.min.y + y1 * rect.height(),
                                ),
                            )
                        })
                    });
                if let Some(selection) = selection {
                    image_painter.rect_stroke(
                        selection,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(2.0_f32, app_material::success()),
                        egui::StrokeKind::Inside,
                    );
                }
                for annotation in &self.screenshot_annotations {
                    draw_annotation(&image_painter, rect, frame.width, annotation);
                }
                if let Some(annotation) = &self.screenshot_draft {
                    draw_annotation(&image_painter, rect, frame.width, annotation);
                }
            });
        }
    }

    fn refresh_screenshot_displays(&mut self) {
        if self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(screenshots::displays());
        });
        self.pending_screenshot_displays = Some(receiver);
        self.screenshot_displays_loaded = true;
        self.screenshot_notice = None;
    }

    fn start_screenshot_capture(&mut self) {
        let Some(id) = self.selected_screenshot_display else {
            return;
        };
        if self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(screenshots::capture_display(id));
        });
        self.screenshot_frame = None;
        self.screenshot_texture = None;
        self.screenshot_crop = None;
        self.screenshot_drag_start = None;
        self.screenshot_annotations.clear();
        self.screenshot_draft = None;
        self.screenshot_undo.clear();
        self.screenshot_redo.clear();
        self.screenshot_ocr_text = None;
        self.screenshot_notice = None;
        self.pending_screenshot_capture = Some(receiver);
    }

    fn start_screenshot_clipboard_load(&mut self) {
        if self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some()
        {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(screenshots::load_clipboard_image());
        });
        self.screenshot_notice = None;
        self.pending_screenshot_clipboard_load = Some(receiver);
    }

    fn start_screenshot_clipboard_copy(&mut self) {
        let Some(frame) = self.screenshot_frame.as_ref().map(Arc::clone) else {
            return;
        };
        if self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some()
        {
            return;
        }
        let selection = self.screenshot_crop;
        let annotations = self.screenshot_annotations.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(screenshots::copy_to_clipboard(
                &frame,
                selection,
                &annotations,
            ));
        });
        self.screenshot_notice = None;
        self.pending_screenshot_clipboard_copy = Some(receiver);
    }

    fn start_screenshot_pin(&mut self) {
        let Some(frame) = self.screenshot_frame.as_ref().map(Arc::clone) else {
            return;
        };
        if self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some()
        {
            return;
        }
        let selection = self.screenshot_crop;
        let annotations = self.screenshot_annotations.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(screenshots::preview_output(&frame, selection, &annotations));
        });
        self.screenshot_notice = None;
        self.pending_screenshot_pin = Some(receiver);
    }

    fn start_screenshot_ocr(&mut self) {
        let Some(frame) = self.screenshot_frame.as_ref().map(Arc::clone) else {
            return;
        };
        if self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some()
        {
            return;
        }
        let selection = self.screenshot_crop;
        let annotations = self.screenshot_annotations.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(screenshots_ocr::recognize(&frame, selection, &annotations));
        });
        self.screenshot_ocr_text = None;
        self.screenshot_notice = None;
        self.pending_screenshot_ocr = Some(receiver);
    }

    fn choose_screenshot_save_path(&mut self) {
        let language = self.preferences.language;
        let Some(frame) = self.screenshot_frame.as_ref().map(Arc::clone) else {
            return;
        };
        if self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.pending_screenshot_pin.is_some()
            || self.pending_screenshot_ocr.is_some()
        {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                crate::language::text(language, "screenshots_png_image"),
                &["png"],
            )
            .set_file_name(crate::language::text(
                language,
                "screenshots_default_filename",
            ))
            .save_file()
        else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        let selection = self.screenshot_crop;
        let annotations = self.screenshot_annotations.clone();
        std::thread::spawn(move || {
            let result = if !annotations.is_empty() {
                screenshots::save_png_annotated(&frame, &path, selection, &annotations)
            } else if let Some(selection) = selection {
                screenshots::save_png_region(&frame, &path, Some(selection))
            } else {
                screenshots::save_png(&frame, &path)
            };
            let _ = sender.send(result);
        });
        self.screenshot_notice = None;
        self.pending_screenshot_save = Some(receiver);
    }

    pub(super) fn poll_screenshot_tasks(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.pending_screenshot_displays {
            match receiver.try_recv() {
                Ok(Ok(displays)) => {
                    if !displays
                        .iter()
                        .any(|display| Some(display.id) == self.selected_screenshot_display)
                    {
                        self.selected_screenshot_display =
                            displays.first().map(|display| display.id);
                    }
                    self.screenshot_displays = displays;
                    if self.screenshot_displays.is_empty() {
                        self.screenshot_notice = Some(Err("No displays are available.".to_owned()));
                    }
                    self.pending_screenshot_displays = None;
                }
                Ok(Err(error)) => {
                    self.screenshot_notice = Some(Err(error));
                    self.pending_screenshot_displays = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_notice =
                        Some(Err("Display discovery stopped unexpectedly.".to_owned()));
                    self.pending_screenshot_displays = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_screenshot_capture {
            match receiver.try_recv() {
                Ok(Ok(frame)) => {
                    self.install_screenshot_frame(context, frame);
                    self.pending_screenshot_capture = None;
                }
                Ok(Err(error)) => {
                    self.screenshot_notice = Some(Err(error));
                    self.pending_screenshot_capture = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_notice = Some(Err("Capture stopped unexpectedly.".to_owned()));
                    self.pending_screenshot_capture = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_screenshot_clipboard_load {
            match receiver.try_recv() {
                Ok(Ok(frame)) => {
                    self.install_screenshot_frame(context, frame);
                    self.screenshot_notice = Some(Ok("Loaded clipboard image.".to_owned()));
                    self.pending_screenshot_clipboard_load = None;
                }
                Ok(Err(error)) => {
                    self.screenshot_notice = Some(Err(error));
                    self.pending_screenshot_clipboard_load = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_notice =
                        Some(Err("Clipboard loading stopped unexpectedly.".to_owned()));
                    self.pending_screenshot_clipboard_load = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_screenshot_save {
            match receiver.try_recv() {
                Ok(result) => {
                    self.screenshot_notice = Some(result);
                    self.pending_screenshot_save = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_notice =
                        Some(Err("Saving PNG stopped unexpectedly.".to_owned()));
                    self.pending_screenshot_save = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_screenshot_clipboard_copy {
            match receiver.try_recv() {
                Ok(result) => {
                    self.screenshot_notice = Some(result);
                    self.pending_screenshot_clipboard_copy = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_notice =
                        Some(Err("Clipboard copy stopped unexpectedly.".to_owned()));
                    self.pending_screenshot_clipboard_copy = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_screenshot_pin {
            match receiver.try_recv() {
                Ok(Ok(preview)) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [preview.width as usize, preview.height as usize],
                        &preview.rgba,
                    );
                    self.screenshot_pinned_texture = Some(context.load_texture(
                        "screenshot-pinned-preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                    self.screenshot_notice =
                        Some(Ok("Pinned screenshot preview opened.".to_owned()));
                    self.pending_screenshot_pin = None;
                }
                Ok(Err(error)) => {
                    self.screenshot_notice = Some(Err(error));
                    self.pending_screenshot_pin = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_notice =
                        Some(Err("Pinned preview stopped unexpectedly.".to_owned()));
                    self.pending_screenshot_pin = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_screenshot_ocr {
            match receiver.try_recv() {
                Ok(Ok(text)) => {
                    if text.is_empty() {
                        self.screenshot_notice =
                            Some(Ok("OCR finished. No text was recognized.".to_owned()));
                    } else {
                        context.copy_text(text.clone());
                        self.screenshot_notice =
                            Some(Ok("Recognized text copied to the clipboard.".to_owned()));
                        self.screenshot_ocr_text = Some(text);
                    }
                    self.pending_screenshot_ocr = None;
                }
                Ok(Err(error)) => {
                    self.screenshot_notice = Some(Err(error));
                    self.pending_screenshot_ocr = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.screenshot_notice = Some(Err("OCR stopped unexpectedly.".to_owned()));
                    self.pending_screenshot_ocr = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
    }

    fn install_screenshot_frame(
        &mut self,
        context: &egui::Context,
        frame: screenshots::CaptureFrame,
    ) {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [frame.preview_width as usize, frame.preview_height as usize],
            &frame.preview_rgba,
        );
        self.screenshot_texture =
            Some(context.load_texture("screenshot-preview", image, egui::TextureOptions::LINEAR));
        self.screenshot_frame = Some(Arc::new(frame));
        self.screenshot_crop = None;
        self.screenshot_drag_start = None;
        self.screenshot_annotations.clear();
        self.screenshot_draft = None;
        self.screenshot_undo.clear();
        self.screenshot_redo.clear();
        self.screenshot_ocr_text = None;
    }

    fn record_screenshot_undo(&mut self) {
        if self.screenshot_undo.len() >= 50 {
            self.screenshot_undo.remove(0);
        }
        self.screenshot_undo
            .push(self.screenshot_annotations.clone());
        self.screenshot_redo.clear();
    }

    pub(super) fn show_screenshot_pinned_viewport(&mut self, context: &egui::Context) {
        let language = self.preferences.language;
        let Some(texture) = self.screenshot_pinned_texture.clone() else {
            return;
        };
        let source_size = texture.size_vec2();
        let scale = (520.0 / source_size.x.max(source_size.y)).min(1.0);
        let window_size = [
            (source_size.x * scale).max(240.0),
            (source_size.y * scale).max(160.0),
        ];
        let window_title = crate::language::text(language, "screenshots_pinned_window_title");
        let mut close_requested = false;
        context.show_viewport_immediate(
            egui::ViewportId::from_hash_of("screenshot-pinned-preview"),
            egui::ViewportBuilder::default()
                .with_title(window_title)
                .with_inner_size(window_size)
                .with_min_inner_size([200.0, 120.0])
                .with_always_on_top(),
            |viewport_context, class| {
                close_requested =
                    viewport_context.input(|input| input.viewport().close_requested());
                if close_requested {
                    return;
                }
                if class == egui::ViewportClass::Embedded {
                    egui::Window::new(window_title).show(viewport_context, |ui| {
                        show_pinned_image(ui, &texture);
                    });
                } else {
                    egui::CentralPanel::default().show(viewport_context, |ui| {
                        show_pinned_image(ui, &texture);
                    });
                }
            },
        );
        if close_requested {
            self.screenshot_pinned_texture = None;
            #[cfg(target_os = "macos")]
            screenshots_macos::reset();
        } else {
            #[cfg(target_os = "macos")]
            screenshots_macos::configure(window_title);
        }
    }
}

fn localized_screenshot_tool(language: crate::language::Language, tool: Tool) -> &'static str {
    let key = match tool {
        Tool::Select => "screenshots_tool_select",
        Tool::Pen => "screenshots_tool_pen",
        Tool::Rectangle => "screenshots_tool_rectangle",
        Tool::Ellipse => "screenshots_tool_ellipse",
        Tool::Line => "screenshots_tool_line",
        Tool::Arrow => "screenshots_tool_arrow",
    };
    crate::language::text(language, key)
}

fn localized_screenshot_message(language: crate::language::Language, message: &str) -> String {
    let exact_messages = [
        ("No displays are available.", "screenshots_error_no_displays"),
        (
            "Display discovery stopped unexpectedly.",
            "screenshots_error_discovery_stopped",
        ),
        (
            "Capture stopped unexpectedly.",
            "screenshots_error_capture_stopped",
        ),
        (
            "Loaded clipboard image.",
            "screenshots_notice_clipboard_loaded",
        ),
        (
            "Clipboard loading stopped unexpectedly.",
            "screenshots_error_clipboard_load_stopped",
        ),
        (
            "Saving PNG stopped unexpectedly.",
            "screenshots_error_save_stopped",
        ),
        (
            "Clipboard copy stopped unexpectedly.",
            "screenshots_error_copy_stopped",
        ),
        (
            "Pinned screenshot preview opened.",
            "screenshots_notice_pin_opened",
        ),
        (
            "Pinned preview stopped unexpectedly.",
            "screenshots_error_pin_stopped",
        ),
        (
            "OCR finished. No text was recognized.",
            "screenshots_notice_ocr_empty",
        ),
        (
            "Recognized text copied to the clipboard.",
            "screenshots_notice_ocr_copied",
        ),
        ("Copied recognized text.", "screenshots_notice_text_copied"),
        (
            "OCR stopped unexpectedly.",
            "screenshots_error_ocr_stopped",
        ),
        (
            "The selected display is no longer available. Refresh displays.",
            "screenshots_error_display_unavailable",
        ),
        (
            "The display resolution is outside the supported capture range.",
            "screenshots_error_display_size",
        ),
        (
            "The clipboard image is too large to display safely.",
            "screenshots_error_clipboard_too_large",
        ),
        (
            "The clipboard image has incomplete pixel data.",
            "screenshots_error_clipboard_incomplete",
        ),
        (
            "The captured image is too large to display safely.",
            "screenshots_error_capture_too_large",
        ),
        (
            "Choose a .png output filename.",
            "screenshots_error_png_filename",
        ),
        (
            "The selected image region is incomplete.",
            "screenshots_error_region_incomplete",
        ),
        (
            "Captured image data is incomplete.",
            "screenshots_error_image_incomplete",
        ),
        (
            "Choose a valid screenshot region.",
            "screenshots_error_region_invalid",
        ),
        (
            "The screenshot region is empty or outside the image.",
            "screenshots_error_region_outside",
        ),
        (
            "Tesseract OCR is not installed. Install Tesseract and at least one language pack; English and Simplified Chinese are recommended.",
            "screenshots_error_tesseract_missing",
        ),
        (
            "Tesseract could not list its installed language data.",
            "screenshots_error_tesseract_languages_unavailable",
        ),
        (
            "Tesseract has no installed language data. Install at least one trained language pack.",
            "screenshots_error_tesseract_no_languages",
        ),
    ];
    if let Some((_, key)) = exact_messages
        .iter()
        .find(|(candidate, _)| *candidate == message)
    {
        return crate::language::text(language, key).to_owned();
    }

    let prefixes = [
        (
            "Could not list displays: ",
            "screenshots_error_list_displays_prefix",
        ),
        (
            "Could not identify display: ",
            "screenshots_error_identify_display_prefix",
        ),
        (
            "Capture failed. Check screen recording permission: ",
            "screenshots_error_capture_prefix",
        ),
        (
            "Could not open the system clipboard: ",
            "screenshots_error_open_clipboard_prefix",
        ),
        (
            "The clipboard does not contain a readable image: ",
            "screenshots_error_read_clipboard_prefix",
        ),
        (
            "Could not copy the image: ",
            "screenshots_error_copy_image_prefix",
        ),
        (
            "Could not create new PNG file: ",
            "screenshots_error_create_png_prefix",
        ),
        ("Could not save PNG: ", "screenshots_error_save_png_prefix"),
        (
            "Could not create a private OCR image file: ",
            "screenshots_error_create_ocr_file_prefix",
        ),
        (
            "Could not encode the OCR image: ",
            "screenshots_error_encode_ocr_prefix",
        ),
        (
            "Could not flush the OCR image: ",
            "screenshots_error_flush_ocr_prefix",
        ),
        (
            "Could not start Tesseract OCR: ",
            "screenshots_error_start_tesseract_prefix",
        ),
        (
            "Could not list Tesseract languages: ",
            "screenshots_error_list_tesseract_languages_prefix",
        ),
        (
            "Tesseract OCR failed: ",
            "screenshots_error_tesseract_failed_prefix",
        ),
    ];
    for (prefix, key) in prefixes {
        if let Some(detail) = message.strip_prefix(prefix) {
            return format!("{}{detail}", crate::language::text(language, key));
        }
    }

    if let Some(detail) = message.strip_prefix("Copied ") {
        if let Some((dimensions, suffix)) = detail.split_once(" image to the clipboard.") {
            if let Some((width, height)) = dimensions.split_once(" × ") {
                return crate::language::text(language, "screenshots_notice_image_copied")
                    .replace("{width}", width)
                    .replace("{height}", height);
            }
            return format!("Copied {dimensions} image to the clipboard.{suffix}");
        }
    }
    if let Some(path) = message
        .strip_prefix("Saved screenshot to ")
        .and_then(|message| message.strip_suffix('.'))
    {
        return crate::language::text(language, "screenshots_notice_saved_png")
            .replace("{path}", path);
    }
    if let Some(status) = message
        .strip_prefix("Tesseract OCR exited with ")
        .and_then(|message| message.strip_suffix('.'))
    {
        return crate::language::text(language, "screenshots_error_tesseract_exit")
            .replace("{status}", status);
    }
    if let Some(id) = message.strip_prefix("Display ") {
        if id.chars().all(|character| character.is_ascii_digit()) {
            return crate::language::text(language, "screenshots_display_name").replace("{id}", id);
        }
    }
    message.to_owned()
}

fn show_pinned_image(ui: &mut egui::Ui, texture: &egui::TextureHandle) {
    let available = ui.available_size();
    let image_size = texture.size_vec2();
    let scale = (available.x / image_size.x)
        .min(available.y / image_size.y)
        .max(0.0);
    let size = image_size * scale;
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
}

fn normalized_crop(selection: egui::Rect, image: egui::Rect) -> [f32; 4] {
    [
        ((selection.min.x - image.min.x) / image.width()).clamp(0.0, 1.0),
        ((selection.min.y - image.min.y) / image.height()).clamp(0.0, 1.0),
        ((selection.max.x - image.min.x) / image.width()).clamp(0.0, 1.0),
        ((selection.max.y - image.min.y) / image.height()).clamp(0.0, 1.0),
    ]
}

fn normalized_point(point: egui::Pos2, image: egui::Rect) -> [f32; 2] {
    [
        ((point.x - image.min.x) / image.width()).clamp(0.0, 1.0),
        ((point.y - image.min.y) / image.height()).clamp(0.0, 1.0),
    ]
}

fn draw_annotation(
    painter: &egui::Painter,
    image: egui::Rect,
    image_width: u32,
    annotation: &Annotation,
) {
    if annotation.points.len() < 2 {
        return;
    }
    let points: Vec<egui::Pos2> = annotation
        .points
        .iter()
        .map(|point| {
            egui::pos2(
                image.min.x + point[0] * image.width(),
                image.min.y + point[1] * image.height(),
            )
        })
        .collect();
    let color = egui::Color32::from_rgba_unmultiplied(
        annotation.color[0],
        annotation.color[1],
        annotation.color[2],
        annotation.color[3],
    );
    let stroke = egui::Stroke::new(
        (annotation.width * image.width() / image_width as f32).max(1.0),
        color,
    );
    let first = points[0];
    let last = *points.last().unwrap();
    match annotation.tool {
        Tool::Select => {}
        Tool::Pen => {
            painter.add(egui::Shape::line(points, stroke));
        }
        Tool::Line => {
            painter.line_segment([first, last], stroke);
        }
        Tool::Arrow => {
            painter.line_segment([first, last], stroke);
            let angle = (last.y - first.y).atan2(last.x - first.x);
            let length = (14.0 * image.width() / image_width as f32).max(stroke.width * 4.0);
            for direction in [-1.0_f32, 1.0] {
                let branch = angle + direction * std::f32::consts::PI / 6.0;
                painter.line_segment(
                    [
                        egui::pos2(
                            last.x - length * branch.cos(),
                            last.y - length * branch.sin(),
                        ),
                        last,
                    ],
                    stroke,
                );
            }
        }
        Tool::Rectangle => {
            painter.rect_stroke(
                egui::Rect::from_two_pos(first, last),
                egui::CornerRadius::ZERO,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Tool::Ellipse => {
            let center = egui::pos2((first.x + last.x) / 2.0, (first.y + last.y) / 2.0);
            let radii = [
                (last.x - first.x).abs() / 2.0,
                (last.y - first.y).abs() / 2.0,
            ];
            let points = (0..=96)
                .map(|step| {
                    let angle = std::f32::consts::TAU * step as f32 / 96.0;
                    egui::pos2(
                        center.x + radii[0] * angle.cos(),
                        center.y + radii[1] * angle.sin(),
                    )
                })
                .collect();
            painter.add(egui::Shape::line(points, stroke));
        }
    }
}
