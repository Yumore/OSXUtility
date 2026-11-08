use crate::{loading, screenshots, UnifiedApp};
use eframe::egui;
use std::sync::{mpsc, Arc};

impl UnifiedApp {
    pub(super) fn show_screenshots(&mut self, ui: &mut egui::Ui) {
        if !self.screenshot_displays_loaded && self.pending_screenshot_displays.is_none() {
            self.refresh_screenshot_displays();
        }
        ui.heading("Screenshots");
        ui.label("Capture a display or load an image from the clipboard, then copy or save the full image or a selected region. Your operating system may request screen recording permission.");
        ui.add_space(10.0);
        let busy = self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
            || self.screenshot_drag_start.is_some();
        ui.horizontal(|ui| {
            let selected_name = self
                .screenshot_displays
                .iter()
                .find(|display| Some(display.id) == self.selected_screenshot_display)
                .map(|display| format!("{} · {} × {}", display.name, display.width, display.height))
                .unwrap_or_else(|| "Choose a display".to_owned());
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
                .add_enabled(!busy, egui::Button::new("Refresh displays"))
                .clicked()
            {
                self.refresh_screenshot_displays();
            }
            if ui
                .add_enabled(
                    !busy && self.selected_screenshot_display.is_some(),
                    egui::Button::new("Capture display"),
                )
                .clicked()
            {
                self.start_screenshot_capture();
            }
            if ui
                .add_enabled(!busy, egui::Button::new("Load clipboard image"))
                .clicked()
            {
                self.start_screenshot_clipboard_load();
            }
        });
        if self.pending_screenshot_displays.is_some() {
            loading(ui, "Finding displays...");
        }
        if self.pending_screenshot_capture.is_some() {
            loading(ui, "Capturing display...");
        }
        if self.pending_screenshot_clipboard_load.is_some() {
            loading(ui, "Loading clipboard image...");
        }
        if let Some(notice) = &self.screenshot_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        if let (Some(frame), Some(texture)) = (
            self.screenshot_frame.clone(),
            self.screenshot_texture.clone(),
        ) {
            ui.add_space(12.0);
            ui.label(format!("Image {} × {} pixels", frame.width, frame.height));
            ui.horizontal(|ui| {
                ui.label(if self.screenshot_crop.is_some() {
                    "Selected region"
                } else {
                    "Whole image selected"
                });
                if self.screenshot_crop.is_some() && ui.button("Use whole image").clicked() {
                    self.screenshot_crop = None;
                }
                ui.small("Drag on the preview to select a region.");
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Copy image"))
                    .clicked()
                {
                    self.start_screenshot_clipboard_copy();
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Save PNG..."))
                    .clicked()
                {
                    self.choose_screenshot_save_path();
                }
            });
            if self.pending_screenshot_clipboard_copy.is_some() {
                loading(ui, "Copying image...");
            }
            if self.pending_screenshot_save.is_some() {
                loading(ui, "Saving PNG...");
            }
            let scale = (ui.available_width().max(1.0) / frame.preview_width as f32).min(1.0);
            let size = egui::vec2(
                frame.preview_width as f32 * scale,
                frame.preview_height as f32 * scale,
            );
            egui::ScrollArea::vertical().show(ui, |ui| {
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::drag());
                ui.painter().image(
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
                    self.screenshot_crop = None;
                }
                let dragged = self
                    .screenshot_drag_start
                    .zip(pointer)
                    .map(|(start, end)| egui::Rect::from_two_pos(start, end).intersect(rect));
                if response.drag_stopped() {
                    self.screenshot_crop = dragged
                        .filter(|region| region.width() >= 4.0 && region.height() >= 4.0)
                        .map(|region| normalized_crop(region, rect));
                    self.screenshot_drag_start = None;
                } else if self.screenshot_drag_start.is_some()
                    && !ui.input(|input| input.pointer.primary_down())
                {
                    self.screenshot_drag_start = None;
                }
                let selection = dragged.or_else(|| {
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
                    ui.painter().rect_stroke(
                        selection,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(2.0_f32, app_material::success()),
                        egui::StrokeKind::Inside,
                    );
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
        self.screenshot_notice = None;
        self.pending_screenshot_capture = Some(receiver);
    }

    fn start_screenshot_clipboard_load(&mut self) {
        if self.pending_screenshot_displays.is_some()
            || self.pending_screenshot_capture.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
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
        {
            return;
        }
        let selection = self.screenshot_crop;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(screenshots::copy_to_clipboard(&frame, selection));
        });
        self.screenshot_notice = None;
        self.pending_screenshot_clipboard_copy = Some(receiver);
    }

    fn choose_screenshot_save_path(&mut self) {
        let Some(frame) = self.screenshot_frame.as_ref().map(Arc::clone) else {
            return;
        };
        if self.pending_screenshot_save.is_some()
            || self.pending_screenshot_clipboard_load.is_some()
            || self.pending_screenshot_clipboard_copy.is_some()
        {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name("Screenshot.png")
            .save_file()
        else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        let selection = self.screenshot_crop;
        std::thread::spawn(move || {
            let result = if let Some(selection) = selection {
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
    }
}

fn normalized_crop(selection: egui::Rect, image: egui::Rect) -> [f32; 4] {
    [
        ((selection.min.x - image.min.x) / image.width()).clamp(0.0, 1.0),
        ((selection.min.y - image.min.y) / image.height()).clamp(0.0, 1.0),
        ((selection.max.x - image.min.x) / image.width()).clamp(0.0, 1.0),
        ((selection.max.y - image.min.y) / image.height()).clamp(0.0, 1.0),
    ]
}
