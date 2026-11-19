use app_core::kudu_game_mode::{
    KuduGameModeProvider, KuduGameModeRestoreResult, KuduGameModeStatus,
};
use app_core::kudu_recovery::{
    KuduRecoveryEntry, KuduRecoveryListing, KuduRecoveryProvider, KuduRecoveryTarget,
    KUDU_RECOVERY_PAGE_SIZE,
};
use app_core::kudu_registry_backup::{
    KuduRegistryBackupProvider, RegistryBackup, RegistryBackupBlock, RegistryBackupSource,
    RegistryRestoreResult,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GameModeRecoveryConfirmation {
    Restore,
    Discard,
}

pub struct KuduRecoveryPanel {
    provider: Arc<dyn KuduRecoveryProvider>,
    registry_backup_provider: Arc<dyn KuduRegistryBackupProvider>,
    game_mode_provider: Arc<dyn KuduGameModeProvider>,
    listing: Option<KuduRecoveryListing>,
    registry_backups: Option<Vec<RegistryBackup>>,
    receiver: Option<mpsc::Receiver<Result<KuduRecoveryListing, String>>>,
    registry_receiver: Option<mpsc::Receiver<Result<Vec<RegistryBackup>, String>>>,
    registry_action_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    registry_restore_receiver: Option<mpsc::Receiver<Result<RegistryRestoreResult, String>>>,
    export_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    remove_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    restore_receiver: Option<mpsc::Receiver<Result<KuduRecoveryEntry, String>>>,
    game_mode_status_receiver: Option<mpsc::Receiver<Result<KuduGameModeStatus, String>>>,
    game_mode_restore_receiver: Option<mpsc::Receiver<Result<KuduGameModeRestoreResult, String>>>,
    game_mode_discard_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    offset: usize,
    error: Option<String>,
    registry_error: Option<String>,
    message: Option<String>,
    message_warning: bool,
    remove_confirmation: Option<String>,
    restore_confirmation: Option<KuduRecoveryEntry>,
    registry_restore_confirmation: Option<RegistryBackup>,
    game_mode_confirmation: Option<GameModeRecoveryConfirmation>,
    game_mode_status: Option<KuduGameModeStatus>,
    game_mode_error: Option<String>,
}

impl KuduRecoveryPanel {
    pub fn new(
        provider: Arc<dyn KuduRecoveryProvider>,
        registry_backup_provider: Arc<dyn KuduRegistryBackupProvider>,
        game_mode_provider: Arc<dyn KuduGameModeProvider>,
    ) -> Self {
        Self {
            provider,
            registry_backup_provider,
            game_mode_provider,
            listing: None,
            registry_backups: None,
            receiver: None,
            registry_receiver: None,
            registry_action_receiver: None,
            registry_restore_receiver: None,
            export_receiver: None,
            remove_receiver: None,
            restore_receiver: None,
            game_mode_status_receiver: None,
            game_mode_restore_receiver: None,
            game_mode_discard_receiver: None,
            offset: 0,
            error: None,
            registry_error: None,
            message: None,
            message_warning: false,
            remove_confirmation: None,
            restore_confirmation: None,
            registry_restore_confirmation: None,
            game_mode_confirmation: None,
            game_mode_status: None,
            game_mode_error: None,
        }
    }

    pub fn poll(&mut self) {
        let mut refresh_game_mode_status = false;
        let mut refresh_entries = false;
        let mut refresh_registry_backups = false;
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok(Ok(listing)) => {
                    self.listing = Some(listing);
                    self.error = None;
                    self.receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("恢复记录读取线程意外结束。".to_owned());
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.registry_receiver {
            match receiver.try_recv() {
                Ok(Ok(backups)) => {
                    self.registry_backups = Some(backups);
                    self.registry_error = None;
                    self.registry_receiver = None;
                }
                Ok(Err(error)) => {
                    self.registry_error = Some(error);
                    self.registry_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.registry_error = Some("注册表备份读取线程意外结束。".to_owned());
                    self.registry_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.registry_action_receiver {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.message = Some("已在文件资源管理器中打开备份位置。".to_owned());
                    self.message_warning = false;
                    self.registry_error = None;
                    self.registry_action_receiver = None;
                }
                Ok(Err(error)) => {
                    self.registry_error = Some(error);
                    self.registry_action_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.registry_error = Some("打开注册表备份位置的线程意外结束。".to_owned());
                    self.registry_action_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.registry_restore_receiver {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    self.message = Some(match result.pre_restore_backup {
                        Some(snapshot) => {
                            format!("注册表备份已还原。还原前状态保存在 {snapshot}。")
                        }
                        None => "注册表备份已还原；当前状态无需额外快照。".to_owned(),
                    });
                    self.message_warning = false;
                    self.registry_error = None;
                    self.registry_restore_receiver = None;
                    self.registry_backups = None;
                    refresh_registry_backups = true;
                }
                Ok(Err(error)) => {
                    self.registry_error = Some(error);
                    self.registry_restore_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.registry_error = Some("注册表备份还原线程意外结束。".to_owned());
                    self.registry_restore_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.export_receiver {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.message = Some("恢复记录已导出。".to_owned());
                    self.message_warning = false;
                    self.error = None;
                    self.export_receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.export_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("恢复记录导出线程意外结束。".to_owned());
                    self.export_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.remove_receiver {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.message = Some("恢复记录已删除。".to_owned());
                    self.message_warning = false;
                    self.error = None;
                    self.remove_receiver = None;
                    self.listing = None;
                    self.offset = 0;
                    refresh_entries = true;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.remove_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("恢复记录删除线程意外结束。".to_owned());
                    self.remove_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.restore_receiver {
            match receiver.try_recv() {
                Ok(Ok(entry)) => {
                    self.message_warning = entry.status == "conflict";
                    self.message = Some(if self.message_warning {
                        "检测到设置已被修改；为保留较新的状态，本次未恢复。".to_owned()
                    } else {
                        "设置已恢复并通过验证。".to_owned()
                    });
                    self.error = None;
                    self.restore_receiver = None;
                    self.listing = None;
                    self.offset = 0;
                    refresh_entries = true;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.restore_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("恢复操作线程意外结束。".to_owned());
                    self.restore_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.game_mode_status_receiver {
            match receiver.try_recv() {
                Ok(Ok(status)) => {
                    self.game_mode_status = Some(status);
                    self.game_mode_error = None;
                    self.game_mode_status_receiver = None;
                }
                Ok(Err(error)) => {
                    self.game_mode_error = Some(error);
                    self.game_mode_status_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.game_mode_error = Some("读取游戏模式状态的线程意外结束。".to_owned());
                    self.game_mode_status_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.game_mode_restore_receiver {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    self.game_mode_error = result.errors.first().map(|error| error.reason.clone());
                    self.message_warning = result.failed > 0;
                    self.message = Some(format!(
                        "游戏模式恢复完成：成功 {} 项，失败 {} 项。已结束的进程、内存清理和 DNS 刷新无法回退。",
                        result.restored, result.failed
                    ));
                    self.game_mode_restore_receiver = None;
                    refresh_game_mode_status = true;
                }
                Ok(Err(error)) => {
                    self.game_mode_error = Some(error);
                    self.game_mode_restore_receiver = None;
                    refresh_game_mode_status = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.game_mode_error = Some("游戏模式恢复线程意外结束。".to_owned());
                    self.game_mode_restore_receiver = None;
                    refresh_game_mode_status = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.game_mode_discard_receiver {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.game_mode_error = None;
                    self.message_warning = true;
                    self.message = Some(
                        "已删除未完成的游戏模式恢复快照；其中的系统设置可能仍未恢复。".to_owned(),
                    );
                    self.game_mode_discard_receiver = None;
                    refresh_game_mode_status = true;
                }
                Ok(Err(error)) => {
                    self.game_mode_error = Some(error);
                    self.game_mode_discard_receiver = None;
                    refresh_game_mode_status = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.game_mode_error = Some("丢弃游戏模式恢复快照的线程意外结束。".to_owned());
                    self.game_mode_discard_receiver = None;
                    refresh_game_mode_status = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if refresh_entries {
            self.start_load();
        } else if refresh_registry_backups {
            self.start_registry_load();
        } else if refresh_game_mode_status {
            self.start_game_mode_status_load();
        }
    }

    pub fn is_busy(&self) -> bool {
        self.receiver.is_some()
            || self.registry_receiver.is_some()
            || self.registry_action_receiver.is_some()
            || self.registry_restore_receiver.is_some()
            || self.export_receiver.is_some()
            || self.remove_receiver.is_some()
            || self.restore_receiver.is_some()
            || self.game_mode_status_receiver.is_some()
            || self.game_mode_restore_receiver.is_some()
            || self.game_mode_discard_receiver.is_some()
    }

    pub fn refresh_entries_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_load();
        }
    }

    pub fn refresh_registry_backups_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_registry_load();
        }
    }

    pub fn refresh_game_mode_status_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_game_mode_status_load();
        }
    }

    pub fn render(&mut self, ui: &mut eframe::egui::Ui) {
        ui.label("查看 Kudu 记录的系统设置变更，或将可读取的记录导出为 JSON。");
        ui.label("当前支持注册表 DWORD、计划任务、服务配置和经过密封校验的注册表备份恢复。");
        self.render_game_mode_status(ui);
        self.render_registry_backups(ui);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.is_busy(), eframe::egui::Button::new("刷新"))
                .clicked()
            {
                self.start_load();
                self.start_game_mode_status_load();
            }
            if ui
                .add_enabled(
                    !self.is_busy()
                        && self
                            .listing
                            .as_ref()
                            .is_some_and(|listing| listing.total > 0),
                    eframe::egui::Button::new("导出 JSON"),
                )
                .clicked()
            {
                self.choose_export_path();
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(eframe::egui::Color32::from_rgb(190, 42, 52), error);
        }
        if let Some(message) = &self.message {
            let color = if self.message_warning {
                eframe::egui::Color32::from_rgb(174, 108, 10)
            } else {
                eframe::egui::Color32::from_rgb(38, 128, 82)
            };
            ui.colored_label(color, message);
        }
        self.render_registry_restore_confirmation(ui);
        self.render_game_mode_confirmation(ui);

        let Some(listing) = self.listing.clone() else {
            return;
        };
        ui.add_space(8.0);
        ui.label(format!(
            "记录 {} 条 · 当前页可读 {} 条 · 无法解密或校验 {} 条",
            listing.total,
            listing.entries.len(),
            listing.unreadable_ids.len()
        ));
        if listing.total == 0 {
            ui.add_space(12.0);
            ui.label("没有找到 Kudu 恢复记录。");
        }
        if !listing.unreadable_ids.is_empty() {
            eframe::egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label("以下记录无法解密或结构校验失败；页面保留编号，不会自动删除：");
                for id in &listing.unreadable_ids {
                    ui.horizontal(|ui| {
                        ui.monospace(id);
                        if ui
                            .add_enabled(!self.is_busy(), eframe::egui::Button::new("删除记录"))
                            .clicked()
                        {
                            self.remove_confirmation = Some(id.clone());
                        }
                    });
                }
            });
        }

        for entry in &listing.entries {
            let (restore_clicked, remove_clicked) = render_entry(ui, entry);
            if restore_clicked {
                self.restore_confirmation = Some(entry.clone());
            }
            if remove_clicked {
                self.remove_confirmation = Some(entry.id.clone());
            }
        }

        if listing.total > 0 {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && self.offset > 0,
                        eframe::egui::Button::new("上一页"),
                    )
                    .clicked()
                {
                    self.offset = self.offset.saturating_sub(KUDU_RECOVERY_PAGE_SIZE);
                    self.listing = None;
                    self.start_load();
                }
                let from = self.offset.saturating_add(1).min(listing.total);
                let to = self
                    .offset
                    .saturating_add(KUDU_RECOVERY_PAGE_SIZE)
                    .min(listing.total);
                ui.label(format!("{from}–{to} / {}", listing.total));
                if ui
                    .add_enabled(
                        !self.is_busy()
                            && self.offset.saturating_add(KUDU_RECOVERY_PAGE_SIZE) < listing.total,
                        eframe::egui::Button::new("下一页"),
                    )
                    .clicked()
                {
                    self.offset = self.offset.saturating_add(KUDU_RECOVERY_PAGE_SIZE);
                    self.listing = None;
                    self.start_load();
                }
            });
        }

        if let Some(id) = self.remove_confirmation.clone() {
            let mut open = true;
            let mut confirm_remove = false;
            let mut cancel_remove = false;
            eframe::egui::Window::new("确认删除恢复记录")
                .id(eframe::egui::Id::new("kudu_recovery_remove_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.monospace(&id);
                    ui.label("删除后无法再使用此记录还原系统设置。是否继续？");
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!self.is_busy(), eframe::egui::Button::new("确认删除记录"))
                            .clicked()
                        {
                            confirm_remove = true;
                        }
                        if ui.button("取消").clicked() {
                            cancel_remove = true;
                        }
                    });
                });
            if !open || cancel_remove {
                self.remove_confirmation = None;
            } else if confirm_remove {
                self.remove_confirmation = None;
                self.start_remove(id);
            }
        }
        if let Some(entry) = self.restore_confirmation.clone() {
            let mut open = true;
            let mut confirm_restore = false;
            let mut cancel_restore = false;
            eframe::egui::Window::new("确认恢复系统设置")
                .id(eframe::egui::Id::new("kudu_recovery_restore_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label(&entry.label);
                    ui.monospace(target_label(&entry.target));
                    ui.label("仅当当前值仍与记录匹配时才写入原值；发现较新的外部值会保留并报告冲突。确认继续？");
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.is_busy(),
                                eframe::egui::Button::new("确认恢复"),
                            )
                            .clicked()
                        {
                            confirm_restore = true;
                        }
                        if ui.button("取消").clicked() {
                            cancel_restore = true;
                        }
                    });
                });
            if !open || cancel_restore {
                self.restore_confirmation = None;
            } else if confirm_restore {
                self.restore_confirmation = None;
                self.start_restore(entry.id);
            }
        }
    }

    fn start_load(&mut self) {
        if self.is_busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let provider = Arc::clone(&self.provider);
        let offset = self.offset;
        std::thread::spawn(move || {
            let _ = sender.send(provider.list_page(offset));
        });
        self.receiver = Some(receiver);
    }

    fn start_registry_load(&mut self) {
        if self.is_busy() {
            return;
        }
        self.registry_error = None;
        let provider = Arc::clone(&self.registry_backup_provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.list_backups());
        });
        self.registry_receiver = Some(receiver);
    }

    fn start_registry_action(&mut self, name: Option<String>) {
        if self.is_busy() {
            return;
        }
        self.registry_error = None;
        self.message = None;
        let provider = Arc::clone(&self.registry_backup_provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = if let Some(name) = name {
                provider.reveal_backup(&name)
            } else {
                provider.open_backup_folder()
            };
            let _ = sender.send(result);
        });
        self.registry_action_receiver = Some(receiver);
    }

    fn start_registry_restore(&mut self, name: String) {
        if self.is_busy() || !self.registry_backup_provider.is_elevated() {
            return;
        }
        self.registry_error = None;
        self.message = None;
        self.message_warning = false;
        let provider = Arc::clone(&self.registry_backup_provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.restore_backup(&name));
        });
        self.registry_restore_receiver = Some(receiver);
    }

    fn render_registry_backups(&mut self, ui: &mut eframe::egui::Ui) {
        let mut refresh = false;
        let mut open_folder = false;
        let mut reveal_name = None;
        let mut restore_backup = None;
        let is_elevated = self.registry_backup_provider.is_elevated();
        ui.add_space(12.0);
        eframe::egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.heading("注册表备份");
            ui.label("只还原经过 HKLM 完整性密封和注册表范围校验的 Kudu 定向备份；执行前会保存带密封的还原前快照。");
            if let Some(error) = &self.registry_error {
                ui.colored_label(eframe::egui::Color32::from_rgb(190, 42, 52), error);
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.is_busy(), eframe::egui::Button::new("刷新备份列表"))
                    .clicked()
                {
                    refresh = true;
                }
                if ui
                    .add_enabled(!self.is_busy(), eframe::egui::Button::new("打开备份目录"))
                    .clicked()
                {
                    open_folder = true;
                }
            });
            if let Some(backups) = &self.registry_backups {
                if backups.is_empty() {
                    ui.label("当前备份目录中没有 Kudu 注册表备份。");
                }
                for backup in backups {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&backup.name);
                        ui.label(format!("{} · {} · {} 字节", registry_source_label(backup.source), backup.modified_at, backup.size));
                        if backup.restorable {
                            let can_restore = !self.is_busy()
                                && (!backup.requires_admin || is_elevated);
                            if ui
                                .add_enabled(can_restore, eframe::egui::Button::new("还原"))
                                .clicked()
                            {
                                restore_backup = Some(backup.clone());
                            }
                        }
                        if ui
                            .add_enabled(!self.is_busy(), eframe::egui::Button::new("定位文件"))
                            .clicked()
                        {
                            reveal_name = Some(backup.name.clone());
                        }
                    });
                    if !backup.keys.is_empty() {
                        ui.monospace(backup.keys.join("\n"));
                        if backup.key_count > backup.keys.len() {
                            ui.label(format!("另有 {} 个键未显示", backup.key_count - backup.keys.len()));
                        }
                    }
                    if let Some(blocked) = backup.blocked {
                        ui.colored_label(
                            eframe::egui::Color32::from_rgb(174, 108, 10),
                            registry_block_label(blocked),
                        );
                    }
                    if backup.restorable && backup.requires_admin && !is_elevated {
                        ui.colored_label(
                            eframe::egui::Color32::from_rgb(174, 108, 10),
                            "还原需要管理员权限。",
                        );
                    }
                }
            }
        });
        if refresh {
            self.registry_backups = None;
            self.start_registry_load();
        } else if open_folder {
            self.start_registry_action(None);
        } else if let Some(backup) = restore_backup {
            self.registry_restore_confirmation = Some(backup);
        } else if let Some(name) = reveal_name {
            self.start_registry_action(Some(name));
        }
    }

    fn render_registry_restore_confirmation(&mut self, ui: &mut eframe::egui::Ui) {
        let Some(backup) = self.registry_restore_confirmation.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm_restore = false;
        let mut cancel_restore = false;
        eframe::egui::Window::new("确认还原注册表备份")
            .id(eframe::egui::Id::new("kudu_registry_backup_restore_confirmation"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.monospace(&backup.name);
                ui.label("还原会写入该备份中的注册表设置。程序将先保存当前状态；只有密封、格式与路径检查全部通过后才会导入。确认继续？");
                for key in &backup.keys {
                    ui.monospace(key);
                }
                if backup.key_count > backup.keys.len() {
                    ui.label(format!("另有 {} 个键未显示", backup.key_count - backup.keys.len()));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.is_busy() && self.registry_backup_provider.is_elevated(),
                            eframe::egui::Button::new("确认还原并保存快照"),
                        )
                        .clicked()
                    {
                        confirm_restore = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel_restore = true;
                    }
                });
            });
        if !open || cancel_restore {
            self.registry_restore_confirmation = None;
        } else if confirm_restore {
            self.registry_restore_confirmation = None;
            self.start_registry_restore(backup.name);
        }
    }

    fn choose_export_path(&mut self) {
        let destination = rfd::FileDialog::new()
            .set_file_name("kudu-recovery-history.json")
            .add_filter("JSON", &["json"])
            .save_file();
        if let Some(destination) = destination {
            self.start_export(destination);
        }
    }

    fn start_export(&mut self, destination: PathBuf) {
        if self.is_busy() {
            return;
        }
        self.error = None;
        self.message = None;
        self.message_warning = false;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = provider
                .list_all()
                .and_then(|entries| serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string()))
                .and_then(|bytes| write_export_atomically(&destination, &bytes));
            let _ = sender.send(result);
        });
        self.export_receiver = Some(receiver);
    }

    fn start_remove(&mut self, id: String) {
        if self.is_busy() {
            return;
        }
        self.error = None;
        self.message = None;
        self.message_warning = false;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.remove_entry(&id));
        });
        self.remove_receiver = Some(receiver);
    }

    fn start_restore(&mut self, id: String) {
        if self.is_busy() {
            return;
        }
        self.error = None;
        self.message = None;
        self.message_warning = false;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.restore_entry(&id));
        });
        self.restore_receiver = Some(receiver);
    }

    fn start_game_mode_status_load(&mut self) {
        self.game_mode_error = None;
        let provider = Arc::clone(&self.game_mode_provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.status());
        });
        self.game_mode_status_receiver = Some(receiver);
    }

    fn start_game_mode_restore(&mut self) {
        if self.is_busy() {
            return;
        }
        self.game_mode_error = None;
        self.message = None;
        let provider = Arc::clone(&self.game_mode_provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.deactivate());
        });
        self.game_mode_restore_receiver = Some(receiver);
    }

    fn start_game_mode_discard(&mut self) {
        if self.is_busy() {
            return;
        }
        self.game_mode_error = None;
        self.message = None;
        let provider = Arc::clone(&self.game_mode_provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.discard_pending_restore());
        });
        self.game_mode_discard_receiver = Some(receiver);
    }

    fn render_game_mode_status(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui::{Color32, Frame, RichText};
        ui.add_space(10.0);
        Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.heading("游戏模式恢复");
            if let Some(error) = &self.game_mode_error {
                ui.colored_label(Color32::from_rgb(190, 42, 52), error);
            }
            match self.game_mode_status.clone() {
                Some(status) if status.active || status.pending_restore => {
                    ui.label(if status.active {
                        RichText::new("游戏模式仍处于启用状态。")
                            .color(Color32::from_rgb(174, 108, 10))
                    } else {
                        RichText::new("有未完成的游戏模式恢复项。")
                            .color(Color32::from_rgb(174, 108, 10))
                    });
                    if let Some(activated_at) = status.activated_at {
                        ui.label(format!("开始时间：{activated_at}"));
                    }
                    if let Some(reason) = status.pending_reason {
                        ui.label(format!("上次恢复失败：{reason}"));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.is_busy(),
                                eframe::egui::Button::new("恢复游戏模式更改"),
                            )
                            .clicked()
                        {
                            self.game_mode_confirmation =
                                Some(GameModeRecoveryConfirmation::Restore);
                        }
                        if status.pending_restore
                            && ui
                                .add_enabled(
                                    !self.is_busy(),
                                    eframe::egui::Button::new("放弃剩余恢复项"),
                                )
                                .clicked()
                        {
                            self.game_mode_confirmation =
                                Some(GameModeRecoveryConfirmation::Discard);
                        }
                    });
                }
                Some(_) => {
                    ui.label("没有活动或待恢复的游戏模式快照。");
                }
                None if self.game_mode_status_receiver.is_none()
                    && self.game_mode_error.is_none() =>
                {
                    ui.label("暂无游戏模式恢复状态。");
                }
                None => {}
            }
        });
    }

    fn render_game_mode_confirmation(&mut self, ui: &mut eframe::egui::Ui) {
        let Some(action) = self.game_mode_confirmation else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        let title = match action {
            GameModeRecoveryConfirmation::Restore => "确认恢复游戏模式更改",
            GameModeRecoveryConfirmation::Discard => "确认放弃剩余恢复项",
        };
        eframe::egui::Window::new(title)
            .id(eframe::egui::Id::new("kudu_game_mode_recovery_confirmation"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                match action {
                    GameModeRecoveryConfirmation::Restore => {
                        ui.label("将按快照恢复服务启动类型、电源计划、专注助手、注册表 DWORD 和仍存在的网络接口设置。已结束的进程、内存清理和 DNS 刷新无法回退。恢复失败时会保留剩余快照供重试。继续？");
                    }
                    GameModeRecoveryConfirmation::Discard => {
                        ui.colored_label(eframe::egui::Color32::from_rgb(190, 42, 52), "这会永久删除恢复依据；相关系统设置可能仍处于游戏模式修改后的状态。仅在确认不再需要恢复时继续。");
                    }
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.is_busy(), eframe::egui::Button::new("确认"))
                        .clicked()
                    {
                        confirm = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });
        if !open || cancel {
            self.game_mode_confirmation = None;
        } else if confirm {
            self.game_mode_confirmation = None;
            match action {
                GameModeRecoveryConfirmation::Restore => self.start_game_mode_restore(),
                GameModeRecoveryConfirmation::Discard => self.start_game_mode_discard(),
            }
        }
    }
}

fn write_export_atomically(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    if !destination.is_absolute() {
        return Err("导出路径必须是绝对路径。".to_owned());
    }
    let parent = destination
        .parent()
        .ok_or_else(|| "导出文件缺少父目录。".to_owned())?;
    match fs::symlink_metadata(destination) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("导出目标必须是普通文件，不能是链接或目录。".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("检查导出目标失败：{error}")),
    }
    let file_name = destination
        .file_name()
        .ok_or_else(|| "导出文件缺少文件名。".to_owned())?
        .to_string_lossy();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    let mut last_error = None;
    for attempt in 0..3 {
        let temporary = parent.join(format!(
            "{file_name}.{}.{timestamp}.{attempt}.tmp",
            std::process::id()
        ));
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .map_err(|error| format!("创建导出临时文件失败：{error}"))?;
            file.write_all(bytes)
                .map_err(|error| format!("写入恢复记录导出失败：{error}"))?;
            file.sync_all()
                .map_err(|error| format!("同步恢复记录导出失败：{error}"))?;
            drop(file);
            replace_export_file(&temporary, destination)
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "导出恢复记录失败。".to_owned()))
}

#[cfg(windows)]
fn replace_export_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let target = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(target.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved.as_bool() {
        Ok(())
    } else {
        Err(format!(
            "替换恢复记录导出文件失败：{}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(not(windows))]
fn replace_export_file(temporary: &Path, destination: &Path) -> Result<(), String> {
    fs::rename(temporary, destination).map_err(|error| format!("替换恢复记录导出文件失败：{error}"))
}

fn render_entry(ui: &mut eframe::egui::Ui, entry: &KuduRecoveryEntry) -> (bool, bool) {
    use eframe::egui::{Color32, RichText};
    let mut restore_clicked = false;
    let mut remove_clicked = false;
    eframe::egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&entry.label).strong());
            ui.label(format!(
                "{} · {}",
                source_label(&entry.source),
                status_label(&entry.status)
            ));
        });
        ui.label(
            RichText::new(format!(
                "创建：{} · 更新：{}",
                entry.created_at, entry.updated_at
            ))
            .small()
            .color(crate::material::text_secondary()),
        );
        ui.monospace(target_label(&entry.target));
        ui.columns(2, |columns| {
            render_value(&mut columns[0], "变更前", &entry.before);
            render_value(&mut columns[1], "变更后", &entry.after);
        });
        if let Some(error) = &entry.error {
            ui.colored_label(Color32::from_rgb(190, 42, 52), error);
        }
        if entry.status != "restored" && ui.button("恢复设置").clicked() {
            restore_clicked = true;
        }
        if entry.status != "pending" && ui.button("删除恢复记录").clicked() {
            remove_clicked = true;
        }
    });
    (restore_clicked, remove_clicked)
}

fn render_value(ui: &mut eframe::egui::Ui, label: &str, value: &serde_json::Value) {
    ui.label(eframe::egui::RichText::new(label).strong());
    let text = if value.is_null() {
        "(不存在)".to_owned()
    } else {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    };
    ui.add(eframe::egui::Label::new(text).wrap(true));
}

fn target_label(target: &KuduRecoveryTarget) -> String {
    match target {
        KuduRecoveryTarget::RegistryDword { key, name } => format!("{key} / {name}"),
        KuduRecoveryTarget::RegistryString { key, name } => {
            format!("注册表字符串：{key} / {name}")
        }
        KuduRecoveryTarget::TaskEnabled { name } => format!("计划任务：{name}"),
        KuduRecoveryTarget::ServiceStart { name } => format!("服务：{name}"),
    }
}

fn source_label(source: &str) -> &'static str {
    match source {
        "privacy" => "隐私设置",
        "services" => "服务管理",
        "registry" => "注册表",
        _ => "未知来源",
    }
}

fn status_label(status: &str) -> &'static str {
    match status {
        "pending" => "处理中",
        "ready" => "可恢复",
        "restored" => "已恢复",
        "failed" => "操作失败",
        "conflict" => "存在冲突",
        _ => "未知状态",
    }
}

fn registry_source_label(source: RegistryBackupSource) -> &'static str {
    match source {
        RegistryBackupSource::Registry => "注册表清理",
        RegistryBackupSource::ContextMenu => "上下文菜单",
        RegistryBackupSource::PrivacyTraces => "隐私痕迹",
        RegistryBackupSource::PreRestore => "还原前快照",
    }
}

fn registry_block_label(blocked: RegistryBackupBlock) -> &'static str {
    match blocked {
        RegistryBackupBlock::FullExport => "完整分支导出，不允许定向还原。",
        RegistryBackupBlock::TooLarge => "备份超过安全处理大小上限。",
        RegistryBackupBlock::Format => "文件格式不受支持。",
        RegistryBackupBlock::Deletion => "文件包含无法确认安全性的删除项。",
        RegistryBackupBlock::ForbiddenKey => "文件包含不允许访问的注册表路径。",
        RegistryBackupBlock::Empty => "备份中没有注册表项。",
        RegistryBackupBlock::Unreadable => "备份无法读取。",
        RegistryBackupBlock::Unverified => "完整性密封不存在或与文件内容不匹配，当前不允许还原。",
        RegistryBackupBlock::ClassesRoot => "HKCR 是合并视图，不能安全判断原注册表分支。",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_TEMP_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let suffix = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "antidefender-kudu-recovery-export-{}-{suffix}",
                std::process::id()
            ));
            std::fs::create_dir(&path).expect("create isolated export directory");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn target_and_status_labels_cover_legacy_values() {
        assert_eq!(source_label("privacy"), "隐私设置");
        assert_eq!(status_label("conflict"), "存在冲突");
        assert_eq!(
            target_label(&KuduRecoveryTarget::RegistryDword {
                key: "HKCU\\Software\\Example".to_owned(),
                name: "Enabled".to_owned(),
            }),
            "HKCU\\Software\\Example / Enabled"
        );
    }

    #[test]
    fn registry_backup_labels_cover_all_sources_and_block_reasons() {
        assert_eq!(
            registry_source_label(RegistryBackupSource::PreRestore),
            "还原前快照"
        );
        assert_eq!(
            registry_block_label(RegistryBackupBlock::Unverified),
            "完整性密封不存在或与文件内容不匹配，当前不允许还原。"
        );
    }

    #[test]
    fn export_replaces_a_regular_destination_and_leaves_no_temporary_file() {
        let directory = TempDir::new();
        let destination = directory.0.join("recovery.json");
        std::fs::write(&destination, b"old data").expect("seed old export");

        write_export_atomically(&destination, b"new data").expect("replace export");

        assert_eq!(std::fs::read(&destination).unwrap(), b"new data");
        assert_eq!(std::fs::read_dir(&directory.0).unwrap().count(), 1);
    }

    #[test]
    fn export_rejects_a_directory_as_the_destination() {
        let directory = TempDir::new();
        assert!(write_export_atomically(&directory.0, b"[]").is_err());
    }
}
