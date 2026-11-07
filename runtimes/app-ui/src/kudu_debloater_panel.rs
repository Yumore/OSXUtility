use app_core::cancellation::CancellationToken;
use app_core::kudu_debloater::{
    KuduBloatwareCandidate, KuduBloatwareProgress, KuduBloatwareProgressStatus,
    KuduBloatwareRemovalRequest, KuduDebloaterProvider, REMOVE_CONFIRMATION_PHRASE,
    REMOVE_PROVISIONED_CONFIRMATION_PHRASE,
};
use app_core::kudu_history::{HistoryCategory, HistoryEntryType, ScanHistoryEntry};
use app_core::win11_debloat::{Win11DebloatAppRemovalResult, Win11DebloatAppRemovalStatus};
use crate::responsive_layout;
use eframe::egui::{self, Align2, Color32, RichText, Vec2};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Instant;

enum WorkerMessage {
    ScanFinished(Result<Vec<KuduBloatwareCandidate>, String>),
    Progress(KuduBloatwareProgress),
    RemoveFinished {
        result: Result<Vec<Win11DebloatAppRemovalResult>, String>,
        history_result: Option<Result<(), String>>,
    },
}

pub(crate) type HistoryRecorder = Arc<dyn Fn(ScanHistoryEntry) -> Result<(), String> + Send + Sync>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CategoryFilter {
    All,
    Microsoft,
    Oem,
    Gaming,
    Media,
    Communication,
    Utility,
}

impl CategoryFilter {
    const ALL: [Self; 7] = [
        Self::All,
        Self::Microsoft,
        Self::Oem,
        Self::Gaming,
        Self::Media,
        Self::Communication,
        Self::Utility,
    ];

    fn category(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Microsoft => Some("microsoft"),
            Self::Oem => Some("oem"),
            Self::Gaming => Some("gaming"),
            Self::Media => Some("media"),
            Self::Communication => Some("communication"),
            Self::Utility => Some("utility"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Microsoft => "Microsoft",
            Self::Oem => "OEM",
            Self::Gaming => "游戏",
            Self::Media => "媒体",
            Self::Communication => "通信",
            Self::Utility => "工具",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scanning,
    Removing,
}

pub struct KuduDebloaterPanel {
    provider: Arc<dyn KuduDebloaterProvider>,
    history_recorder: HistoryRecorder,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    operation: Option<Operation>,
    apps: Vec<KuduBloatwareCandidate>,
    selected: BTreeSet<String>,
    filter: CategoryFilter,
    search: String,
    progress: Option<KuduBloatwareProgress>,
    results: Vec<Win11DebloatAppRemovalResult>,
    error: Option<String>,
    has_scanned: bool,
    confirm_open: bool,
    confirm_checked: bool,
    confirmation_phrase: String,
    remove_provisioned: bool,
    provisioned_confirmation_phrase: String,
    cancellation: CancellationToken,
    logs: Vec<String>,
    history_written: bool,
}

impl KuduDebloaterPanel {
    pub fn new(
        provider: Arc<dyn KuduDebloaterProvider>,
        history_recorder: HistoryRecorder,
    ) -> Self {
        Self {
            provider,
            history_recorder,
            receiver: None,
            operation: None,
            apps: Vec::new(),
            selected: BTreeSet::new(),
            filter: CategoryFilter::All,
            search: String::new(),
            progress: None,
            results: Vec::new(),
            error: None,
            has_scanned: false,
            confirm_open: false,
            confirm_checked: false,
            confirmation_phrase: String::new(),
            remove_provisioned: false,
            provisioned_confirmation_phrase: String::new(),
            cancellation: CancellationToken::default(),
            logs: Vec::new(),
            history_written: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        let progress = self.progress.as_ref()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            progress_status_label(progress.status),
            Some(progress.current as u64),
            Some(progress.total as u64),
            progress.package_name.clone(),
        ))
    }

    pub fn request_scan_on_entry(&mut self, context: &egui::Context) {
        if self.operation.is_none() {
            self.has_scanned = false;
            self.start_scan(context);
        }
    }

    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.logs)
    }

    pub fn take_history_written(&mut self) -> bool {
        std::mem::take(&mut self.history_written)
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let mut messages = Vec::new();
        let mut disconnected = false;
        if let Some(receiver) = &self.receiver {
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
        }

        let mut rescan = false;
        let mut finished = false;
        for message in messages {
            match message {
                WorkerMessage::ScanFinished(result) => {
                    finished = true;
                    self.operation = None;
                    self.has_scanned = true;
                    self.selected.clear();
                    match result {
                        Ok(apps) => {
                            self.apps = apps;
                            self.error = None;
                        }
                        Err(error) => {
                            self.apps.clear();
                            self.error = Some(error);
                        }
                    }
                }
                WorkerMessage::Progress(progress) => self.progress = Some(progress),
                WorkerMessage::RemoveFinished {
                    result,
                    history_result,
                } => {
                    finished = true;
                    self.operation = None;
                    self.cancellation = CancellationToken::default();
                    self.remove_provisioned = false;
                    self.provisioned_confirmation_phrase.clear();
                    match history_result {
                        Some(Ok(())) => self.history_written = true,
                        Some(Err(error)) => self.logs.push(format!(
                            "Kudu 预装应用处理已完成，但写入历史记录失败：{error}"
                        )),
                        None => {}
                    }
                    match result {
                        Ok(results) => {
                            let removed = results
                                .iter()
                                .filter(|item| item.status == Win11DebloatAppRemovalStatus::Removed)
                                .count();
                            let failed = results
                                .iter()
                                .filter(|item| {
                                    matches!(
                                        item.status,
                                        Win11DebloatAppRemovalStatus::Failed
                                            | Win11DebloatAppRemovalStatus::Cancelled
                                    )
                                })
                                .count();
                            self.logs.push(format!(
                                "Kudu 预装应用移除完成：已移除 {removed} 项，失败或取消 {failed} 项。"
                            ));
                            self.results = results;
                            self.selected.clear();
                            self.progress = None;
                            self.confirm_open = false;
                            self.confirm_checked = false;
                            self.confirmation_phrase.clear();
                            rescan = removed > 0;
                        }
                        Err(error) => {
                            self.error = Some(error.clone());
                            self.logs.push(format!("Kudu 预装应用移除失败：{error}"));
                            self.progress = None;
                        }
                    }
                }
            }
        }
        if finished {
            self.receiver = None;
        }
        if disconnected {
            self.receiver = None;
            if !finished {
                self.operation = None;
                self.cancellation = CancellationToken::default();
                self.error = Some("Kudu Debloater 后台任务通道意外关闭。".to_owned());
            }
        }
        if rescan {
            self.start_scan(context);
        }
        if self.operation.is_some() {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn start_scan(&mut self, context: &egui::Context) {
        if self.operation.is_some() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scanning);
        self.apps.clear();
        self.selected.clear();
        self.progress = None;
        self.error = None;
        thread::spawn(move || {
            let result = provider.scan();
            let _ = sender.send(WorkerMessage::ScanFinished(result));
            context.request_repaint();
        });
    }

    fn start_remove(&mut self, context: &egui::Context) {
        if self.operation.is_some()
            || self.selected.is_empty()
            || !self.confirm_checked
            || self.confirmation_phrase != REMOVE_CONFIRMATION_PHRASE
            || (self.remove_provisioned
                && self.provisioned_confirmation_phrase != REMOVE_PROVISIONED_CONFIRMATION_PHRASE)
        {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let history_recorder = Arc::clone(&self.history_recorder);
        let scanned_apps = self.apps.clone();
        let total_items_found = self.apps.len();
        let package_names = self.selected.iter().cloned().collect::<Vec<_>>();
        let cancellation = self.cancellation.clone();
        let remove_provisioned = self.remove_provisioned;
        let provisioned_phrase = self.provisioned_confirmation_phrase.clone();
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Removing);
        self.progress = None;
        self.results.clear();
        self.error = None;
        self.confirm_open = false;
        let phrase = self.confirmation_phrase.clone();
        let started_at = Instant::now();
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress_context = context.clone();
            let request = KuduBloatwareRemovalRequest {
                package_names,
                confirmed: true,
                confirmation_phrase: phrase,
                remove_provisioned,
                provisioned_confirmation_phrase: provisioned_phrase,
            };
            let result = provider.remove(&request, &cancellation, &move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
                progress_context.request_repaint();
            });
            let history_result = result.as_ref().ok().map(|results| {
                history_recorder(build_removal_history_entry(
                    &scanned_apps,
                    &request.package_names,
                    total_items_found,
                    results,
                    started_at.elapsed(),
                ))
            });
            let _ = sender.send(WorkerMessage::RemoveFinished {
                result,
                history_result,
            });
            context.request_repaint();
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let context = ui.ctx().clone();
        self.poll(&context);

        ui.add_space(6.0);
        ui.label(
            RichText::new("移除操作不可自动撤销；默认仅处理当前用户的固定目录应用。移除 Windows 映像预配包会影响未来新用户，需单独选择并确认。")
                .color(Color32::from_rgb(166, 91, 27)),
        );
        ui.add_space(12.0);

        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.operation.is_none() && !host_busy, |ui| {
                if ui.button("重新扫描").clicked() {
                    self.results.clear();
                    self.start_scan(&context);
                }
                if ui
                    .add_enabled(
                        !self.selected.is_empty(),
                        egui::Button::new(format!("移除已选 ({})", self.selected.len())),
                    )
                    .clicked()
                {
                    self.confirm_open = true;
                    self.confirm_checked = false;
                    self.confirmation_phrase.clear();
                    self.remove_provisioned = false;
                    self.provisioned_confirmation_phrase.clear();
                }
            });
            if self.operation == Some(Operation::Removing) && ui.button("停止后续移除").clicked()
            {
                self.cancellation.cancel();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!(
                    "已选 {} / {} 项",
                    self.selected.len(),
                    self.apps.len()
                ));
            });
        });

        if let Some(error) = &self.error {
            ui.add_space(8.0);
            ui.colored_label(crate::material::error(), error);
        }
        self.show_results(ui);

        if !self.apps.is_empty() {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                for filter in CategoryFilter::ALL {
                    let count = self
                        .apps
                        .iter()
                        .filter(|candidate| {
                            filter
                                .category()
                                .map_or(true, |category| candidate.category == category)
                        })
                        .count();
                    if count == 0 && filter != CategoryFilter::All {
                        continue;
                    }
                    let label = format!("{} ({count})", filter.label());
                    if ui.selectable_label(self.filter == filter, label).clicked() {
                        self.filter = filter;
                    }
                }
            });
            responsive_layout::field_row(ui, |ui| {
                responsive_layout::field_group(ui, "搜索", 220.0, |ui, width| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .desired_width(width.min(300.0))
                            .hint_text("名称、包名、发布者或说明"),
                    );
                });
            });

            let visible = self.visible_candidates();
            ui.add_enabled_ui(self.operation.is_none(), |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("显示 {} 项候选", visible.len()));
                    if ui.button("全选可见").clicked() {
                        self.selected.extend(
                            visible
                                .iter()
                                .map(|candidate| candidate.package_name.clone()),
                        );
                    }
                    if ui.button("取消全选").clicked() {
                        self.selected.clear();
                    }
                });
            });

            egui::ScrollArea::vertical()
                .id_source("kudu-debloater-candidates")
                .max_height(460.0)
                .show(ui, |ui| {
                    for candidate in visible {
                        let mut selected = self.selected.contains(&candidate.package_name);
                        let mut selection_changed = false;
                        ui.horizontal(|ui| {
                            selection_changed = ui
                                .add_enabled(
                                    self.operation.is_none(),
                                    egui::Checkbox::new(&mut selected, ""),
                                )
                                .changed();
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(&candidate.name);
                                    ui.label(
                                        RichText::new(candidate.category.to_uppercase())
                                            .small()
                                            .color(category_color(&candidate.category)),
                                    );
                                    ui.label(RichText::new(&candidate.publisher).small().weak());
                                });
                                ui.label(RichText::new(&candidate.description).small().weak());
                                ui.label(
                                    RichText::new(&candidate.package_name)
                                        .small()
                                        .monospace()
                                        .weak(),
                                );
                            });
                        });
                        if selection_changed {
                            if selected {
                                self.selected.insert(candidate.package_name);
                            } else {
                                self.selected.remove(&candidate.package_name);
                            }
                        }
                        ui.separator();
                    }
                });
        } else if self.has_scanned && self.operation.is_none() && self.error.is_none() {
            ui.add_space(24.0);
            ui.centered_and_justified(|ui| {
                ui.label("没有发现固定目录中的可移除应用。");
            });
        }

        if self.confirm_open {
            self.show_confirmation(&context, host_busy);
        }
    }

    fn visible_candidates(&self) -> Vec<KuduBloatwareCandidate> {
        let query = self.search.trim().to_lowercase();
        self.apps
            .iter()
            .filter(|candidate| {
                self.filter
                    .category()
                    .map_or(true, |category| candidate.category == category)
            })
            .filter(|candidate| {
                query.is_empty()
                    || candidate.name.to_lowercase().contains(&query)
                    || candidate.package_name.to_lowercase().contains(&query)
                    || candidate.publisher.to_lowercase().contains(&query)
                    || candidate.description.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    fn show_results(&self, ui: &mut egui::Ui) {
        if self.results.is_empty() {
            return;
        }
        let removed = self
            .results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::Removed)
            .count();
        let absent = self
            .results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::AlreadyAbsent)
            .count();
        let failed = self
            .results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    Win11DebloatAppRemovalStatus::Failed | Win11DebloatAppRemovalStatus::Cancelled
                )
            })
            .count();
        let provisioned_failed = self
            .results
            .iter()
            .filter(|result| result.message.contains("Windows 映像预配包未能全部移除"))
            .count();
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.label(format!(
                "当前用户移除结果：成功 {removed}，已不存在 {absent}，失败/取消 {failed}；映像预配包失败 {provisioned_failed}"
            ));
            egui::CollapsingHeader::new("查看逐项结果")
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_source("kudu-debloater-results")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            for result in &self.results {
                                ui.label(format!(
                                    "{} · {}：{}",
                                    result.status.as_str(),
                                    result.app_id,
                                    result.message
                                ));
                            }
                        });
                });
        });
    }

    fn show_confirmation(&mut self, context: &egui::Context, host_busy: bool) {
        egui::Window::new("确认移除预装应用")
            .id(egui::Id::new("kudu-debloater-confirmation"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(format!(
                    "即将移除 {} 个当前用户 AppX 包。此操作不可自动撤销。",
                    self.selected.len()
                ));
                ui.label("默认不会更改 Windows 映像预配包；未来新用户仍可能获得这些应用。");
                ui.add_space(8.0);
                ui.checkbox(&mut self.confirm_checked, "我已核对所选应用并了解移除后果");
                ui.label(format!("输入 {REMOVE_CONFIRMATION_PHRASE} 继续："));
                ui.text_edit_singleline(&mut self.confirmation_phrase);
                ui.separator();
                ui.checkbox(
                    &mut self.remove_provisioned,
                    "同时从 Windows 映像移除这些应用的预配包",
                );
                if self.remove_provisioned {
                    ui.colored_label(
                        crate::material::error(),
                        "这会影响未来新建的用户；DISM 操作可能需要较长时间且不能安全强制终止。",
                    );
                    ui.label(format!(
                        "输入 {REMOVE_PROVISIONED_CONFIRMATION_PHRASE} 单独授权："
                    ));
                    ui.text_edit_singleline(&mut self.provisioned_confirmation_phrase);
                } else {
                    self.provisioned_confirmation_phrase.clear();
                }
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        self.confirm_open = false;
                        self.remove_provisioned = false;
                        self.provisioned_confirmation_phrase.clear();
                    }
                    let authorized = self.confirm_checked
                        && !host_busy
                        && self.confirmation_phrase == REMOVE_CONFIRMATION_PHRASE
                        && (!self.remove_provisioned
                            || self.provisioned_confirmation_phrase
                                == REMOVE_PROVISIONED_CONFIRMATION_PHRASE)
                        && !self.selected.is_empty();
                    if ui
                        .add_enabled(
                            authorized,
                            egui::Button::new(RichText::new("确认移除").color(Color32::WHITE))
                                .fill(crate::material::error()),
                        )
                        .clicked()
                    {
                        self.start_remove(context);
                    }
                });
            });
    }
}

fn category_color(category: &str) -> Color32 {
    match category {
        "microsoft" => Color32::from_rgb(50, 110, 190),
        "oem" => Color32::from_rgb(185, 70, 65),
        "gaming" => Color32::from_rgb(145, 90, 185),
        "media" => Color32::from_rgb(185, 80, 135),
        "communication" => Color32::from_rgb(45, 145, 135),
        "utility" => Color32::from_rgb(180, 130, 45),
        _ => Color32::GRAY,
    }
}

fn build_removal_history_entry(
    apps: &[KuduBloatwareCandidate],
    selected_names: &[String],
    total_items_found: usize,
    results: &[Win11DebloatAppRemovalResult],
    duration: std::time::Duration,
) -> ScanHistoryEntry {
    let selected_names = selected_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let mut categories = std::collections::BTreeMap::<String, (u64, u64)>::new();
    for app in apps
        .iter()
        .filter(|app| selected_names.contains(&app.package_name.to_ascii_lowercase()))
    {
        let counts = categories
            .entry(history_category_label(&app.category).to_owned())
            .or_default();
        counts.0 += 1;
        if results.iter().any(|result| {
            result.app_id.eq_ignore_ascii_case(&app.package_name)
                && result.status == Win11DebloatAppRemovalStatus::Removed
        }) {
            counts.1 += 1;
        }
    }

    let removed = results
        .iter()
        .filter(|result| result.status == Win11DebloatAppRemovalStatus::Removed)
        .count() as u64;
    let skipped = results
        .iter()
        .filter(|result| {
            matches!(
                result.status,
                Win11DebloatAppRemovalStatus::AlreadyAbsent
                    | Win11DebloatAppRemovalStatus::Cancelled
                    | Win11DebloatAppRemovalStatus::Failed
            )
        })
        .count() as u64;
    let failed = results
        .iter()
        .filter(|result| {
            result.status == Win11DebloatAppRemovalStatus::Failed
                || result.message.contains("Windows 映像预配包未能全部移除")
        })
        .count() as u64;
    let timestamp = crate::app::kudu_utc_timestamp_now();
    let timestamp_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();

    ScanHistoryEntry {
        id: format!("debloater-{timestamp_id}"),
        entry_type: HistoryEntryType::Debloater,
        timestamp,
        duration: duration.as_millis().min(u64::MAX as u128) as u64,
        total_items_found: total_items_found as u64,
        total_items_cleaned: removed,
        total_items_skipped: skipped,
        total_space_saved: 0,
        categories: categories
            .into_iter()
            .map(|(name, (items_found, items_cleaned))| HistoryCategory {
                name,
                category_type: None,
                items_found,
                items_cleaned,
                space_saved: 0,
            })
            .collect(),
        error_count: failed,
        scheduled: None,
        schedule_name: None,
        cleaned_from: None,
        cleaned_to: None,
    }
}

fn history_category_label(category: &str) -> &'static str {
    match category {
        "microsoft" => "Microsoft",
        "oem" => "OEM",
        "gaming" => "游戏",
        "media" => "媒体",
        "communication" => "通信",
        "utility" => "工具",
        _ => "其他",
    }
}

fn progress_status_label(status: KuduBloatwareProgressStatus) -> &'static str {
    match status {
        KuduBloatwareProgressStatus::Removing => "正在移除",
        KuduBloatwareProgressStatus::RemovingProvisioned => "正在处理映像预配包",
        KuduBloatwareProgressStatus::Removed => "已移除",
        KuduBloatwareProgressStatus::ProvisionedRemoved => "映像预配包已移除",
        KuduBloatwareProgressStatus::AlreadyAbsent => "已不存在",
        KuduBloatwareProgressStatus::Failed => "移除失败",
        KuduBloatwareProgressStatus::Cancelled => "已取消",
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_removal_history_entry, category_color, progress_status_label, CategoryFilter,
        KuduDebloaterPanel, Operation, WorkerMessage,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_debloater::{
        KuduBloatwareCandidate, KuduBloatwareProgress, KuduBloatwareProgressStatus,
        KuduBloatwareRemovalRequest, KuduDebloaterProvider,
    };
    use app_core::kudu_history::HistoryEntryType;
    use app_core::win11_debloat::{Win11DebloatAppRemovalResult, Win11DebloatAppRemovalStatus};
    use eframe::egui::Color32;
    use std::sync::{mpsc, Arc};

    struct EmptyProvider;

    impl KuduDebloaterProvider for EmptyProvider {
        fn scan(&self) -> Result<Vec<KuduBloatwareCandidate>, String> {
            Ok(Vec::new())
        }

        fn remove(
            &self,
            _request: &KuduBloatwareRemovalRequest,
            _cancellation: &CancellationToken,
            _progress: &dyn Fn(KuduBloatwareProgress),
        ) -> Result<Vec<app_core::win11_debloat::Win11DebloatAppRemovalResult>, String> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn category_filters_use_the_frozen_kudu_category_ids() {
        assert_eq!(CategoryFilter::All.category(), None);
        assert_eq!(CategoryFilter::Microsoft.category(), Some("microsoft"));
        assert_eq!(CategoryFilter::Oem.category(), Some("oem"));
        assert_eq!(
            CategoryFilter::Communication.category(),
            Some("communication")
        );
        assert_eq!(CategoryFilter::ALL.len(), 7);
    }

    #[test]
    fn progress_labels_and_material_category_colors_are_stable() {
        assert_eq!(
            progress_status_label(KuduBloatwareProgressStatus::Removing),
            "正在移除"
        );
        assert_eq!(
            progress_status_label(KuduBloatwareProgressStatus::Failed),
            "移除失败"
        );
        assert_eq!(
            progress_status_label(KuduBloatwareProgressStatus::RemovingProvisioned),
            "正在处理映像预配包"
        );
        assert_ne!(category_color("gaming"), Color32::GRAY);
        assert_eq!(category_color("unknown"), Color32::GRAY);
    }

    #[test]
    fn removal_history_keeps_old_type_and_records_actual_category_outcomes() {
        let apps = vec![
            KuduBloatwareCandidate {
                id: "microsoft.bingnews".to_owned(),
                name: "Bing News".to_owned(),
                package_name: "microsoft.bingnews".to_owned(),
                publisher: "Microsoft".to_owned(),
                category: "microsoft".to_owned(),
                description: String::new(),
            },
            KuduBloatwareCandidate {
                id: "dellinc.dellcommandupdate".to_owned(),
                name: "Dell Command Update".to_owned(),
                package_name: "dellinc.dellcommandupdate".to_owned(),
                publisher: "Dell".to_owned(),
                category: "oem".to_owned(),
                description: String::new(),
            },
        ];
        let results = vec![
            Win11DebloatAppRemovalResult {
                app_id: "Microsoft.BingNews".to_owned(),
                removed_packages: 1,
                status: Win11DebloatAppRemovalStatus::Removed,
                message: "removed".to_owned(),
            },
            Win11DebloatAppRemovalResult {
                app_id: "DellInc.DellCommandUpdate".to_owned(),
                removed_packages: 0,
                status: Win11DebloatAppRemovalStatus::Failed,
                message: "failed".to_owned(),
            },
        ];

        let entry = build_removal_history_entry(
            &apps,
            &[
                "microsoft.bingnews".to_owned(),
                "dellinc.dellcommandupdate".to_owned(),
            ],
            7,
            &results,
            std::time::Duration::from_millis(55),
        );

        assert_eq!(entry.entry_type, HistoryEntryType::Debloater);
        assert_eq!(entry.total_items_found, 7);
        assert_eq!(entry.total_items_cleaned, 1);
        assert_eq!(entry.total_items_skipped, 1);
        assert_eq!(entry.error_count, 1);
        assert_eq!(entry.duration, 55);
        assert!(app_core::kudu_history::validate_entry(&entry).is_ok());
        assert!(entry.categories.iter().any(|category| {
            category.name == "Microsoft" && category.items_found == 1 && category.items_cleaned == 1
        }));
        assert!(entry.categories.iter().any(|category| {
            category.name == "OEM" && category.items_found == 1 && category.items_cleaned == 0
        }));
    }

    #[test]
    fn normal_worker_completion_is_not_replaced_by_channel_disconnect() {
        let mut panel = KuduDebloaterPanel::new(Arc::new(EmptyProvider), Arc::new(|_| Ok(())));
        let (sender, receiver) = mpsc::channel();
        panel.receiver = Some(receiver);
        panel.operation = Some(Operation::Scanning);
        sender
            .send(WorkerMessage::ScanFinished(Ok(Vec::new())))
            .unwrap();
        drop(sender);

        panel.poll(&eframe::egui::Context::default());

        assert!(panel.has_scanned);
        assert_eq!(panel.operation, None);
        assert_eq!(panel.error, None);
        assert!(panel.receiver.is_none());
    }

    #[test]
    fn unexpected_worker_disconnect_resets_cancelled_operation_state() {
        let mut panel = KuduDebloaterPanel::new(Arc::new(EmptyProvider), Arc::new(|_| Ok(())));
        let (sender, receiver) = mpsc::channel::<WorkerMessage>();
        panel.receiver = Some(receiver);
        panel.operation = Some(Operation::Removing);
        panel.cancellation.cancel();
        drop(sender);

        panel.poll(&eframe::egui::Context::default());

        assert_eq!(panel.operation, None);
        assert_eq!(
            panel.error.as_deref(),
            Some("Kudu Debloater 后台任务通道意外关闭。")
        );
        assert!(!panel.cancellation.is_cancelled());
    }
}
