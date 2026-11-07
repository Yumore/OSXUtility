use app_core::kudu_schedule::{
    next_schedule_occurrence, validate_schedule_conditions, validate_schedule_list,
    KuduLocalDateTime, KuduScheduleConditions, KuduScheduleEntry, KuduScheduleFrequency,
    KuduScheduleMissedRunPolicy, KuduScheduleRunStatus, KuduScheduleRuntime,
    KuduScheduleRuntimeProvider, KuduScheduleStore, KuduScheduleTaskType, MAX_KUDU_SCHEDULES,
};
use eframe::egui::{self, Color32, ComboBox, RichText, TextEdit};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type LoadResult = Result<Vec<KuduScheduleEntry>, String>;
type SaveResult = Result<Vec<KuduScheduleEntry>, String>;
type RuntimeResult = Result<Vec<KuduScheduleRuntime>, String>;
type RunNowResult = Result<Option<KuduScheduleRuntime>, String>;

const CLEANER_TASKS: [KuduScheduleTaskType; 6] = [
    KuduScheduleTaskType::CleanerSystem,
    KuduScheduleTaskType::CleanerBrowsers,
    KuduScheduleTaskType::CleanerApps,
    KuduScheduleTaskType::CleanerGaming,
    KuduScheduleTaskType::CleanerRecycleBin,
    KuduScheduleTaskType::CleanerDatabases,
];

const TASKS: [(KuduScheduleTaskType, &str, bool, bool); 9] = [
    (KuduScheduleTaskType::CleanerSystem, "系统清理", true, false),
    (
        KuduScheduleTaskType::CleanerBrowsers,
        "浏览器清理",
        true,
        false,
    ),
    (
        KuduScheduleTaskType::CleanerApps,
        "应用缓存清理",
        true,
        false,
    ),
    (
        KuduScheduleTaskType::CleanerGaming,
        "游戏缓存清理",
        true,
        false,
    ),
    (
        KuduScheduleTaskType::CleanerRecycleBin,
        "清空回收站",
        true,
        false,
    ),
    (
        KuduScheduleTaskType::CleanerDatabases,
        "数据库清理",
        true,
        false,
    ),
    (KuduScheduleTaskType::Registry, "注册表修复", false, true),
    (KuduScheduleTaskType::Drivers, "驱动更新", false, true),
    (
        KuduScheduleTaskType::SoftwareUpdate,
        "软件更新",
        false,
        false,
    ),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct KuduScheduleFeatures {
    pub registry: bool,
    pub drivers: bool,
}

#[derive(Clone, Debug)]
struct ScheduleDraft {
    entry: KuduScheduleEntry,
    scope_enabled: BTreeSet<KuduScheduleTaskType>,
    scope_text: BTreeMap<KuduScheduleTaskType, String>,
    error: Option<String>,
    editing: bool,
}

pub struct KuduSchedulesPanel {
    store: Arc<dyn KuduScheduleStore>,
    runtime_provider: Arc<dyn KuduScheduleRuntimeProvider>,
    features: KuduScheduleFeatures,
    entries: Vec<KuduScheduleEntry>,
    runtime: Vec<KuduScheduleRuntime>,
    loaded: bool,
    loading: bool,
    saving: bool,
    running: bool,
    load_receiver: Option<mpsc::Receiver<LoadResult>>,
    save_receiver: Option<mpsc::Receiver<SaveResult>>,
    runtime_receiver: Option<mpsc::Receiver<RuntimeResult>>,
    run_receiver: Option<mpsc::Receiver<RunNowResult>>,
    next_runtime_refresh: Instant,
    editor: Option<ScheduleDraft>,
    pending_editor: Option<ScheduleDraft>,
    preset_picker_open: bool,
    delete_confirm: Option<String>,
    run_confirm: Option<String>,
    error: Option<String>,
    message: Option<String>,
    background_mode_requested: bool,
}

impl KuduSchedulesPanel {
    pub fn new(
        store: Arc<dyn KuduScheduleStore>,
        runtime_provider: Arc<dyn KuduScheduleRuntimeProvider>,
        features: KuduScheduleFeatures,
    ) -> Self {
        Self {
            store,
            runtime_provider,
            features,
            entries: Vec::new(),
            runtime: Vec::new(),
            loaded: false,
            loading: false,
            saving: false,
            running: false,
            load_receiver: None,
            save_receiver: None,
            runtime_receiver: None,
            run_receiver: None,
            next_runtime_refresh: Instant::now(),
            editor: None,
            pending_editor: None,
            preset_picker_open: false,
            delete_confirm: None,
            run_confirm: None,
            error: None,
            message: None,
            background_mode_requested: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.saving || self.running || self.runtime_receiver.is_some()
    }

    /// Signals that an enabled schedule exists so the host can apply its residency policy.
    pub fn take_background_mode_request(&mut self) -> bool {
        std::mem::take(&mut self.background_mode_requested)
    }

    pub fn refresh_entries_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_load();
        }
    }

    pub fn refresh_runtime_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_runtime_refresh();
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, allow_periodic_refresh: bool) {
        self.poll();
        if allow_periodic_refresh
            && self.runtime_receiver.is_none()
            && !self.running
            && Instant::now() >= self.next_runtime_refresh
        {
            self.start_runtime_refresh();
        }

        ui.label("按计划运行清理与维护工作流。计划只在主程序进程运行时执行；关闭主程序后将停止，当前版本不支持托盘常驻或开机启动。自动应用会直接执行计划中的更改。");
        ui.horizontal(|ui| {
            ui.label("本地计划");
            if ui
                .add_enabled(!self.is_busy(), egui::Button::new("重新读取"))
                .clicked()
            {
                self.start_load();
                self.start_runtime_refresh();
            }
            if ui
                .add_enabled(
                    self.loaded && !self.is_busy(),
                    egui::Button::new("＋ 新建计划"),
                )
                .clicked()
            {
                if self.entries.len() >= MAX_KUDU_SCHEDULES {
                    self.error = Some("最多只能保存 10 个计划。".to_owned());
                } else {
                    self.preset_picker_open = true;
                    self.error = None;
                }
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(crate::material::success(), message);
        }

        if self.loading && self.entries.is_empty() {
            return;
        }
        if self.entries.is_empty() {
            ui.group(|ui| {
                ui.label(RichText::new("还没有计划任务").strong());
                ui.label("创建计划或使用预设，选择任务、运行时间与条件。");
                if ui
                    .add_enabled(
                        self.loaded && !self.is_busy(),
                        egui::Button::new("创建第一个计划"),
                    )
                    .clicked()
                {
                    self.preset_picker_open = true;
                }
            });
        } else {
            self.render_upcoming(ui);
            let entries = self.entries.clone();
            for entry in entries {
                self.render_entry(ui, &entry);
                ui.add_space(6.0);
            }
        }

        self.render_preset_picker(ui.ctx());
        self.render_editor(ui.ctx());
        self.render_confirmations(ui.ctx());
    }

    pub fn poll(&mut self) {
        match poll_receiver(&mut self.load_receiver) {
            PollResult::Ready(result) => match result {
                Ok(entries) => {
                    self.background_mode_requested |= entries.iter().any(|entry| entry.enabled);
                    self.entries = entries;
                    self.loaded = true;
                    self.loading = false;
                    self.error = None;
                    self.message = None;
                }
                Err(error) => {
                    self.loading = false;
                    self.error = Some(error);
                }
            },
            PollResult::Disconnected => {
                self.loading = false;
                self.error = Some("读取 Kudu 计划的后台任务意外退出。".to_owned());
            }
            PollResult::Pending => {}
        }
        match poll_receiver(&mut self.save_receiver) {
            PollResult::Ready(result) => match result {
                Ok(entries) => {
                    let has_enabled = entries.iter().any(|entry| entry.enabled);
                    self.entries = entries;
                    self.pending_editor = None;
                    self.saving = false;
                    self.error = None;
                    self.message = Some("计划已保存。".to_owned());
                    self.background_mode_requested |= has_enabled;
                }
                Err(error) => {
                    self.saving = false;
                    self.error = Some(error);
                    self.editor = self.pending_editor.take();
                }
            },
            PollResult::Disconnected => {
                self.saving = false;
                self.error = Some("保存 Kudu 计划的后台任务意外退出。".to_owned());
                self.editor = self.pending_editor.take();
            }
            PollResult::Pending => {}
        }
        match poll_receiver(&mut self.runtime_receiver) {
            PollResult::Ready(result) => match result {
                Ok(runtime) => self.runtime = runtime,
                Err(error) => self.error = Some(error),
            },
            PollResult::Disconnected => {
                self.error = Some("读取计划运行状态的后台任务意外退出。".to_owned())
            }
            PollResult::Pending => {}
        }
        match poll_receiver(&mut self.run_receiver) {
            PollResult::Ready(result) => match result {
                Ok(state) => {
                    if let Some(state) = state {
                        self.runtime.retain(|item| item.id != state.id);
                        self.runtime.push(state);
                    }
                    self.running = false;
                    self.error = None;
                    self.message =
                        Some("已请求运行计划；若条件未满足，任务会等待后重试。".to_owned());
                    self.next_runtime_refresh = Instant::now() + Duration::from_secs(15);
                }
                Err(error) => {
                    self.running = false;
                    self.error = Some(error);
                }
            },
            PollResult::Disconnected => {
                self.running = false;
                self.error = Some("请求运行计划的后台任务意外退出。".to_owned());
            }
            PollResult::Pending => {}
        }
    }

    fn start_load(&mut self) {
        if self.loading || self.saving {
            return;
        }
        self.loading = true;
        self.error = None;
        let store = Arc::clone(&self.store);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(store.list());
        });
        self.load_receiver = Some(receiver);
    }

    fn start_save(&mut self, entries: Vec<KuduScheduleEntry>) {
        if self.is_busy() {
            return;
        }
        if let Err(error) = validate_schedule_list(&entries) {
            self.error = Some(error);
            return;
        }
        self.saving = true;
        self.error = None;
        self.message = None;
        let store = Arc::clone(&self.store);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(store.save(&entries));
        });
        self.save_receiver = Some(receiver);
    }

    fn start_runtime_refresh(&mut self) {
        if self.runtime_receiver.is_some() || self.running {
            return;
        }
        self.next_runtime_refresh = Instant::now() + Duration::from_secs(15);
        let provider = Arc::clone(&self.runtime_provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.runtime());
        });
        self.runtime_receiver = Some(receiver);
    }

    fn start_run(&mut self, id: String) {
        if self.is_busy() {
            return;
        }
        self.running = true;
        self.error = None;
        self.message = None;
        let provider = Arc::clone(&self.runtime_provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.run_now(&id));
        });
        self.run_receiver = Some(receiver);
    }

    fn render_upcoming(&self, ui: &mut egui::Ui) {
        let now = local_now();
        let mut upcoming = self
            .entries
            .iter()
            .filter_map(|entry| next_schedule_occurrence(entry, now).map(|time| (entry, time)))
            .collect::<Vec<_>>();
        upcoming.sort_by_key(|(_, time)| *time);
        upcoming.truncate(3);
        if upcoming.is_empty() {
            return;
        }
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("即将运行").strong());
                ui.label(format!(
                    "已启用 {} 个计划",
                    self.entries.iter().filter(|entry| entry.enabled).count()
                ));
            });
            for (entry, time) in upcoming {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{:04}-{:02}-{:02}",
                            time.year, time.month, time.day
                        ))
                        .strong(),
                    );
                    ui.label(format!("{:02}:{:02}", time.hour, time.minute));
                    ui.label(&entry.name);
                    if entry.auto_apply {
                        ui.colored_label(Color32::from_rgb(185, 119, 21), "自动应用");
                    }
                });
            }
            ui.small(
                "计划按本机当地时间执行；空闲、电源、游戏模式、运行窗口和磁盘条件可能推迟任务。",
            );
        });
    }

    fn render_entry(&mut self, ui: &mut egui::Ui, entry: &KuduScheduleEntry) {
        let runtime = self.runtime.iter().find(|state| state.id == entry.id);
        let runtime_is_running = runtime.is_some_and(|state| state.running);
        let runtime_status = runtime.map_or_else(|| "运行状态尚未读取".to_owned(), format_runtime);
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&entry.name).strong().size(16.0));
                if entry.auto_apply {
                    ui.colored_label(Color32::from_rgb(185, 119, 21), "自动应用");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !self.is_busy(),
                            egui::Button::new(if entry.enabled { "停用" } else { "启用" }),
                        )
                        .clicked()
                    {
                        let mut updated = self.entries.clone();
                        if let Some(target) = updated.iter_mut().find(|item| item.id == entry.id) {
                            target.enabled = !target.enabled;
                        }
                        self.start_save(updated);
                    }
                    if ui
                        .add_enabled(!self.is_busy(), egui::Button::new("删除"))
                        .clicked()
                    {
                        self.delete_confirm = Some(entry.id.clone());
                    }
                    if ui
                        .add_enabled(!self.is_busy(), egui::Button::new("复制"))
                        .clicked()
                    {
                        self.duplicate(entry);
                    }
                    if ui
                        .add_enabled(!self.is_busy(), egui::Button::new("编辑"))
                        .clicked()
                    {
                        self.editor = Some(ScheduleDraft::from_entry(entry.clone(), true));
                    }
                });
            });
            ui.label(format_frequency(entry));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        entry.enabled && !runtime_is_running && !self.is_busy(),
                        egui::Button::new("立即运行…"),
                    )
                    .clicked()
                {
                    self.run_confirm = Some(entry.id.clone());
                }
                ui.label(&runtime_status);
            });
            ui.horizontal_wrapped(|ui| {
                for task in &entry.tasks {
                    ui.label(
                        RichText::new(task_label(*task))
                            .small()
                            .color(Color32::from_rgb(104, 114, 132)),
                    );
                }
                if entry.tasks.is_empty() {
                    ui.label("没有选择任务");
                }
            });
            ui.horizontal_wrapped(|ui| {
                render_last_run(ui, entry);
                if let Some(next) = next_schedule_occurrence(entry, local_now()) {
                    ui.label(format!(
                        "下次：{:04}-{:02}-{:02} {:02}:{:02}",
                        next.year, next.month, next.day, next.hour, next.minute
                    ));
                }
            });
        });
    }

    fn duplicate(&mut self, entry: &KuduScheduleEntry) {
        if self.entries.len() >= MAX_KUDU_SCHEDULES {
            self.error = Some("最多只能保存 10 个计划。".to_owned());
            return;
        }
        let mut duplicate = entry.clone();
        duplicate.id = new_schedule_id();
        duplicate.name = format!("{} 副本", entry.name);
        duplicate.last_due_at = None;
        duplicate.last_run_at = None;
        duplicate.last_run_status = KuduScheduleRunStatus::Never;
        duplicate.created_at = utc_now_iso();
        let mut entries = self.entries.clone();
        entries.push(duplicate);
        self.start_save(entries);
    }

    fn render_preset_picker(&mut self, context: &egui::Context) {
        if !self.preset_picker_open {
            return;
        }
        let mut open = self.preset_picker_open;
        let mut selected = None;
        egui::Window::new("选择计划模板")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label("选择预设，之后仍可编辑计划名称、任务、时间与运行条件。");
                ui.separator();
                if ui.button("每周完整清理 · 周一 09:00").clicked() {
                    selected = Some(Preset::WeeklyFull);
                }
                ui.small("包含所有清理类别，开启自动应用。");
                if ui.button("每日轻量清理 · 08:00").clicked() {
                    selected = Some(Preset::DailyLight);
                }
                ui.small("系统、浏览器和回收站清理，开启自动应用。");
                if ui.button("每月深度维护 · 每月 1 日 10:00").clicked() {
                    selected = Some(Preset::MonthlyDeep);
                }
                ui.small("包含当前平台开放的全部维护任务；开启自动应用后会安装扫描到的驱动更新。");
                ui.separator();
                if ui.button("自定义计划").clicked() {
                    selected = Some(Preset::Custom);
                }
            });
        if let Some(preset) = selected {
            self.open_new_draft(preset);
            open = false;
        }
        self.preset_picker_open = open;
    }

    fn open_new_draft(&mut self, preset: Preset) {
        self.preset_picker_open = false;
        let tasks = match preset {
            Preset::WeeklyFull => CLEANER_TASKS.to_vec(),
            Preset::DailyLight => vec![
                KuduScheduleTaskType::CleanerSystem,
                KuduScheduleTaskType::CleanerBrowsers,
                KuduScheduleTaskType::CleanerRecycleBin,
            ],
            Preset::MonthlyDeep => monthly_deep_default_tasks(&self.available_tasks()),
            Preset::Custom => CLEANER_TASKS.to_vec(),
        };
        let (name, frequency, day, hour, auto_apply) = match preset {
            Preset::WeeklyFull => ("每周完整清理", KuduScheduleFrequency::Weekly, 1, 9, true),
            Preset::DailyLight => ("每日轻量清理", KuduScheduleFrequency::Daily, 0, 8, true),
            Preset::MonthlyDeep => ("每月深度维护", KuduScheduleFrequency::Monthly, 1, 10, true),
            Preset::Custom => ("", KuduScheduleFrequency::Weekly, 1, 9, false),
        };
        let entry = KuduScheduleEntry {
            id: new_schedule_id(),
            name: name.to_owned(),
            enabled: true,
            frequency,
            day,
            hour,
            minute: 0,
            tasks,
            auto_apply,
            last_run_at: None,
            last_run_status: KuduScheduleRunStatus::Never,
            created_at: utc_now_iso(),
            conditions: Some(KuduScheduleConditions {
                pause_for_game_mode: Some(true),
                ac_only: Some(true),
                ..Default::default()
            }),
            missed_run: Some(KuduScheduleMissedRunPolicy::Once),
            cleaner_subcategories: None,
            last_due_at: None,
            extra: BTreeMap::new(),
        };
        self.editor = Some(ScheduleDraft::from_entry(entry, false));
    }

    fn available_tasks(&self) -> Vec<KuduScheduleTaskType> {
        TASKS
            .iter()
            .filter(|(task, _, _, _)| !task_feature_unavailable(*task, self.features))
            .map(|(task, _, _, _)| *task)
            .collect()
    }

    fn render_editor(&mut self, context: &egui::Context) {
        let Some(mut draft) = self.editor.take() else {
            return;
        };
        let mut keep_open = true;
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new(if draft.editing { "编辑计划" } else { "新建计划" })
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(true)
            .default_width(600.0)
            .show(context, |ui| {
                egui::ScrollArea::vertical().max_height(680.0).show(ui, |ui| {
                    ui.label("计划名称");
                    ui.add(TextEdit::singleline(&mut draft.entry.name).desired_width(f32::INFINITY));
                    crate::responsive_layout::field_row(ui, |ui| {
                        crate::responsive_layout::field_group(ui, "频率", 120.0, |ui, width| {
                            let previous_frequency = draft.entry.frequency;
                            ComboBox::from_id_source("kudu_schedule_frequency")
                                .width(width.min(180.0))
                                .selected_text(frequency_name(draft.entry.frequency))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut draft.entry.frequency, KuduScheduleFrequency::Daily, "每天");
                                    ui.selectable_value(&mut draft.entry.frequency, KuduScheduleFrequency::Weekly, "每周");
                                    ui.selectable_value(&mut draft.entry.frequency, KuduScheduleFrequency::Monthly, "每月");
                                });
                            if previous_frequency != draft.entry.frequency {
                                match draft.entry.frequency {
                                    KuduScheduleFrequency::Daily => draft.entry.day = draft.entry.day.min(31),
                                    KuduScheduleFrequency::Weekly => draft.entry.day = draft.entry.day.min(6),
                                    KuduScheduleFrequency::Monthly => draft.entry.day = draft.entry.day.clamp(1, 31),
                                }
                            }
                        });
                        if draft.entry.frequency != KuduScheduleFrequency::Daily {
                            crate::responsive_layout::field_group(
                                ui,
                                if draft.entry.frequency == KuduScheduleFrequency::Weekly { "星期" } else { "日期" },
                                80.0,
                                |ui, _| {
                                    let (min, max) = if draft.entry.frequency == KuduScheduleFrequency::Weekly { (0, 6) } else { (1, 31) };
                                    ui.add(egui::DragValue::new(&mut draft.entry.day).clamp_range(min..=max));
                                    if draft.entry.frequency == KuduScheduleFrequency::Weekly {
                                        ui.label(weekday_name(draft.entry.day));
                                    }
                                },
                            );
                        }
                    });
                    crate::responsive_layout::field_row(ui, |ui| {
                        crate::responsive_layout::field_group(ui, "时间", 160.0, |ui, _| {
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut draft.entry.hour).clamp_range(0..=23).suffix(" 时"));
                                ui.add(egui::DragValue::new(&mut draft.entry.minute).clamp_range(0..=59).suffix(" 分"));
                            });
                        });
                    });

                    ui.separator();
                    ui.label(RichText::new("任务").strong());
                    ui.horizontal_wrapped(|ui| {
                        if ui.small_button("全选").clicked() { draft.entry.tasks = self.available_tasks(); }
                        if ui.small_button("清空").clicked() { draft.entry.tasks.clear(); }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (task, label, _, _) in &TASKS {
                            if task_feature_unavailable(*task, self.features) { continue; }
                            let mut selected = draft.entry.tasks.contains(task);
                            if ui.checkbox(&mut selected, *label).changed() {
                                if selected {
                                    if !draft.entry.tasks.contains(task) { draft.entry.tasks.push(*task); }
                                } else {
                                    draft.entry.tasks.retain(|item| item != task);
                                }
                            }
                        }
                    });
                    if draft.entry.tasks.contains(&KuduScheduleTaskType::CveScan) {
                        ui.label("CVE 扫描（旧计划兼容项）");
                    }
                    ui.collapsing("任务顺序与清理范围", |ui| {
                        ui.label("任务按列表顺序执行。可选清理范围按类别名称匹配；多个名称用逗号或换行分隔。");
                        let tasks = draft.entry.tasks.clone();
                        for (index, task) in tasks.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("{}. {}", index + 1, task_label(*task)));
                                if ui.add_enabled(index > 0, egui::Button::new("上移")).clicked() {
                                    draft.entry.tasks.swap(index - 1, index);
                                }
                                if ui.add_enabled(index + 1 < tasks.len(), egui::Button::new("下移")).clicked() {
                                    draft.entry.tasks.swap(index, index + 1);
                                }
                            });
                            if task.supports_subcategories() {
                                let enabled = draft.scope_enabled.contains(task);
                                let mut next_enabled = enabled;
                                if ui.checkbox(&mut next_enabled, format!("限制 {} 的类别", task_label(*task))).changed() {
                                    if next_enabled {
                                        draft.scope_enabled.insert(*task);
                                        draft.scope_text.entry(*task).or_insert_with(|| {
                                            draft.entry.cleaner_subcategories.as_ref().and_then(|map| map.get(task)).map(|items| items.join(", ")).unwrap_or_default()
                                        });
                                    } else {
                                        draft.scope_enabled.remove(task);
                                        draft.scope_text.remove(task);
                                    }
                                }
                                if draft.scope_enabled.contains(task) {
                                    ui.add(TextEdit::multiline(draft.scope_text.entry(*task).or_default()).desired_rows(2).desired_width(f32::INFINITY));
                                }
                            }
                        }
                    });

                    ui.separator();
                    ui.collapsing("运行条件", |ui| {
                        let conditions = draft.entry.conditions.get_or_insert_with(|| KuduScheduleConditions { pause_for_game_mode: Some(true), ..Default::default() });
                        let mut ac_only = conditions.ac_only.unwrap_or(false);
                        if ui.checkbox(&mut ac_only, "仅接通交流电源时运行").changed() { conditions.ac_only = Some(ac_only); }
                        let mut pause_game = conditions.pause_for_game_mode != Some(false);
                        if ui.checkbox(&mut pause_game, "游戏模式运行期间暂停").changed() { conditions.pause_for_game_mode = Some(pause_game); }
                        let mut idle = conditions.idle_minutes.unwrap_or(0);
                        crate::responsive_layout::field_row(ui, |ui| {
                            crate::responsive_layout::field_group(ui, "至少空闲分钟数", 80.0, |ui, _| {
                                if ui.add(egui::DragValue::new(&mut idle).clamp_range(0..=120)).changed() { conditions.idle_minutes = Some(idle); }
                            });
                        });
                        let mut window_enabled = conditions.window_start.is_some();
                        if ui.checkbox(&mut window_enabled, "限制每日运行时间窗口").changed() {
                            if window_enabled { conditions.window_start = Some(0); conditions.window_end = Some(360); }
                            else { conditions.window_start = None; conditions.window_end = None; }
                        }
                        if window_enabled {
                            crate::responsive_layout::field_row(ui, |ui| {
                                let mut start = conditions.window_start.unwrap_or(0);
                                let mut end = conditions.window_end.unwrap_or(360);
                                crate::responsive_layout::field_group(ui, "开始", 140.0, |ui, _| {
                                    if time_minute_picker(ui, "schedule_window_start", &mut start) { conditions.window_start = Some(start); }
                                });
                                crate::responsive_layout::field_group(ui, "结束", 140.0, |ui, _| {
                                    if time_minute_picker(ui, "schedule_window_end", &mut end) { conditions.window_end = Some(end); }
                                });
                            });
                        }
                        let mut disk_limit_enabled = conditions.free_below_percent.is_some();
                        if ui.checkbox(&mut disk_limit_enabled, "磁盘剩余空间低于阈值时运行").changed() {
                            conditions.free_below_percent = disk_limit_enabled.then_some(15);
                        }
                        if let Some(mut threshold) = conditions.free_below_percent {
                            crate::responsive_layout::field_row(ui, |ui| {
                                crate::responsive_layout::field_group(ui, "剩余空间百分比", 80.0, |ui, _| {
                                    if ui.add(egui::DragValue::new(&mut threshold).clamp_range(1..=100).suffix("%")).changed() { conditions.free_below_percent = Some(threshold); }
                                });
                            });
                        }
                        crate::responsive_layout::field_row(ui, |ui| {
                            crate::responsive_layout::field_group(ui, "错过计划时", 170.0, |ui, width| {
                                ComboBox::from_id_source("kudu_schedule_missed_run")
                                    .width(width.min(260.0))
                                    .selected_text(match draft.entry.missed_run.unwrap_or_default() { KuduScheduleMissedRunPolicy::Skip => "错过时跳过", KuduScheduleMissedRunPolicy::Once => "错过后补运行一次" })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut draft.entry.missed_run, Some(KuduScheduleMissedRunPolicy::Skip), "错过时跳过");
                                        ui.selectable_value(&mut draft.entry.missed_run, Some(KuduScheduleMissedRunPolicy::Once), "错过后补运行一次");
                                    });
                            });
                        });
                        if let Err(error) = validate_schedule_conditions(conditions) { ui.colored_label(crate::material::error(), error); }
                    });

                    ui.separator();
                    ui.checkbox(&mut draft.entry.auto_apply, "自动应用扫描结果");
                    if draft.entry.auto_apply {
                        ui.colored_label(Color32::from_rgb(185, 119, 21), "警告：计划会自动执行所选更改。请先确认任务和清理范围。");
                    }
                    if draft.entry.auto_apply
                        && draft.entry.tasks.contains(&KuduScheduleTaskType::Drivers)
                    {
                        ui.colored_label(
                            Color32::from_rgb(185, 119, 21),
                            "驱动更新会自动安装本次扫描到的更新；不会清理旧驱动包。",
                        );
                    }
                    if let Some(error) = &draft.error { ui.colored_label(crate::material::error(), error); }
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() { cancel = true; }
                        if ui.button(if draft.editing { "保存更改" } else { "创建计划" }).clicked() { submit = true; }
                    });
                });
            });

        if submit {
            let retry_draft = draft.clone();
            match draft_to_entry(draft) {
                Ok(entry) => {
                    let mut entries = self.entries.clone();
                    if let Some(existing) = entries.iter_mut().find(|item| item.id == entry.id) {
                        *existing = entry;
                    } else {
                        if entries.len() >= MAX_KUDU_SCHEDULES {
                            self.error = Some("最多只能保存 10 个计划。".to_owned());
                        } else {
                            entries.push(entry);
                        }
                    }
                    self.error = None;
                    self.pending_editor = Some(retry_draft);
                    self.start_save(entries);
                }
                Err(error) => {
                    let (mut draft, error) = *error;
                    draft.error = Some(error);
                    self.editor = Some(draft);
                }
            }
        } else if !cancel && keep_open {
            self.editor = Some(draft);
        }
    }

    fn render_confirmations(&mut self, context: &egui::Context) {
        if let Some(id) = self.run_confirm.clone() {
            let mut open = true;
            egui::Window::new("确认立即运行")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    let name = self.entries.iter().find(|entry| entry.id == id).map(|entry| entry.name.as_str()).unwrap_or("所选计划");
                    ui.label(format!("立即请求运行“{name}”？自动应用计划会执行所选更改。若运行条件不满足，调度器会等待并稍后重试。"));
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() { self.run_confirm = None; }
                        if ui.add_enabled(!self.is_busy(), egui::Button::new("确认并运行")).clicked() {
                            self.run_confirm = None;
                            self.start_run(id.clone());
                        }
                    });
                });
            if !open {
                self.run_confirm = None;
            }
        }
        if let Some(id) = self.delete_confirm.clone() {
            let mut open = true;
            egui::Window::new("删除计划")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    let name = self
                        .entries
                        .iter()
                        .find(|entry| entry.id == id)
                        .map(|entry| entry.name.as_str())
                        .unwrap_or("所选计划");
                    ui.label(format!(
                        "确定删除“{name}”？此操作只移除本地计划定义，不会删除已有运行历史。"
                    ));
                    ui.horizontal(|ui| {
                        if ui.button("取消").clicked() {
                            self.delete_confirm = None;
                        }
                        if ui
                            .add_enabled(!self.is_busy(), egui::Button::new("删除计划"))
                            .clicked()
                        {
                            self.delete_confirm = None;
                            self.start_save(
                                self.entries
                                    .iter()
                                    .filter(|entry| entry.id != id)
                                    .cloned()
                                    .collect(),
                            );
                        }
                    });
                });
            if !open {
                self.delete_confirm = None;
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Preset {
    WeeklyFull,
    DailyLight,
    MonthlyDeep,
    Custom,
}

impl ScheduleDraft {
    fn from_entry(entry: KuduScheduleEntry, editing: bool) -> Self {
        let scope_enabled = entry
            .cleaner_subcategories
            .as_ref()
            .map(|map| map.keys().copied().collect())
            .unwrap_or_default();
        let scope_text = entry
            .cleaner_subcategories
            .as_ref()
            .into_iter()
            .flat_map(|map| map.iter())
            .map(|(task, values)| (*task, values.join(", ")))
            .collect();
        Self {
            entry,
            scope_enabled,
            scope_text,
            error: None,
            editing,
        }
    }
}

fn draft_to_entry(
    mut draft: ScheduleDraft,
) -> Result<KuduScheduleEntry, Box<(ScheduleDraft, String)>> {
    draft.entry.name = draft.entry.name.trim().to_owned();
    if draft.entry.name.is_empty() {
        return Err(Box::new((draft, "计划名称不能为空。".to_owned())));
    }
    if draft.entry.tasks.is_empty() {
        return Err(Box::new((draft, "请至少选择一个计划任务。".to_owned())));
    }
    if let Some(conditions) = &draft.entry.conditions {
        if let Err(error) = validate_schedule_conditions(conditions) {
            return Err(Box::new((draft, error)));
        }
    }
    let mut subcategories = BTreeMap::new();
    for task in draft.scope_enabled.iter().copied() {
        let values = draft
            .scope_text
            .get(&task)
            .map(String::as_str)
            .unwrap_or_default()
            .split([',', ';', '\n', '\r'])
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        subcategories.insert(task, values);
    }
    draft.entry.cleaner_subcategories = (!subcategories.is_empty()).then_some(subcategories);
    if let Err(error) = draft.entry.validate() {
        return Err(Box::new((draft, error)));
    }
    Ok(draft.entry)
}

enum PollResult<T> {
    Pending,
    Ready(T),
    Disconnected,
}

fn poll_receiver<T>(receiver: &mut Option<mpsc::Receiver<T>>) -> PollResult<T> {
    let Some(current) = receiver.as_ref() else {
        return PollResult::Pending;
    };
    match current.try_recv() {
        Ok(result) => {
            *receiver = None;
            PollResult::Ready(result)
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            *receiver = None;
            PollResult::Disconnected
        }
        Err(mpsc::TryRecvError::Empty) => PollResult::Pending,
    }
}

fn task_feature_unavailable(task: KuduScheduleTaskType, features: KuduScheduleFeatures) -> bool {
    match task {
        KuduScheduleTaskType::Registry => !features.registry,
        KuduScheduleTaskType::Drivers => !features.drivers,
        _ => false,
    }
}

fn monthly_deep_default_tasks(available: &[KuduScheduleTaskType]) -> Vec<KuduScheduleTaskType> {
    available.to_vec()
}

fn task_label(task: KuduScheduleTaskType) -> &'static str {
    TASKS
        .iter()
        .find(|entry| entry.0 == task)
        .map(|entry| entry.1)
        .unwrap_or(match task {
            KuduScheduleTaskType::CveScan => "CVE 扫描（兼容计划）",
            _ => "未知任务",
        })
}

fn frequency_name(frequency: KuduScheduleFrequency) -> &'static str {
    match frequency {
        KuduScheduleFrequency::Daily => "每天",
        KuduScheduleFrequency::Weekly => "每周",
        KuduScheduleFrequency::Monthly => "每月",
    }
}

fn weekday_name(day: u8) -> &'static str {
    match day {
        0 => "周日",
        1 => "周一",
        2 => "周二",
        3 => "周三",
        4 => "周四",
        5 => "周五",
        6 => "周六",
        _ => "未知",
    }
}

fn format_frequency(entry: &KuduScheduleEntry) -> String {
    match entry.frequency {
        KuduScheduleFrequency::Daily => format!("每天 {:02}:{:02}", entry.hour, entry.minute),
        KuduScheduleFrequency::Weekly => format!(
            "每周{} {:02}:{:02}",
            weekday_name(entry.day),
            entry.hour,
            entry.minute
        ),
        KuduScheduleFrequency::Monthly => format!(
            "每月 {} 日 {:02}:{:02}",
            entry.day, entry.hour, entry.minute
        ),
    }
}

fn format_runtime(runtime: &KuduScheduleRuntime) -> String {
    if runtime.running {
        return "正在运行".to_owned();
    }
    let state = runtime.reason.map_or_else(
        || "就绪".to_owned(),
        |reason| {
            format!(
                "等待：{}",
                match reason {
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Idle => "设备空闲",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Power => "交流电源",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::GameMode => "游戏模式结束",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Window => "运行时间窗口",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Disk => "磁盘空间条件",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Unknown => "条件状态未知",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Busy => "其他计划完成",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Disabled => "计划已停用",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Changed => "计划已变更",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Unavailable =>
                        "主程序暂不可用",
                    app_core::kudu_schedule::KuduScheduleWaitingReason::Interrupted => "任务已中断",
                }
            )
        },
    );
    format!("{state}；下次检查 {}", runtime.next_evaluation_at)
}

fn render_last_run(ui: &mut egui::Ui, entry: &KuduScheduleEntry) {
    let (color, status) = match entry.last_run_status {
        KuduScheduleRunStatus::Success => (crate::material::success(), "成功"),
        KuduScheduleRunStatus::Partial => (Color32::from_rgb(179, 107, 0), "部分完成"),
        KuduScheduleRunStatus::Failed => (crate::material::error(), "失败"),
        KuduScheduleRunStatus::Never => (crate::material::text_secondary(), "尚未运行"),
        KuduScheduleRunStatus::Skipped => (crate::material::text_secondary(), "已跳过"),
    };
    ui.colored_label(
        color,
        if let Some(time) = &entry.last_run_at {
            format!("上次：{status} · {time}")
        } else {
            status.to_owned()
        },
    );
}

fn time_minute_picker(ui: &mut egui::Ui, id: &str, value: &mut u16) -> bool {
    let mut hour = *value / 60;
    let mut minute = *value % 60;
    let mut changed = false;
    ComboBox::from_id_source((id, "hour"))
        .selected_text(format!("{hour:02}"))
        .show_ui(ui, |ui| {
            for candidate in 0..24 {
                changed |= ui
                    .selectable_value(&mut hour, candidate, format!("{candidate:02}"))
                    .changed();
            }
        });
    ui.label(":");
    ComboBox::from_id_source((id, "minute"))
        .selected_text(format!("{minute:02}"))
        .show_ui(ui, |ui| {
            for candidate in 0..60 {
                changed |= ui
                    .selectable_value(&mut minute, candidate, format!("{candidate:02}"))
                    .changed();
            }
        });
    if changed {
        *value = hour * 60 + minute;
    }
    changed
}

fn local_now() -> KuduLocalDateTime {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    KuduLocalDateTime {
        year: i32::from(now.wYear),
        month: now.wMonth as u8,
        day: now.wDay as u8,
        hour: now.wHour as u8,
        minute: now.wMinute as u8,
    }
}

fn utc_now_iso() -> String {
    let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    )
}

fn new_schedule_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "schedule-{}-{timestamp}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(test)]
mod tests {
    use super::{
        draft_to_entry, format_frequency, monthly_deep_default_tasks, task_feature_unavailable,
        KuduScheduleFeatures, ScheduleDraft, CLEANER_TASKS,
    };
    use app_core::kudu_schedule::{
        KuduScheduleEntry, KuduScheduleFrequency, KuduScheduleRunStatus,
    };
    use std::collections::BTreeMap;

    fn entry() -> KuduScheduleEntry {
        KuduScheduleEntry {
            id: "schedule-1".to_owned(),
            name: " 每周清理 ".to_owned(),
            enabled: true,
            frequency: KuduScheduleFrequency::Weekly,
            day: 1,
            hour: 9,
            minute: 30,
            tasks: CLEANER_TASKS.to_vec(),
            auto_apply: false,
            last_run_at: None,
            last_run_status: KuduScheduleRunStatus::Never,
            created_at: "2026-01-01T00:00:00.000Z".to_owned(),
            conditions: None,
            missed_run: None,
            cleaner_subcategories: None,
            last_due_at: None,
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn frequency_summary_uses_local_schedule_fields() {
        assert_eq!(format_frequency(&entry()), "每周周一 09:30");
    }

    #[test]
    fn editor_trims_name_and_requires_at_least_one_task() {
        let draft = ScheduleDraft::from_entry(entry(), false);
        let saved = draft_to_entry(draft).unwrap();
        assert_eq!(saved.name, "每周清理");
        assert_eq!(saved.tasks.len(), 6);
        let mut empty = entry();
        empty.tasks.clear();
        let (failed_draft, error) =
            *draft_to_entry(ScheduleDraft::from_entry(empty, true)).unwrap_err();
        assert!(error.contains("至少选择"));
        assert!(failed_draft.editing);
        assert!(failed_draft.entry.tasks.is_empty());
    }

    #[test]
    fn editor_persists_selected_scope_and_keeps_empty_scope_as_match_none() {
        let mut draft = ScheduleDraft::from_entry(entry(), true);
        draft
            .scope_enabled
            .insert(app_core::kudu_schedule::KuduScheduleTaskType::CleanerSystem);
        draft.scope_text.insert(
            app_core::kudu_schedule::KuduScheduleTaskType::CleanerSystem,
            String::new(),
        );
        let saved = draft_to_entry(draft).unwrap();
        assert_eq!(
            saved
                .cleaner_subcategories
                .unwrap()
                .get(&app_core::kudu_schedule::KuduScheduleTaskType::CleanerSystem),
            Some(&Vec::new())
        );
    }

    #[test]
    fn monthly_deep_auto_apply_preset_includes_available_driver_updates() {
        use app_core::kudu_schedule::KuduScheduleTaskType as Task;

        let features = KuduScheduleFeatures {
            registry: true,
            drivers: true,
        };
        assert!(!task_feature_unavailable(Task::Drivers, features));
        let defaults = monthly_deep_default_tasks(&[Task::Registry, Task::Drivers]);
        assert_eq!(defaults, vec![Task::Registry, Task::Drivers]);
    }
}
