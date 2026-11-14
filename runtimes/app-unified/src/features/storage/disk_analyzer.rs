use app_core::cancellation::CancellationToken;
use app_core::kudu_disk_analyzer::{
    KuduDiskAnalyzerProvider, KuduDiskDrive, KuduDiskFileType, KuduDiskNode, KuduDiskProgress,
};
use app_material::ThemeMode;
use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

const TREEMAP_COLORS: [Color32; 10] = [
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(217, 119, 6),
    Color32::from_rgb(180, 83, 9),
    Color32::from_rgb(146, 64, 14),
    Color32::from_rgb(120, 53, 15),
    Color32::from_rgb(161, 98, 7),
    Color32::from_rgb(202, 138, 4),
    Color32::from_rgb(234, 179, 8),
    Color32::from_rgb(250, 204, 21),
    Color32::from_rgb(251, 191, 36),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ViewMode {
    Folders,
    FileTypes,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScanMode {
    Directory,
    FileTypes,
}

enum WorkerMessage {
    Drives(Result<Vec<KuduDiskDrive>, String>),
    Progress(KuduDiskProgress),
    Directory(Result<KuduDiskNode, String>, bool),
    FileTypes(Result<Vec<KuduDiskFileType>, String>, bool),
}

/// Read-only disk usage explorer. Scans run off the UI thread and can be cancelled.
pub(super) struct KuduDiskAnalyzerPanel {
    provider: Arc<dyn KuduDiskAnalyzerProvider>,
    drives: Vec<KuduDiskDrive>,
    selected_drive: String,
    drives_loaded: bool,
    drives_loading: bool,
    scan_mode: Option<ScanMode>,
    cancellation: CancellationToken,
    progress: Option<KuduDiskProgress>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    root: Option<KuduDiskNode>,
    breadcrumb: Vec<String>,
    treemap_path: String,
    treemap_language: Option<crate::language::Language>,
    treemap_theme: Option<ThemeMode>,
    treemap_items: Vec<TreemapItem>,
    file_types: Vec<KuduDiskFileType>,
    file_types_loaded: bool,
    view_mode: ViewMode,
    error: Option<String>,
    notice: Option<String>,
    entry_scan_pending: bool,
    entry_scan_started: bool,
}

impl KuduDiskAnalyzerPanel {
    pub(super) fn new(provider: Arc<dyn KuduDiskAnalyzerProvider>) -> Self {
        Self {
            provider,
            drives: Vec::new(),
            selected_drive: String::new(),
            drives_loaded: false,
            drives_loading: false,
            scan_mode: None,
            cancellation: CancellationToken::default(),
            progress: None,
            receiver: None,
            root: None,
            breadcrumb: Vec::new(),
            treemap_path: String::new(),
            treemap_language: None,
            treemap_theme: None,
            treemap_items: Vec::new(),
            file_types: Vec::new(),
            file_types_loaded: false,
            view_mode: ViewMode::Folders,
            error: None,
            notice: None,
            entry_scan_pending: false,
            entry_scan_started: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.drives_loading || self.scan_mode.is_some() || self.entry_scan_pending
    }

    fn request_scan_on_entry(&mut self) {
        self.entry_scan_pending = true;
        if !self.drives_loaded && !self.drives_loading {
            self.start_drive_load();
        }
    }

    /// Hosts should poll this even while the analyzer page is hidden so a
    /// completed scan cannot leave the main application busy indefinitely.
    pub(super) fn poll(&mut self, context: &egui::Context, other_operations_busy: bool) {
        self.poll_worker();
        if self.entry_scan_pending
            && self.drives_loaded
            && !self.drives_loading
            && !other_operations_busy
        {
            self.entry_scan_pending = false;
            if let Some(system_drive) = self.drives.iter().find(|drive| drive.is_system) {
                self.selected_drive = system_drive.root.clone();
                let mode = match self.view_mode {
                    ViewMode::Folders => ScanMode::Directory,
                    ViewMode::FileTypes => ScanMode::FileTypes,
                };
                self.start_scan(mode);
            } else {
                self.error = Some(
                    "No system drive is available; select a drive before analyzing.".to_owned(),
                );
            }
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        if !self.entry_scan_started && !other_operations_busy {
            self.entry_scan_started = true;
            self.request_scan_on_entry();
        }
        crate::material_card(ui, theme, |ui| self.render_header(ui, language));
        crate::material_card(ui, theme, |ui| {
            self.render_toolbar(ui, language, other_operations_busy)
        });
        self.render_feedback(ui, theme, language);
        crate::material_card(ui, theme, |ui| {
            self.render_view_switch(ui, language, other_operations_busy)
        });
        self.render_activity(ui, theme, language);

        match self.view_mode {
            ViewMode::Folders => self.render_folder_view(ui, theme, language),
            ViewMode::FileTypes => self.render_file_type_view(ui, theme, language),
        }
    }

    fn render_header(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.label(crate::language::text(language, "disk_analyzer_description"));
        ui.add_space(10.0);
    }

    fn render_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        ui.horizontal_wrapped(|ui| {
            let selected_text = self
                .drives
                .iter()
                .find(|drive| drive.root == self.selected_drive)
                .map(|drive| drive_summary(drive, language))
                .unwrap_or_else(|| {
                    if self.drives_loaded {
                        crate::language::text(language, "disk_analyzer_no_fixed_drives").to_owned()
                    } else {
                        crate::language::text(language, "disk_analyzer_drives_not_loaded")
                            .to_owned()
                    }
                });
            ui.vertical(|ui| {
                ui.label(crate::language::text(language, "disk_analyzer_drive"));
                ui.add_enabled_ui(!self.is_busy() && !other_operations_busy, |ui| {
                    egui::ComboBox::from_id_salt("kudu_disk_analyzer_drive")
                        .width(240.0)
                        .selected_text(selected_text)
                        .show_ui(ui, |ui| {
                            let drives = self.drives.clone();
                            for drive in drives {
                                let label = format!(
                                    "{}: {}{}",
                                    drive.root,
                                    drive.label,
                                    if drive.is_system {
                                        crate::language::text(
                                            language,
                                            "disk_analyzer_system_drive",
                                        )
                                    } else {
                                        ""
                                    }
                                );
                                if ui
                                    .selectable_value(
                                        &mut self.selected_drive,
                                        drive.root.clone(),
                                        label,
                                    )
                                    .changed()
                                {
                                    self.clear_results();
                                }
                            }
                        });
                });
            });

            if ui
                .add_enabled(
                    !self.is_busy() && !other_operations_busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "disk_analyzer_refresh_drives",
                    )),
                )
                .clicked()
            {
                self.start_drive_load();
            }

            if ui
                .add_enabled(
                    !self.is_busy() && !other_operations_busy && !self.selected_drive.is_empty(),
                    egui::Button::new(crate::language::text(
                        language,
                        "disk_analyzer_analyze_folders",
                    )),
                )
                .clicked()
            {
                self.view_mode = ViewMode::Folders;
                self.start_scan(ScanMode::Directory);
            }

            if self.scan_mode.is_some()
                && ui
                    .button(crate::language::text(language, "disk_analyzer_cancel_scan"))
                    .clicked()
            {
                self.cancellation.cancel();
                self.notice = None;
            }
        });

        if let Some(drive) = self
            .drives
            .iter()
            .find(|drive| drive.root == self.selected_drive)
        {
            ui.label(disk_analyzer_text(
                language,
                "disk_analyzer_drive_capacity",
                &[
                    (
                        "free",
                        format!("{:.1}", drive.free_bytes as f64 / 1_073_741_824.0),
                    ),
                    (
                        "used",
                        format!("{:.1}", drive.used_bytes as f64 / 1_073_741_824.0),
                    ),
                    (
                        "total",
                        format!("{:.1}", drive.total_bytes as f64 / 1_073_741_824.0),
                    ),
                ],
            ));
        }
    }

    fn render_feedback(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if let Some(error) = self.error.clone() {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        app_material::error(),
                        localized_disk_analyzer_message(language, &error),
                    );
                    if ui
                        .small_button(crate::language::text(language, "disk_analyzer_dismiss"))
                        .clicked()
                    {
                        self.error = None;
                    }
                });
            });
        }
        if let Some(notice) = &self.notice {
            crate::material_card(ui, theme, |ui| {
                ui.label(
                    RichText::new(localized_disk_analyzer_message(language, notice))
                        .color(app_material::text_secondary()),
                );
            });
        }
    }

    fn render_activity(
        &self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if self.drives_loading {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "disk_analyzer_loading_drives",
                    ));
                });
            });
        }
        if let Some(mode) = self.scan_mode {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        match mode {
                            ScanMode::Directory => "disk_analyzer_scanning_folders",
                            ScanMode::FileTypes => "disk_analyzer_scanning_file_types",
                        },
                    ));
                    if let Some(progress) = &self.progress {
                        ui.label(disk_analyzer_text(
                            language,
                            "disk_analyzer_progress_summary",
                            &[
                                ("entries", progress.items_found.to_string()),
                                ("size", format_bytes(progress.size_bytes)),
                            ],
                        ));
                    }
                });
                if let Some(progress) = &self.progress {
                    ui.small(disk_analyzer_text(
                        language,
                        "disk_analyzer_current_path",
                        &[("path", progress.current_path.clone())],
                    ));
                }
            });
        }
    }

    fn render_view_switch(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        ui.add_enabled_ui(self.scan_mode.is_none() && !other_operations_busy, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(
                        self.view_mode == ViewMode::Folders,
                        crate::language::text(language, "disk_analyzer_folder_sizes"),
                    )
                    .clicked()
                {
                    self.view_mode = ViewMode::Folders;
                }
                if ui
                    .selectable_label(
                        self.view_mode == ViewMode::FileTypes,
                        crate::language::text(language, "disk_analyzer_file_types"),
                    )
                    .clicked()
                {
                    self.view_mode = ViewMode::FileTypes;
                    if self.root.is_some()
                        && !self.file_types_loaded
                        && !self.selected_drive.is_empty()
                    {
                        self.start_scan(ScanMode::FileTypes);
                    }
                }
            });
        });
        ui.separator();
    }

    fn render_folder_view(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if self.scan_mode == Some(ScanMode::Directory) {
            return;
        }
        if self.root.is_none() {
            if self.error.is_none() && self.drives_loaded && self.scan_mode.is_none() {
                ui.label(crate::language::text(
                    language,
                    "disk_analyzer_empty_folders",
                ));
            }
            return;
        }

        let Some(root) = self.root.as_ref() else {
            return;
        };
        let current_path = self.breadcrumb.last().cloned().unwrap_or_default();
        if current_path != self.treemap_path
            || self.treemap_language != Some(language)
            || self.treemap_theme != Some(theme)
        {
            self.treemap_items = folder_treemap_items(root, &self.breadcrumb, theme, language);
            self.treemap_path = current_path;
            self.treemap_language = Some(language);
            self.treemap_theme = Some(theme);
        }
        match render_folder_contents(
            ui,
            root,
            &self.breadcrumb,
            &self.treemap_items,
            theme,
            language,
        ) {
            FolderAction::None => {}
            FolderAction::GoTo(index) => self.breadcrumb.truncate(index + 1),
            FolderAction::Drill(path) => self.breadcrumb.push(path),
        }
    }

    fn render_file_type_view(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if self.scan_mode == Some(ScanMode::FileTypes) {
            return;
        }
        if !self.file_types_loaded {
            ui.label(if self.root.is_some() {
                crate::language::text(language, "disk_analyzer_switch_file_types")
            } else {
                crate::language::text(language, "disk_analyzer_analyze_before_file_types")
            });
            return;
        }
        if self.file_types.is_empty() {
            ui.label(crate::language::text(
                language,
                "disk_analyzer_no_file_types",
            ));
            return;
        }
        render_file_type_contents(ui, &self.file_types, theme, language);
    }

    fn start_drive_load(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Drives(provider.drives()));
        });
        self.receiver = Some(receiver);
        self.drives_loading = true;
        self.error = None;
        self.notice = None;
    }

    fn start_scan(&mut self, mode: ScanMode) {
        if self.is_busy() || self.selected_drive.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let drive = self.selected_drive.clone();
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let progress_sender = sender.clone();
        let worker_cancellation = cancellation.clone();
        thread::spawn(move || {
            let report = |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            match mode {
                ScanMode::Directory => {
                    let result = provider.analyze(&drive, &worker_cancellation, &report);
                    let _ = sender.send(WorkerMessage::Directory(
                        result,
                        worker_cancellation.is_cancelled(),
                    ));
                }
                ScanMode::FileTypes => {
                    let result = provider.file_types(&drive, &worker_cancellation, &report);
                    let _ = sender.send(WorkerMessage::FileTypes(
                        result,
                        worker_cancellation.is_cancelled(),
                    ));
                }
            }
        });
        self.receiver = Some(receiver);
        self.scan_mode = Some(mode);
        self.progress = None;
        self.error = None;
        self.notice = None;
        match mode {
            ScanMode::Directory => {
                self.root = None;
                self.breadcrumb.clear();
                self.treemap_path.clear();
                self.treemap_language = None;
                self.treemap_theme = None;
                self.treemap_items.clear();
                self.file_types.clear();
                self.file_types_loaded = false;
            }
            ScanMode::FileTypes => {
                self.file_types.clear();
                self.file_types_loaded = false;
            }
        }
    }

    fn poll_worker(&mut self) {
        let Some(receiver) = self.receiver.as_ref() else {
            return;
        };
        let (messages, disconnected) = {
            let mut messages = Vec::new();
            let mut disconnected = false;
            loop {
                match receiver.try_recv() {
                    Ok(message) => messages.push(message),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            (messages, disconnected)
        };

        let mut completed = false;
        for message in messages {
            match message {
                WorkerMessage::Drives(Ok(drives)) => {
                    let selected_drive_still_exists =
                        drives.iter().any(|drive| drive.root == self.selected_drive);
                    if !selected_drive_still_exists {
                        self.selected_drive = drives
                            .iter()
                            .find(|drive| drive.is_system)
                            .or_else(|| drives.first())
                            .map(|drive| drive.root.clone())
                            .unwrap_or_default();
                        self.clear_results();
                    }
                    self.drives = drives;
                    self.drives_loaded = true;
                    self.drives_loading = false;
                    completed = true;
                }
                WorkerMessage::Drives(Err(error)) => {
                    self.error = Some(error);
                    self.drives_loaded = true;
                    self.drives_loading = false;
                    completed = true;
                }
                WorkerMessage::Progress(progress) => self.progress = Some(progress),
                WorkerMessage::Directory(Ok(root), _) => {
                    self.breadcrumb = vec![root.path.clone()];
                    self.root = Some(root);
                    self.treemap_path.clear();
                    self.treemap_language = None;
                    self.treemap_theme = None;
                    self.treemap_items.clear();
                    self.scan_mode = None;
                    self.progress = None;
                    completed = true;
                }
                WorkerMessage::Directory(Err(error), cancelled) => {
                    self.scan_mode = None;
                    self.progress = None;
                    if cancelled {
                        self.notice = Some("Folder scan cancelled.".to_owned());
                    } else {
                        self.error = Some(error);
                    }
                    completed = true;
                }
                WorkerMessage::FileTypes(Ok(file_types), _) => {
                    self.file_types = file_types;
                    self.file_types_loaded = true;
                    self.scan_mode = None;
                    self.progress = None;
                    completed = true;
                }
                WorkerMessage::FileTypes(Err(error), cancelled) => {
                    self.scan_mode = None;
                    self.progress = None;
                    if cancelled {
                        self.notice = Some("File-type scan cancelled.".to_owned());
                    } else {
                        self.error = Some(error);
                    }
                    completed = true;
                }
            }
        }

        if disconnected && !completed {
            self.drives_loading = false;
            if let Some(mode) = self.scan_mode.take() {
                self.progress = None;
                self.error = Some(match mode {
                    ScanMode::Directory => {
                        "The folder analysis worker exited unexpectedly.".to_owned()
                    }
                    ScanMode::FileTypes => {
                        "The file-type scan worker exited unexpectedly.".to_owned()
                    }
                });
            } else {
                self.error = Some("The drive-list worker exited unexpectedly.".to_owned());
            }
            completed = true;
        }
        if completed {
            self.receiver = None;
            self.cancellation = CancellationToken::default();
        }
    }

    fn clear_results(&mut self) {
        self.root = None;
        self.breadcrumb.clear();
        self.treemap_path.clear();
        self.treemap_language = None;
        self.treemap_theme = None;
        self.treemap_items.clear();
        self.file_types.clear();
        self.file_types_loaded = false;
        self.error = None;
        self.notice = None;
    }
}

fn localized_disk_analyzer_message(language: crate::language::Language, message: &str) -> String {
    let key = match message {
        "No system drive is available; select a drive before analyzing." => {
            "disk_analyzer_error_no_system_drive"
        }
        "Folder scan cancelled." => "disk_analyzer_folder_scan_cancelled",
        "File-type scan cancelled." => "disk_analyzer_file_type_scan_cancelled",
        "The folder analysis worker exited unexpectedly." => "disk_analyzer_error_folder_worker",
        "The file-type scan worker exited unexpectedly." => "disk_analyzer_error_file_type_worker",
        "The drive-list worker exited unexpectedly." => "disk_analyzer_error_drive_worker",
        _ => return message.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

impl Drop for KuduDiskAnalyzerPanel {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

enum FolderAction {
    None,
    GoTo(usize),
    Drill(String),
}

fn render_folder_contents(
    ui: &mut egui::Ui,
    root: &KuduDiskNode,
    breadcrumb: &[String],
    treemap_items: &[TreemapItem],
    theme: ThemeMode,
    language: crate::language::Language,
) -> FolderAction {
    let mut path_nodes = vec![root];
    for path in breadcrumb.iter().skip(1) {
        let Some(child) = path_nodes
            .last()
            .and_then(|node| node.children.iter().find(|child| child.path == *path))
        else {
            break;
        };
        path_nodes.push(child);
    }
    let Some(node) = path_nodes.last().copied() else {
        return FolderAction::None;
    };

    let mut go_to = None;
    ui.horizontal_wrapped(|ui| {
        for (index, crumb) in path_nodes.iter().enumerate() {
            if index > 0 {
                ui.label("›");
            }
            if ui.link(&crumb.name).clicked() {
                go_to = Some(index);
            }
        }
    });
    if let Some(index) = go_to {
        return FolderAction::GoTo(index);
    }

    ui.label(disk_analyzer_text(
        language,
        "disk_analyzer_folder_summary",
        &[
            ("size", format_bytes(node.size_bytes)),
            ("count", node.children.len().to_string()),
        ],
    ));

    if !treemap_items.is_empty() {
        ui.add_space(8.0);
        render_treemap(ui, treemap_items, theme, language);
    }

    if node.children.is_empty() {
        ui.label(crate::language::text(
            language,
            "disk_analyzer_no_folder_items",
        ));
        return FolderAction::None;
    }

    ui.horizontal(|ui| {
        ui.strong(crate::language::text(language, "disk_analyzer_name"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.strong(crate::language::text(language, "disk_analyzer_size_usage"));
        });
    });
    ui.separator();
    let mut drill = None;
    let row_height = ui.text_style_height(&egui::TextStyle::Body);
    egui::ScrollArea::vertical().max_height(310.0).show_rows(
        ui,
        row_height,
        node.children.len(),
        |ui, rows| {
            for index in rows {
                let child = &node.children[index];
                let percent = if node.size_bytes == 0 {
                    0.0
                } else {
                    child.size_bytes as f32 / node.size_bytes as f32 * 100.0
                };
                ui.horizontal(|ui| {
                    let icon = if child.is_directory { "📁" } else { "📄" };
                    let label = format!("{icon} {}", child.name);
                    let can_drill = child.is_directory && !child.children.is_empty();
                    if can_drill {
                        if ui.link(label).clicked() {
                            drill = Some(child.path.clone());
                        }
                    } else {
                        ui.label(label);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{:.1}%", percent));
                        ui.add(
                            egui::ProgressBar::new((percent / 100.0).clamp(0.0, 1.0))
                                .desired_width(100.0),
                        );
                        ui.label(format_bytes(child.size_bytes));
                    });
                });
            }
        },
    );

    drill.map(FolderAction::Drill).unwrap_or(FolderAction::None)
}

fn render_file_type_contents(
    ui: &mut egui::Ui,
    file_types: &[KuduDiskFileType],
    theme: ThemeMode,
    language: crate::language::Language,
) {
    let total_bytes = file_types
        .iter()
        .fold(0u64, |sum, item| sum.saturating_add(item.total_bytes));

    ui.horizontal_wrapped(|ui| {
        summary_card(
            ui,
            theme,
            crate::language::text(language, "disk_analyzer_scanned_size"),
            &format_bytes(total_bytes),
        );
        summary_card(
            ui,
            theme,
            crate::language::text(language, "disk_analyzer_file_types"),
            &file_types.len().to_string(),
        );
        summary_card(
            ui,
            theme,
            crate::language::text(language, "disk_analyzer_largest_file_type"),
            file_types
                .first()
                .map(|item| item.extension.as_str())
                .unwrap_or("-"),
        );
    });

    let items = file_types
        .iter()
        .take(30)
        .enumerate()
        .map(|(index, item)| TreemapItem {
            name: item.extension.clone(),
            size_bytes: item.total_bytes,
            color: TREEMAP_COLORS[index % TREEMAP_COLORS.len()],
        })
        .collect::<Vec<_>>();
    if !items.is_empty() {
        ui.add_space(8.0);
        render_treemap(ui, &items, theme, language);
    }

    ui.horizontal(|ui| {
        ui.strong(crate::language::text(language, "disk_analyzer_extension"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.strong(crate::language::text(
                language,
                "disk_analyzer_files_size_share",
            ));
        });
    });
    ui.separator();
    let row_height = ui.text_style_height(&egui::TextStyle::Body);
    egui::ScrollArea::vertical().max_height(360.0).show_rows(
        ui,
        row_height,
        file_types.len(),
        |ui, rows| {
            for index in rows {
                let item = &file_types[index];
                let percent = if total_bytes == 0 {
                    0.0
                } else {
                    item.total_bytes as f32 / total_bytes as f32 * 100.0
                };
                ui.horizontal(|ui| {
                    ui.colored_label(TREEMAP_COLORS[index % TREEMAP_COLORS.len()], "●");
                    ui.label(RichText::new(&item.extension).monospace());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{percent:.1}%"));
                        ui.add(
                            egui::ProgressBar::new((percent / 100.0).clamp(0.0, 1.0))
                                .desired_width(100.0),
                        );
                        ui.label(format_bytes(item.total_bytes));
                        ui.label(item.file_count.to_string());
                    });
                });
            }
        },
    );
}

fn folder_treemap_items(
    root: &KuduDiskNode,
    breadcrumb: &[String],
    theme: ThemeMode,
    language: crate::language::Language,
) -> Vec<TreemapItem> {
    let mut node = root;
    for path in breadcrumb.iter().skip(1) {
        let Some(child) = node.children.iter().find(|child| child.path == *path) else {
            return Vec::new();
        };
        node = child;
    }
    let children = &node.children;
    let total = node.size_bytes;
    if total == 0 {
        return Vec::new();
    }
    let threshold = total as f64 * 0.015;
    let mut items = Vec::new();
    let mut small_bytes = 0u64;
    let mut small_count = 0usize;
    for (index, child) in children.iter().enumerate() {
        if child.size_bytes == 0 {
            continue;
        }
        if child.size_bytes as f64 >= threshold {
            items.push(TreemapItem {
                name: child.name.clone(),
                size_bytes: child.size_bytes,
                color: TREEMAP_COLORS[index % TREEMAP_COLORS.len()],
            });
        } else {
            small_bytes = small_bytes.saturating_add(child.size_bytes);
            small_count += 1;
        }
    }
    if small_count > 0 {
        items.push(TreemapItem {
            name: disk_analyzer_text(
                language,
                "disk_analyzer_other_items",
                &[("count", small_count.to_string())],
            ),
            size_bytes: small_bytes,
            color: app_material::palette(theme).text_secondary,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.size_bytes));
    items
}

fn summary_card(ui: &mut egui::Ui, theme: ThemeMode, title: &str, value: &str) {
    let colors = app_material::palette(theme);
    crate::material_card(ui, theme, |ui| {
        ui.label(RichText::new(title).small().color(colors.text_secondary));
        ui.strong(value);
    });
}

#[derive(Clone)]
struct TreemapItem {
    name: String,
    size_bytes: u64,
    color: Color32,
}

#[derive(Clone)]
struct TreemapRect {
    name: String,
    size_bytes: u64,
    rect: egui::Rect,
    color: Color32,
}

fn render_treemap(
    ui: &mut egui::Ui,
    items: &[TreemapItem],
    theme: ThemeMode,
    language: crate::language::Language,
) {
    let colors = app_material::palette(theme);
    let desired_size = egui::vec2(ui.available_width().max(120.0), 230.0);
    let (rect, _) = ui.allocate_exact_size(desired_size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, egui::CornerRadius::same(8), colors.surface_container);
    let rectangles = layout_treemap(items, rect, colors.text_secondary, language);
    for item in rectangles {
        painter.rect_filled(item.rect, egui::CornerRadius::same(4), item.color);
        painter.rect_stroke(
            item.rect,
            egui::CornerRadius::same(4),
            Stroke::new(1.0_f32, colors.surface),
            egui::StrokeKind::Inside,
        );
        if item.rect.width() > 62.0 && item.rect.height() > 24.0 {
            painter.text(
                item.rect.left_top() + egui::vec2(6.0, 5.0),
                Align2::LEFT_TOP,
                item.name,
                FontId::proportional(12.0),
                Color32::WHITE,
            );
        }
        if item.rect.width() > 90.0 && item.rect.height() > 42.0 {
            painter.text(
                item.rect.left_bottom() - egui::vec2(-6.0, 5.0),
                Align2::LEFT_BOTTOM,
                format_bytes(item.size_bytes),
                FontId::proportional(10.0),
                Color32::from_rgb(255, 245, 225),
            );
        }
    }
}

fn layout_treemap(
    items: &[TreemapItem],
    bounds: egui::Rect,
    small_item_color: Color32,
    language: crate::language::Language,
) -> Vec<TreemapRect> {
    let mut items = items
        .iter()
        .filter(|item| item.size_bytes > 0)
        .cloned()
        .collect::<Vec<_>>();
    let total = items
        .iter()
        .fold(0u64, |sum, item| sum.saturating_add(item.size_bytes));
    if total == 0 || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return Vec::new();
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.size_bytes));
    let threshold = total as f64 * 0.015;
    let mut grouped = Vec::new();
    let mut small_size = 0u64;
    let mut small_count = 0usize;
    for item in items {
        if item.size_bytes as f64 >= threshold {
            grouped.push(item);
        } else {
            small_size = small_size.saturating_add(item.size_bytes);
            small_count += 1;
        }
    }
    if small_count > 0 {
        grouped.push(TreemapItem {
            name: disk_analyzer_text(
                language,
                "disk_analyzer_other_items",
                &[("count", small_count.to_string())],
            ),
            size_bytes: small_size,
            color: small_item_color,
        });
    }
    grouped.sort_by_key(|item| std::cmp::Reverse(item.size_bytes));
    let mut result = Vec::new();
    squarify(&grouped, bounds, &mut result, small_item_color, language);
    result
}

fn squarify(
    items: &[TreemapItem],
    bounds: egui::Rect,
    output: &mut Vec<TreemapRect>,
    small_item_color: Color32,
    language: crate::language::Language,
) {
    if items.is_empty() || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return;
    }
    if items.len() == 1 {
        let item = &items[0];
        output.push(TreemapRect {
            name: item.name.clone(),
            size_bytes: item.size_bytes,
            rect: bounds,
            color: item.color,
        });
        return;
    }
    let total = items
        .iter()
        .fold(0f64, |sum, item| sum + item.size_bytes as f64);
    if total <= 0.0 {
        return;
    }
    let horizontal = bounds.width() >= bounds.height();
    let side = (if horizontal {
        bounds.height()
    } else {
        bounds.width()
    }) as f64;
    let extent = (if horizontal {
        bounds.width()
    } else {
        bounds.height()
    }) as f64;
    let mut row_sum = 0.0;
    let mut best_index = 0;
    let mut best_worst = f64::INFINITY;
    for (index, item) in items.iter().enumerate() {
        row_sum += item.size_bytes as f64;
        let row_length = extent * row_sum / total;
        let mut worst = 0.0f64;
        for row_item in &items[..=index] {
            let item_length = side * row_item.size_bytes as f64 / row_sum;
            if item_length <= 0.0 {
                worst = f64::INFINITY;
                break;
            }
            worst = worst.max((row_length / item_length).max(item_length / row_length));
        }
        if worst <= best_worst {
            best_worst = worst;
            best_index = index;
        } else {
            break;
        }
    }
    let row = &items[..=best_index];
    let remaining = &items[best_index + 1..];
    let row_total = row
        .iter()
        .fold(0f64, |sum, item| sum + item.size_bytes as f64);
    let fraction = (row_total / total) as f32;
    if horizontal {
        let row_width = bounds.width() * fraction;
        let mut y = bounds.top();
        for item in row {
            let height = bounds.height() * (item.size_bytes as f64 / row_total) as f32;
            let rect = egui::Rect::from_min_size(
                egui::pos2(bounds.left(), y),
                egui::vec2(row_width, height),
            );
            output.push(TreemapRect {
                name: item.name.clone(),
                size_bytes: item.size_bytes,
                rect,
                color: item.color,
            });
            y += height;
        }
        let rest = egui::Rect::from_min_max(
            egui::pos2(bounds.left() + row_width, bounds.top()),
            bounds.right_bottom(),
        );
        squarify(remaining, rest, output, small_item_color, language);
    } else {
        let row_height = bounds.height() * fraction;
        let mut x = bounds.left();
        for item in row {
            let width = bounds.width() * (item.size_bytes as f64 / row_total) as f32;
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, bounds.top()),
                egui::vec2(width, row_height),
            );
            output.push(TreemapRect {
                name: item.name.clone(),
                size_bytes: item.size_bytes,
                rect,
                color: item.color,
            });
            x += width;
        }
        let rest = egui::Rect::from_min_max(
            egui::pos2(bounds.left(), bounds.top() + row_height),
            bounds.right_bottom(),
        );
        squarify(remaining, rest, output, small_item_color, language);
    }
}

fn drive_summary(drive: &KuduDiskDrive, language: crate::language::Language) -> String {
    disk_analyzer_text(
        language,
        "disk_analyzer_drive_summary",
        &[
            ("root", drive.root.clone()),
            ("label", drive.label.clone()),
            (
                "used",
                format!("{:.1}", drive.used_bytes as f64 / 1_073_741_824.0),
            ),
            (
                "total",
                format!("{:.1}", drive.total_bytes as f64 / 1_073_741_824.0),
            ),
        ],
    )
}

fn disk_analyzer_text(
    language: crate::language::Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let template = crate::language::text(language, key);
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rendered.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else {
            rendered.push_str(rest);
            return rendered;
        };
        let name = &rest[1..close];
        if let Some((_, replacement)) = values.iter().find(|(candidate, _)| *candidate == name) {
            rendered.push_str(replacement);
        } else {
            rendered.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    rendered.push_str(rest);
    rendered
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
