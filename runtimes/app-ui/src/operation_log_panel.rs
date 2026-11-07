use crate::background_task_center::{TaskSnapshot, TaskState};
use crate::operation_log_buffer::OperationLogBuffer;
use crate::operation_log_entry::OperationLogEntry;
use app_core::operation_id::OperationId;
use app_core::pause_token::PauseStatus;
use app_core::status::Severity;
use eframe::egui::{self, Align, Color32, Layout, Response, Sense, Stroke, Vec2};
use std::time::{Duration, Instant};

const LOG_REFRESH_INTERVAL: Duration = Duration::from_millis(500);
const LOG_DIVIDER_HEIGHT: f32 = 7.0;
const MIN_FEATURE_VIEW_HEIGHT: f32 = 120.0;
const MIN_LOG_PANEL_HEIGHT: f32 = 56.0;
const COLLAPSED_LOG_PANEL_HEIGHT: f32 = 34.0;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EntryCheckConsoleState {
    pub(crate) completed: usize,
    pub(crate) total: usize,
    pub(crate) current_label: Option<&'static str>,
    pub(crate) waiting_for_existing_task: bool,
    pub(crate) skipped: bool,
    pub(crate) can_skip: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum OperationConsoleAction {
    CancelTask(OperationId),
    PauseTask(OperationId),
    ResumeTask(OperationId),
    SkipPendingChecks,
}

#[derive(Default)]
pub(crate) struct OperationLogPanel {
    visible_entries: Vec<OperationLogEntry>,
    last_refresh: Option<Instant>,
    log_height: Option<f32>,
    drag_start: Option<(f32, f32)>,
    expanded: bool,
}

impl OperationLogPanel {
    pub(crate) fn refresh_if_due(&mut self, buffer: &OperationLogBuffer, now: Instant) {
        let refresh_due = self.last_refresh.map_or(true, |last| {
            now.saturating_duration_since(last) >= LOG_REFRESH_INTERVAL
        });
        if refresh_due {
            self.visible_entries = buffer.snapshot();
            self.last_refresh = Some(now);
        }
    }

    pub(crate) fn feature_area_height(&mut self, right_height: f32, content_available: f32) -> f32 {
        if !self.expanded {
            return (content_available - COLLAPSED_LOG_PANEL_HEIGHT).max(0.0);
        }
        let (log_height, _, _) = self.resolve_height(right_height, content_available);
        (content_available - LOG_DIVIDER_HEIGHT - log_height).max(0.0)
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        right_height: f32,
        content_available: f32,
        tasks: &[TaskSnapshot],
        entry_check: Option<EntryCheckConsoleState>,
    ) -> Vec<OperationConsoleAction> {
        if !self.expanded {
            let width = ui.available_width().max(0.0);
            let entries = &self.visible_entries;
            let mut actions = Vec::new();
            let mut expand = false;
            ui.allocate_ui_with_layout(
                Vec2::new(width, COLLAPSED_LOG_PANEL_HEIGHT),
                Layout::top_down(Align::Min),
                |ui| {
                    Self::render_compact_console(
                        ui,
                        entries,
                        tasks,
                        entry_check,
                        &mut actions,
                        &mut expand,
                    );
                },
            );
            if expand {
                self.expanded = true;
            }
            return actions;
        }

        let (mut log_height, minimum_height, maximum_height) =
            self.resolve_height(right_height, content_available);
        let width = ui.available_width().max(0.0);
        let (divider_rect, divider_response) =
            ui.allocate_exact_size(Vec2::new(width, LOG_DIVIDER_HEIGHT), Sense::drag());
        if divider_response.drag_started() {
            self.drag_start = divider_response
                .interact_pointer_pos()
                .map(|position| (position.y, log_height));
        }
        if divider_response.dragged() {
            if let (Some((start_y, start_height)), Some(pointer)) =
                (self.drag_start, divider_response.interact_pointer_pos())
            {
                log_height =
                    (start_height - (pointer.y - start_y)).clamp(minimum_height, maximum_height);
                self.log_height = Some(log_height);
            }
        }
        self.paint_divider(ui, divider_rect, &divider_response);

        let (log_height, _, _) = self.resolve_height(right_height, content_available);
        let entries = &self.visible_entries;
        let mut actions = Vec::new();
        let mut collapse = false;
        ui.allocate_ui_with_layout(
            Vec2::new(width, log_height),
            Layout::top_down(Align::Min),
            |ui| {
                collapse = self.render_console(ui, entries, tasks, entry_check, &mut actions);
            },
        );
        if collapse {
            self.expanded = false;
        }
        actions
    }

    fn render_compact_console(
        ui: &mut egui::Ui,
        entries: &[OperationLogEntry],
        tasks: &[TaskSnapshot],
        entry_check: Option<EntryCheckConsoleState>,
        actions: &mut Vec<OperationConsoleAction>,
        expand: &mut bool,
    ) {
        let rect = ui.max_rect();
        ui.painter()
            .rect_filled(rect, 0.0, crate::material::surface());
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0_f32, crate::material::outline_variant()),
        );
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("运行控制台")
                    .strong()
                    .color(crate::material::primary()),
            );
            let active_count = tasks
                .iter()
                .filter(|task| matches!(task.state, TaskState::Running))
                .count();
            if let Some(task) = tasks
                .iter()
                .find(|task| matches!(task.state, TaskState::Running))
            {
                ui.label(
                    egui::RichText::new(compact_console_text(&task.metadata.title, 20)).strong(),
                );
                ui.small(compact_console_text(&task.stage, 24));
                match task.pause_status {
                    Some(PauseStatus::Requested) => ui.small("暂停请求中"),
                    Some(PauseStatus::Paused) => ui.small("已暂停"),
                    Some(PauseStatus::Resuming) => ui.small("继续中"),
                    _ => ui.label(""),
                };
                if active_count > 1 {
                    ui.small(format!("+{} 项", active_count - 1));
                }
                if let Some(total) = task.total.filter(|total| *total > 0) {
                    ui.small(format!("{} / {total}", task.completed.unwrap_or_default()));
                }
                Self::render_pause_control(ui, task, actions);
                if task.metadata.cancellable && ui.button("取消").clicked() {
                    actions.push(OperationConsoleAction::CancelTask(task.metadata.id.clone()));
                }
                if let Some(check) = entry_check.filter(|check| check.total > 0) {
                    ui.small(format!("检查 {}/{}", check.completed, check.total));
                    if check.can_skip && ui.button("跳过").clicked() {
                        actions.push(OperationConsoleAction::SkipPendingChecks);
                    }
                }
            } else if let Some(check) = entry_check.filter(|check| check.total > 0) {
                ui.label(format!("功能检查 {}/{}", check.completed, check.total));
                let status = if check.skipped {
                    "已跳过"
                } else if check.waiting_for_existing_task {
                    "等待后台任务"
                } else if let Some(label) = check.current_label {
                    label
                } else {
                    "已完成"
                };
                ui.small(compact_console_text(status, 20));
                if check.can_skip && ui.button("跳过剩余").clicked() {
                    actions.push(OperationConsoleAction::SkipPendingChecks);
                }
            } else {
                let latest = entries.last();
                let status = latest.map_or_else(
                    || "暂无操作记录".to_owned(),
                    |entry| {
                        format!(
                            "{}：{}",
                            compact_console_text(&entry.source, 12),
                            compact_console_text(&entry.message, 24)
                        )
                    },
                );
                ui.small(status);
                ui.small(format!("{} 条记录", entries.len()));
            }
            if ui.button("展开日志").clicked() {
                *expand = true;
            }
        });
    }

    fn resolve_height(&mut self, right_height: f32, content_available: f32) -> (f32, f32, f32) {
        let max_by_content =
            (content_available - LOG_DIVIDER_HEIGHT - MIN_FEATURE_VIEW_HEIGHT).max(0.0);
        let maximum_height = (right_height.max(0.0) * 0.5).min(max_by_content);
        let minimum_height = MIN_LOG_PANEL_HEIGHT.min(maximum_height);
        let default_height = (right_height.max(0.0) * 0.25).min(maximum_height);
        let requested_height = self.log_height.unwrap_or(default_height);
        let log_height = requested_height.clamp(minimum_height, maximum_height);
        self.log_height = Some(log_height);
        (log_height, minimum_height, maximum_height)
    }

    fn render_pause_control(
        ui: &mut egui::Ui,
        task: &TaskSnapshot,
        actions: &mut Vec<OperationConsoleAction>,
    ) {
        let Some(status) = task.pause_status else {
            return;
        };
        match status {
            PauseStatus::Running => {
                if ui.button("暂停").clicked() {
                    actions.push(OperationConsoleAction::PauseTask(task.metadata.id.clone()));
                }
            }
            PauseStatus::Requested => {
                ui.add_enabled(false, egui::Button::new("暂停请求中"));
            }
            PauseStatus::Paused => {
                if ui.button("继续").clicked() {
                    actions.push(OperationConsoleAction::ResumeTask(task.metadata.id.clone()));
                }
            }
            PauseStatus::Resuming => {
                ui.add_enabled(false, egui::Button::new("继续中"));
            }
        }
    }

    fn paint_divider(&self, ui: &egui::Ui, rect: egui::Rect, response: &Response) {
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let _ = response.clone().on_hover_text("拖动调整运行日志区域高度");

        let color = if response.hovered() || response.dragged() {
            crate::material::primary()
        } else {
            crate::material::outline_variant()
        };
        let handle = egui::Rect::from_center_size(
            rect.center(),
            Vec2::new((rect.width() * 0.16).clamp(48.0, 120.0), 2.0),
        );
        ui.painter()
            .rect_filled(rect, 0.0, crate::material::primary_container());
        ui.painter().rect_filled(handle, 1.0, color);
        ui.painter().line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0_f32, crate::material::outline_variant()),
        );
    }

    fn render_console(
        &self,
        ui: &mut egui::Ui,
        entries: &[OperationLogEntry],
        tasks: &[TaskSnapshot],
        entry_check: Option<EntryCheckConsoleState>,
        actions: &mut Vec<OperationConsoleAction>,
    ) -> bool {
        let mut collapse = false;
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("运行控制台")
                    .strong()
                    .color(crate::material::primary()),
            );
            ui.small(format!("{} 条缓存记录", entries.len()));
            let active_count = tasks
                .iter()
                .filter(|task| matches!(task.state, TaskState::Running))
                .count();
            if active_count > 0 {
                ui.small(format!(" · {active_count} 项活动任务"));
            }
            if ui.button("收起日志").clicked() {
                collapse = true;
            }
        });
        ui.separator();

        let active_tasks = tasks
            .iter()
            .filter(|task| matches!(task.state, TaskState::Running))
            .collect::<Vec<_>>();
        if !active_tasks.is_empty() {
            let task_area_height = ui.available_height().min(96.0);
            egui::ScrollArea::vertical()
                .id_source("operation_console_active_tasks")
                .auto_shrink([false, false])
                .max_height(task_area_height)
                .show(ui, |ui| {
                    for task in active_tasks {
                        egui::Frame::group(ui.style())
                            .fill(crate::material::surface())
                            .stroke(egui::Stroke::new(
                                1.0_f32,
                                crate::material::outline_variant(),
                            ))
                            .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(egui::RichText::new(&task.metadata.title).strong());
                                    ui.small(&task.metadata.category);
                                    ui.small(format!("{} 毫秒", task.elapsed_milliseconds));
                                    Self::render_pause_control(ui, task, actions);
                                    if task.metadata.cancellable && ui.button("取消").clicked() {
                                        actions.push(OperationConsoleAction::CancelTask(
                                            task.metadata.id.clone(),
                                        ));
                                    }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(&task.stage);
                                    match task.pause_status {
                                        Some(PauseStatus::Requested) => {
                                            ui.small("暂停请求中；等待安全检查点");
                                        }
                                        Some(PauseStatus::Paused) => {
                                            ui.small("已暂停；此前完成的写入步骤可能已生效");
                                        }
                                        Some(PauseStatus::Resuming) => {
                                            ui.small("正在确认连接并继续");
                                        }
                                        _ => {}
                                    }
                                    if !task.message.is_empty() {
                                        ui.label(&task.message);
                                    }
                                });
                                if let Some(total) = task.total.filter(|total| *total > 0) {
                                    let completed = task.completed.unwrap_or_default();
                                    ui.add(
                                        egui::ProgressBar::new(
                                            (completed as f32 / total as f32).clamp(0.0, 1.0),
                                        )
                                        .text(format!("{completed} / {total}")),
                                    );
                                }
                            });
                    }
                });
            ui.separator();
        }

        if let Some(check) = entry_check.filter(|check| check.total > 0) {
            egui::Frame::group(ui.style())
                .fill(crate::material::primary_container())
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    crate::material::outline_variant(),
                ))
                .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new("本功能检查").strong());
                        ui.label(format!("{}/{}", check.completed, check.total));
                        if check.skipped {
                            ui.label("剩余检查已跳过");
                        } else if check.waiting_for_existing_task {
                            ui.label("等待现有后台任务结束");
                        } else if let Some(label) = check.current_label {
                            ui.label(format!("当前步骤：{label}"));
                        } else {
                            ui.label("检查已完成");
                        }
                        if check.can_skip && ui.button("跳过此功能剩余检查").clicked() {
                            actions.push(OperationConsoleAction::SkipPendingChecks);
                        }
                    });
                    let fraction = (check.completed as f32 / check.total as f32).clamp(0.0, 1.0);
                    ui.add(egui::ProgressBar::new(fraction).desired_height(5.0));
                });
            ui.separator();
        }

        if entries.is_empty() {
            ui.small("暂无操作日志。");
            return collapse;
        }

        egui::ScrollArea::vertical()
            .id_source("global_operation_log_entries")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .max_height(ui.available_height())
            .show(ui, |ui| {
                for entry in entries {
                    ui.horizontal_wrapped(|ui| {
                        let timestamp = ui.small(&entry.local_timestamp);
                        let _ = timestamp.on_hover_text(format!(
                            "Unix 时间戳（毫秒）：{}",
                            entry.timestamp_unix_millis
                        ));
                        ui.small(egui::RichText::new(&entry.source).strong());
                        ui.colored_label(
                            severity_color(entry.severity),
                            severity_label(entry.severity),
                        );
                        ui.label(&entry.message);
                    });
                }
            });
        collapse
    }
}

fn compact_console_text(value: &str, max_chars: usize) -> String {
    let mut characters = value.chars();
    let text = characters.by_ref().take(max_chars).collect::<String>();
    if characters.next().is_some() {
        format!("{text}…")
    } else {
        text
    }
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Trace => "跟踪",
        Severity::Info => "信息",
        Severity::Warning => "警告",
        Severity::Error => "错误",
    }
}

fn severity_color(severity: Severity) -> Color32 {
    match severity {
        Severity::Trace => Color32::GRAY,
        Severity::Info => crate::material::text_secondary(),
        Severity::Warning => crate::material::warning(),
        Severity::Error => crate::material::error(),
    }
}
