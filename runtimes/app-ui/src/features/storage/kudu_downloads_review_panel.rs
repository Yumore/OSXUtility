use app_core::cancellation::CancellationToken;
use app_core::downloads_review::{
    DownloadEntry, DownloadKind, DownloadsReviewProvider, DownloadsScanResult,
    DownloadsTrashResult, DOWNLOADS_TRASH_CONFIRMATION,
};
use crate::responsive_layout;
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PAGE_SIZE: usize = 50;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum KindFilter {
    #[default]
    All,
    Installer,
    Archive,
    DiskImage,
    Other,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SortOrder {
    Age,
    Name,
    #[default]
    Size,
}

struct ReviewFilters {
    search: String,
    age_days: u32,
    kind: KindFilter,
    sort: SortOrder,
    shown: usize,
}

impl Default for ReviewFilters {
    fn default() -> Self {
        Self {
            search: String::new(),
            age_days: 30,
            kind: KindFilter::All,
            sort: SortOrder::Size,
            shown: PAGE_SIZE,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveOperation {
    Scan,
    Trash,
    Reveal,
}

enum WorkerMessage {
    Scan(Result<DownloadsScanResult, String>),
    Trash(Result<DownloadsTrashResult, String>),
    Reveal(Result<(), String>),
}

enum ReviewAction {
    None,
    Trash,
    Reveal(String),
}

/// Downloads review UI with scan cancellation and identity-checked trash requests.
pub struct KuduDownloadsReviewPanel {
    provider: Arc<dyn DownloadsReviewProvider>,
    filters: ReviewFilters,
    result: Option<DownloadsScanResult>,
    selected: BTreeSet<String>,
    confirmation: String,
    confirmed: bool,
    trash_result: Option<DownloadsTrashResult>,
    error: Option<String>,
    notice: Option<String>,
    active_operation: Option<ActiveOperation>,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    log_messages: Vec<String>,
}

impl KuduDownloadsReviewPanel {
    pub fn new(provider: Arc<dyn DownloadsReviewProvider>) -> Self {
        Self {
            provider,
            filters: ReviewFilters::default(),
            result: None,
            selected: BTreeSet::new(),
            confirmation: String::new(),
            confirmed: false,
            trash_result: None,
            error: None,
            notice: None,
            active_operation: None,
            cancellation: CancellationToken::default(),
            receiver: None,
            log_messages: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub fn refresh_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_scan();
        }
    }

    /// Allows the host to preserve entries previously written to the shared activity log.
    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log_messages)
    }

    /// Renders the standalone page while preserving this panel's scan and review state.
    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.show_contents(ui, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.render_header(ui);
        self.render_toolbar(ui, host_busy);
        self.render_feedback(ui);

        if self.result.is_some() {
            let busy = self.is_busy() || host_busy;
            let action = {
                let result = self.result.as_ref().expect("result checked above");
                render_review_results(
                    ui,
                    ReviewResultsState {
                        result,
                        filters: &mut self.filters,
                        selected: &mut self.selected,
                        confirmation: &mut self.confirmation,
                        confirmed: &mut self.confirmed,
                        trash_result: self.trash_result.as_ref(),
                        busy,
                    },
                )
            };
            match action {
                ReviewAction::None => {}
                ReviewAction::Trash if !host_busy => self.start_trash(),
                ReviewAction::Reveal(id) if !host_busy => self.start_reveal(id),
                ReviewAction::Trash | ReviewAction::Reveal(_) => {}
            }
        } else {
            self.render_empty_state(ui);
        }
    }

    /// Hosts may poll this even when the downloads page is temporarily not visible.
    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn render_header(&self, ui: &mut egui::Ui) {
        ui.label("检查下载目录中的普通文件，筛选并复核后可将所选文件移入 Windows 回收站。");
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.label(
                RichText::new("安全范围")
                    .strong()
                    .color(crate::material::primary()),
            );
            ui.label("仅扫描已配置下载目录的顶层文件；临时下载、目录、重解析点和硬链接会跳过。回收前会复核扫描会话与文件身份，并先在下载目录内原子暂存，再移入 Windows 回收站。")
        });
    }

    fn render_toolbar(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.is_busy() && !host_busy,
                    egui::Button::new("扫描下载目录"),
                )
                .clicked()
            {
                self.start_scan();
            }
            if self.active_operation == Some(ActiveOperation::Scan)
                && ui.button("停止扫描").clicked()
            {
                self.cancellation.cancel();
                self.notice = None;
                self.log_messages
                    .push("已请求停止下载目录扫描。".to_owned());
            }
        });
    }

    fn render_feedback(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = self.error.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(crate::material::error(), error);
                if ui.small_button("关闭").clicked() {
                    self.error = None;
                }
            });
        }
        if let Some(notice) = &self.notice {
            ui.label(RichText::new(notice).color(crate::material::text_secondary()));
        }
    }

    fn render_empty_state(&self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.vertical_centered(|ui| {
            ui.add_space(22.0);
            ui.label(
                RichText::new("⇩")
                    .size(36.0)
                    .color(crate::material::primary()),
            );
            let (title, description) = (
                "开始审查下载目录",
                "扫描完成后，可以按文件名、类型和文件年龄筛选。",
            );
            ui.heading(title);
            ui.label(description);
            ui.add_space(22.0);
        });
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.scan(&cancellation);
            let _ = sender.send(WorkerMessage::Scan(result));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Scan);
        self.filters.shown = PAGE_SIZE;
        self.result = None;
        self.selected.clear();
        self.confirmation.clear();
        self.confirmed = false;
        self.trash_result = None;
        self.error = None;
        self.notice = None;
        self.log_messages
            .push("开始扫描 Kudu 下载目录审查候选。".to_owned());
    }

    fn start_trash(&mut self) {
        if self.is_busy()
            || !self.confirmed
            || self.confirmation != DOWNLOADS_TRASH_CONFIRMATION
            || self.selected.is_empty()
        {
            return;
        }
        let Some(result) = self.result.as_ref() else {
            return;
        };
        let provider = Arc::clone(&self.provider);
        let scan_id = result.scan_id.clone();
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        let confirmation = self.confirmation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Trash(provider.trash_selected(
                &scan_id,
                &ids,
                &confirmation,
            )));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Trash);
        self.error = None;
        self.notice = None;
    }

    fn start_reveal(&mut self, id: String) {
        if self.is_busy() {
            return;
        }
        let Some(scan_id) = self.result.as_ref().map(|result| result.scan_id.clone()) else {
            return;
        };
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Reveal(provider.reveal(&scan_id, &id)));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Reveal);
        self.error = None;
        self.notice = None;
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
                WorkerMessage::Scan(Ok(result)) => {
                    self.log_messages.push(format!(
                        "Kudu 下载目录扫描完成：{} 项，跳过 {} 项。",
                        result.files.len(),
                        result.skipped
                    ));
                    self.result = Some(result);
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Scan(Err(error)) => {
                    if error == "下载目录扫描已取消。" {
                        self.notice = Some("下载目录扫描已取消。".to_owned());
                        self.log_messages.push("下载目录扫描已取消。".to_owned());
                    } else {
                        self.error = Some(error.clone());
                        self.log_messages.push(format!("下载目录扫描失败：{error}"));
                    }
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Trash(Ok(result)) => {
                    self.selected.clear();
                    self.confirmation.clear();
                    self.confirmed = false;
                    if let Some(scan) = self.result.as_mut() {
                        let trashed = result.trashed_ids.iter().collect::<BTreeSet<_>>();
                        scan.files.retain(|file| !trashed.contains(&file.id));
                    }
                    self.notice = None;
                    self.log_messages.push(format!(
                        "下载目录回收完成：{} 项移入回收站，{} 项跳过。",
                        result.trashed_ids.len(),
                        result.skipped_ids.len()
                    ));
                    self.trash_result = Some(result);
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Trash(Err(error)) => {
                    self.error = Some(error.clone());
                    self.log_messages.push(format!("下载文件回收失败：{error}"));
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Reveal(Ok(())) => {
                    self.notice = Some("已打开所选文件的位置。".to_owned());
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Reveal(Err(error)) => {
                    self.error = Some(error.clone());
                    self.log_messages
                        .push(format!("打开下载文件位置失败：{error}"));
                    self.active_operation = None;
                    completed = true;
                }
            }
        }

        if disconnected && !completed {
            let error = match self.active_operation.take() {
                Some(ActiveOperation::Scan) => "下载目录扫描任务意外退出。",
                Some(ActiveOperation::Trash) => "下载文件回收任务意外退出。",
                Some(ActiveOperation::Reveal) => "打开下载文件位置任务意外退出。",
                None => "下载目录审查任务意外退出。",
            };
            self.error = Some(error.to_owned());
            completed = true;
        }
        if completed {
            self.receiver = None;
            self.cancellation = CancellationToken::default();
        }
    }
}

impl Drop for KuduDownloadsReviewPanel {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

struct ReviewResultsState<'a> {
    result: &'a DownloadsScanResult,
    filters: &'a mut ReviewFilters,
    selected: &'a mut BTreeSet<String>,
    confirmation: &'a mut String,
    confirmed: &'a mut bool,
    trash_result: Option<&'a DownloadsTrashResult>,
    busy: bool,
}

fn render_review_results(ui: &mut egui::Ui, state: ReviewResultsState<'_>) -> ReviewAction {
    let ReviewResultsState {
        result,
        filters,
        selected,
        confirmation,
        confirmed,
        trash_result,
        busy,
    } = state;

    ui.label(format!("下载目录：{}", result.directory));
    if result.limited {
        ui.colored_label(
            crate::material::warning(),
            "扫描达到 10,000 项或 30 秒上限；只显示已扫描的顶层文件。",
        );
    }

    let mut filters_changed = false;
    responsive_layout::field_row(ui, |ui| {
        responsive_layout::field_group(ui, "搜索文件名", 170.0, |ui, width| {
            filters_changed |= ui
                .add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut filters.search)
                        .desired_width(width.min(220.0))
                        .hint_text("输入文件名"),
                )
                .changed();
        });

        responsive_layout::field_group(ui, "文件类型", 100.0, |ui, width| {
            ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_source("downloads_review_kind")
                .width(width.min(140.0))
                .selected_text(kind_filter_label(filters.kind))
                .show_ui(ui, |ui| {
                    for filter in [
                        KindFilter::All,
                        KindFilter::Installer,
                        KindFilter::Archive,
                        KindFilter::DiskImage,
                        KindFilter::Other,
                    ] {
                        filters_changed |= ui
                            .selectable_value(&mut filters.kind, filter, kind_filter_label(filter))
                            .changed();
                    }
                });
            });
        });

        responsive_layout::field_group(ui, "文件年龄", 100.0, |ui, width| {
            ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_source("downloads_review_age")
                .width(width.min(150.0))
                .selected_text(age_filter_label(filters.age_days))
                .show_ui(ui, |ui| {
                    for (days, label) in [
                        (0, "不限"),
                        (30, "30 天以上"),
                        (90, "90 天以上"),
                        (180, "180 天以上"),
                        (365, "365 天以上"),
                    ] {
                        filters_changed |= ui
                            .selectable_value(&mut filters.age_days, days, label)
                            .changed();
                    }
                });
            });
        });

        responsive_layout::field_group(ui, "排序", 100.0, |ui, width| {
            ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_source("downloads_review_sort")
                .width(width.min(140.0))
                .selected_text(sort_order_label(filters.sort))
                .show_ui(ui, |ui| {
                    for order in [SortOrder::Size, SortOrder::Age, SortOrder::Name] {
                        filters_changed |= ui
                            .selectable_value(&mut filters.sort, order, sort_order_label(order))
                            .changed();
                    }
                });
            });
        });
    });

    if filters_changed {
        selected.clear();
        confirmation.clear();
        *confirmed = false;
        filters.shown = PAGE_SIZE;
    }

    let files = filter_downloads(result, filters, current_time_ms());
    let selected_size = result
        .files
        .iter()
        .filter(|file| selected.contains(&file.id))
        .fold(0u64, |sum, file| sum.saturating_add(file.size));
    let visible_bytes = files
        .iter()
        .fold(0u64, |sum, file| sum.saturating_add(file.size));

    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "筛选显示 {} / {} 项 · 当前列表 {} · 已选 {} 项，共 {:.2} MB · 扫描跳过 {} 项",
            files.len(),
            result.files.len(),
            format_bytes(visible_bytes),
            selected.len(),
            selected_size as f64 / 1_048_576.0,
            result.skipped
        ));
        if ui
            .add_enabled(
                !busy && !files.is_empty(),
                egui::Button::new("选择当前筛选结果"),
            )
            .clicked()
        {
            *selected = files.iter().map(|file| file.id.clone()).collect();
            confirmation.clear();
            *confirmed = false;
        }
    });

    if files.is_empty() {
        ui.label(if result.files.is_empty() {
            "下载目录中没有可审查的普通文件。"
        } else {
            "没有匹配的文件；调整搜索或筛选条件后重试。"
        });
    } else {
        let visible_count = files.len().min(filters.shown);
        let row_height = ui.text_style_height(&egui::TextStyle::Body);
        let mut reveal = None;
        egui::ScrollArea::vertical().max_height(320.0).show_rows(
            ui,
            row_height,
            visible_count,
            |ui, rows| {
                for index in rows {
                    let file = files[index];
                    let mut is_selected = selected.contains(&file.id);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Checkbox::new(
                                    &mut is_selected,
                                    format!(
                                        "{} · {} · {:.2} MB",
                                        file.name,
                                        kind_label(file.kind),
                                        file.size as f64 / 1_048_576.0
                                    ),
                                ),
                            )
                            .changed()
                        {
                            if is_selected {
                                selected.insert(file.id.clone());
                            } else {
                                selected.remove(&file.id);
                            }
                            confirmation.clear();
                            *confirmed = false;
                        }
                        if ui
                            .add_enabled(!busy, egui::Button::new("打开位置"))
                            .clicked()
                        {
                            reveal = Some(file.id.clone());
                        }
                    });
                }
            },
        );
        if let Some(id) = reveal {
            return ReviewAction::Reveal(id);
        }
        if visible_count < files.len()
            && ui
                .add_enabled(!busy, egui::Button::new("显示后续 50 项"))
                .clicked()
        {
            filters.shown = filters.shown.saturating_add(PAGE_SIZE);
        }
    }

    if !selected.is_empty() {
        ui.separator();
        if ui
            .add_enabled(!busy, egui::Button::new("清除所选"))
            .clicked()
        {
            selected.clear();
            confirmation.clear();
            *confirmed = false;
        }
        ui.colored_label(
            crate::material::warning(),
            "所选文件将移入 Windows 回收站，可从回收站还原；如果回收站操作失败，程序会尝试恢复原文件名，并报告保留在暂存目录中的文件。",
        );
        ui.add_enabled_ui(!busy, |ui| {
            ui.checkbox(confirmed, "我确认将所选下载文件移入回收站");
        });
        let mut trash_clicked = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("输入 {DOWNLOADS_TRASH_CONFIRMATION}"));
            ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(confirmation).desired_width(250.0),
            );
            if ui
                .add_enabled(
                    !busy && *confirmed && confirmation.as_str() == DOWNLOADS_TRASH_CONFIRMATION,
                    egui::Button::new("移入回收站"),
                )
                .clicked()
            {
                trash_clicked = true;
            }
        });
        if trash_clicked {
            return ReviewAction::Trash;
        }
    }

    if let Some(result) = trash_result {
        ui.separator();
        ui.label(format!(
            "回收站结果：{} 项已移入；{} 项跳过。",
            result.trashed_ids.len(),
            result.skipped_ids.len()
        ));
        if !result.recovery_paths.is_empty() {
            ui.colored_label(
                crate::material::warning(),
                "以下暂存文件需要手动复核或恢复：",
            );
            for path in &result.recovery_paths {
                ui.label(RichText::new(path).monospace());
            }
        }
    }

    ReviewAction::None
}

fn filter_downloads<'a>(
    result: &'a DownloadsScanResult,
    filters: &ReviewFilters,
    now_ms: u64,
) -> Vec<&'a DownloadEntry> {
    let query = filters.search.trim().to_lowercase();
    let cutoff = now_ms.saturating_sub(u64::from(filters.age_days).saturating_mul(86_400_000));
    let mut files = result
        .files
        .iter()
        .filter(|file| {
            (query.is_empty() || file.name.to_lowercase().contains(&query))
                && (filters.kind == KindFilter::All || kind_matches(file.kind, filters.kind))
                && (filters.age_days == 0 || file.modified_unix_ms <= cutoff)
        })
        .collect::<Vec<_>>();
    match filters.sort {
        SortOrder::Age => files.sort_by_key(|file| file.modified_unix_ms),
        SortOrder::Name => files.sort_by_cached_key(|file| file.name.to_lowercase()),
        SortOrder::Size => files.sort_by_key(|file| std::cmp::Reverse(file.size)),
    }
    files
}

fn kind_matches(kind: DownloadKind, filter: KindFilter) -> bool {
    matches!(
        (kind, filter),
        (DownloadKind::Installer, KindFilter::Installer)
            | (DownloadKind::Archive, KindFilter::Archive)
            | (DownloadKind::DiskImage, KindFilter::DiskImage)
            | (DownloadKind::Other, KindFilter::Other)
    )
}

fn kind_filter_label(filter: KindFilter) -> &'static str {
    match filter {
        KindFilter::All => "全部类型",
        KindFilter::Installer => "安装程序",
        KindFilter::Archive => "压缩包",
        KindFilter::DiskImage => "磁盘映像",
        KindFilter::Other => "其他",
    }
}

fn kind_label(kind: DownloadKind) -> &'static str {
    match kind {
        DownloadKind::Installer => "安装程序",
        DownloadKind::Archive => "压缩包",
        DownloadKind::DiskImage => "磁盘映像",
        DownloadKind::Other => "其他",
    }
}

fn age_filter_label(days: u32) -> &'static str {
    match days {
        0 => "不限",
        30 => "30 天以上",
        90 => "90 天以上",
        180 => "180 天以上",
        _ => "365 天以上",
    }
}

fn sort_order_label(order: SortOrder) -> &'static str {
    match order {
        SortOrder::Age => "最早修改",
        SortOrder::Name => "名称",
        SortOrder::Size => "最大文件",
    }
}

fn current_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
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

#[cfg(test)]
mod tests {
    use super::{filter_downloads, DownloadEntry, KindFilter, ReviewFilters, SortOrder};
    use app_core::downloads_review::{DownloadKind, DownloadsScanResult};

    fn fixture() -> DownloadsScanResult {
        DownloadsScanResult {
            scan_id: "scan-1".to_owned(),
            directory: "C:\\Users\\user\\Downloads".to_owned(),
            files: vec![
                DownloadEntry {
                    id: "a".to_owned(),
                    name: "setup.exe".to_owned(),
                    size: 100,
                    modified_unix_ms: 1_000,
                    kind: DownloadKind::Installer,
                },
                DownloadEntry {
                    id: "b".to_owned(),
                    name: "Archive.zip".to_owned(),
                    size: 300,
                    modified_unix_ms: 500,
                    kind: DownloadKind::Archive,
                },
                DownloadEntry {
                    id: "c".to_owned(),
                    name: "guide.pdf".to_owned(),
                    size: 200,
                    modified_unix_ms: 2_000,
                    kind: DownloadKind::Other,
                },
            ],
            skipped: 0,
            limited: false,
        }
    }

    #[test]
    fn filters_by_name_kind_and_age_then_sorts_by_requested_field() {
        let result = fixture();
        let filters = ReviewFilters {
            search: "ARCH".to_owned(),
            age_days: 0,
            kind: KindFilter::Archive,
            sort: SortOrder::Size,
            shown: 50,
        };
        let files = filter_downloads(&result, &filters, 100_000);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].id, "b");

        let filters = ReviewFilters {
            search: String::new(),
            age_days: 0,
            kind: KindFilter::All,
            sort: SortOrder::Age,
            shown: 50,
        };
        let files = filter_downloads(&result, &filters, 100_000);
        assert_eq!(
            files
                .iter()
                .map(|file| file.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "a", "c"]
        );

        let filters = ReviewFilters {
            sort: SortOrder::Size,
            ..filters
        };
        let files = filter_downloads(&result, &filters, 100_000);
        assert_eq!(
            files
                .iter()
                .map(|file| file.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "c", "a"]
        );
    }

    #[test]
    fn age_filter_uses_a_saturating_unix_millisecond_cutoff() {
        let result = fixture();
        let filters = ReviewFilters {
            age_days: 30,
            ..ReviewFilters::default()
        };
        assert!(filter_downloads(&result, &filters, 1_000_000).is_empty());
        assert_eq!(filter_downloads(&result, &filters, 3_000_000_000).len(), 3);
    }
}
